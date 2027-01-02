//! Real iPhones and iPads, through what Xcode has for them: `devicectl` for the apps on them, and a test that Xcode builds,
//! signs and starts, which is the helper there.

use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result, program};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    process::{Child, ChildStdin, Command},
    sync::Mutex,
    time::{Instant, sleep, timeout},
};

use crate::{device::directory, simctl};

/// What Xcode builds the helper of.
const SOURCES: &[(&str, &str)] = &[
    ("Device.m", include_str!("../device/Device.m")),
    ("Runner.m", include_str!("../device/Runner.m")),
    ("EveryTest.xcodeproj/project.pbxproj", include_str!("../device/EveryTest.xcodeproj/project.pbxproj")),
    (
        "EveryTest.xcodeproj/xcshareddata/xcschemes/EveryTest.xcscheme",
        include_str!("../device/EveryTest.xcodeproj/xcshareddata/xcschemes/EveryTest.xcscheme"),
    ),
];

/// Installing a large app over Wi-Fi takes a while.
const LONGEST: Duration = Duration::from_secs(300);
const STARTS_WITHIN: Duration = Duration::from_secs(120);
const LEAVES_WITHIN: Duration = Duration::from_secs(60);

/// Uninstalls the apps it read the names of once nobody holds its input any more, for whatever reason. As long as it runs,
/// others that want the phone wait. A run of the helper puts back what it changed first, and would end the next one if it
/// was still about to end itself.
const KEEPER: &str = r#"
trap '' HUP INT TERM
echo ready
while read -r what it; do
  case $what in app) apps="$apps $it" ;; run) runs="$runs $it" ;; esac
done
for run in $runs; do
  for _ in $(seq 20); do
    case $(ps -o stat= -p "$run") in '' | Z*) continue 2 ;; esac
    sleep 1
  done
  kill -9 "$run"
done
for app in $apps; do xcrun devicectl device uninstall app --device "$0" "$app"; done > /dev/null 2>&1
"#;

/// One that is somebody's own, and was named.
pub struct Phone {
    pub udid: String,
    /// What it can be named by.
    pub names: Vec<String>,
    /// `iOS`, unless something stands in for a phone.
    pub platform: String,
    keeper: Mutex<Option<Keeper>>,
}

struct Keeper {
    process: Child,
    apps: ChildStdin,
}

/// The helper, and the way to it.
pub struct Run {
    pub process: Child,
    pub connection: TcpStream,
}

async fn tool(arguments: &[&str]) -> Result<Command> {
    let mut command = Command::new("xcrun");
    command.env("DEVELOPER_DIR", simctl::xcode().await?).args(arguments);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    Ok(command)
}

fn random<const SIZE: usize>() -> Result<[u8; SIZE]> {
    let mut bytes = [0; SIZE];
    fs::File::open("/dev/urandom").and_then(|mut source| source.read_exact(&mut bytes)).map_err(PluginError::internal)?;
    Ok(bytes)
}

/// Asks `devicectl`, and answers with its result.
async fn devicectl(arguments: &[&str]) -> Result<Value> {
    let file = directory()?.join(format!("{:08x}.json", u32::from_le_bytes(random()?)));
    let mut command = tool(&["devicectl"]).await?;
    command.args(arguments).arg("--json-output").arg(&file);
    let said = timeout(LONGEST, program::output(&mut command)).await;
    let answer = fs::read(&file).ok().and_then(|answer| serde_json::from_slice::<Value>(&answer).ok());
    let _ = fs::remove_file(&file);
    let said = said.map_err(|_| PluginError::timeout(format!("`devicectl {}` did not end", arguments.join(" "))))?;
    let said = said.map_err(PluginError::internal)?;
    if said.status.success() {
        return Ok(answer.map(|mut answer| answer["result"].take()).unwrap_or_default());
    }
    let reason = String::from_utf8_lossy(&said.stderr).trim().to_owned();
    Err(PluginError::invalid(explained(&reason).unwrap_or(format!("`devicectl {}` failed: {reason}", arguments.join(" ")))))
}

/// The next step for what Xcode's tools say in their own way.
fn explained(reason: &str) -> Option<String> {
    let reason_has = |parts: &[&str]| parts.iter().any(|part| reason.contains(part));
    let step = if reason_has(&["explicitly trusted", "not been trusted", "invalid code signature"]) {
        "The phone does not trust the developer of the app yet. On it, open Settings > General > VPN & Device Management, tap the \
         developer and then Trust"
    } else if reason_has(&["was not, or could not be, unlocked", "device was locked", "is locked"]) {
        "The phone is locked. Unlock it, and set Settings > Display & Brightness > Auto-Lock to Never while tests run"
    } else if reason_has(&["Developer Mode disabled", "Developer Mode is disabled"]) {
        DEVELOPER_MODE
    } else if reason_has(&["No Account for Team", "No Accounts", "no signing certificate", "No signing certificate"]) {
        "Xcode has no account that may sign for the team of the app. Open Xcode > Settings > Accounts and add it"
    } else if reason_has(&["No profiles for", "doesn't include the currently selected device", "isn't registered"]) {
        "The team of the app does not know this phone yet. Run any app of that team on it once from Xcode"
    } else if reason_has(&["maximum number of installed apps", "maximum App ID limit"]) {
        "A free Apple account may only have a few apps on a phone. Remove one that you installed from Xcode"
    } else {
        return None;
    };
    Some(format!("{step}. ({})", reason.lines().find(|line| line.contains("rror")).unwrap_or(reason).trim()))
}

const DEVELOPER_MODE: &str = "Developer Mode is off. On the phone, open Settings > Privacy & Security > Developer Mode, turn it on, \
                              let the phone restart, unlock it and tap Turn On";

/// What is in the way of a phone, and the next step.
fn obstacle(phone: &Value) -> Option<String> {
    let name = phone["deviceProperties"]["name"].as_str().unwrap_or("the phone");
    let connection = &phone["connectionProperties"];
    let version = phone["deviceProperties"]["osVersionNumber"].as_str().unwrap_or_default();
    let major = version.split('.').next().and_then(|major| major.parse::<u32>().ok());
    let why = if connection["pairingState"].as_str().is_some_and(|state| state != "paired") {
        "it does not trust this Mac yet. Connect it with a cable, unlock it, tap Trust and enter its passcode".to_owned()
    } else if connection["tunnelState"] == "unavailable" {
        "it cannot be reached. Unlock it, and connect it with a cable or to the Wi-Fi of this Mac".to_owned()
    } else if major.is_some_and(|major| major < 17) {
        format!("it has iOS {version}, and tests need iOS 17 or newer")
    } else if phone["deviceProperties"]["developerModeStatus"] == "disabled" {
        DEVELOPER_MODE.to_owned()
    } else {
        return None;
    };
    Some(format!("{name} is not ready for tests: {why}"))
}

async fn all() -> Result<Vec<Value>> {
    let listed = devicectl(&["list", "devices"]).await?;
    Ok(listed["devices"].as_array().cloned().unwrap_or_default())
}

/// How to name one of the phones there are, if there are any.
pub async fn how_to_name() -> Option<String> {
    let phones = all().await.ok()?;
    let phone = phones.first()?["hardwareProperties"]["udid"].as_str()?.to_owned();
    Some(format!("Tests only run on a real iPhone that is named: iosOptions: {{ udid: '{phone}' }}"))
}

impl Phone {
    /// The phone that has this identifier or name, ready for tests, or nothing.
    pub async fn find(named: &str) -> Result<Option<Self>> {
        let names = |phone: &Value| {
            let names = [&phone["hardwareProperties"]["udid"], &phone["identifier"], &phone["deviceProperties"]["name"]];
            names.into_iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect::<Vec<_>>()
        };
        let is_it = |phone: &Value| names(phone).iter().any(|name| name == named);
        let Some(phone) = all().await?.into_iter().find(is_it) else { return Ok(None) };
        if let Some(why) = obstacle(&phone) {
            return Err(PluginError::invalid(why));
        }
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let hardware = &phone["hardwareProperties"];
        let (udid, platform) = (text(&hardware["udid"]), text(&hardware["platform"]));
        let found = Self { udid, names: names(&phone), platform, keeper: Mutex::default() };
        let lock = devicectl(&["device", "info", "lockState", "--device", &found.udid]).await?;
        if lock["passcodeRequired"] == true {
            return Err(PluginError::invalid(explained("is locked").unwrap_or_default()));
        }
        Ok(Some(found))
    }

    /// Has an app removed when the tests are over, also if they are killed.
    async fn remove_later(&self, bundle: &str) -> Result<()> {
        let mut keeper = self.keeper.lock().await;
        if keeper.is_none() {
            let locks = env::temp_dir().join(format!("everytest-{}.lock", self.udid));
            let mut command = Command::new("/usr/bin/lockf");
            command.env("DEVELOPER_DIR", simctl::xcode().await?);
            command.arg("-k").arg(locks).args(["/bin/sh", "-c", KEEPER, &self.udid]);
            // It has to outlive what ends this process.
            command.process_group(0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
            let mut process = command.spawn().map_err(PluginError::internal)?;
            let (Some(apps), Some(said)) = (process.stdin.take(), process.stdout.take()) else {
                return Err(PluginError::internal("the shell has no pipes"));
            };
            let ready = BufReader::new(said).lines().next_line().await;
            if ready.ok().flatten().is_none() {
                return Err(PluginError::internal(format!("cannot take the phone {}", self.udid)));
            }
            *keeper = Some(Keeper { process, apps });
        }
        let Some(keeper) = keeper.as_mut() else { return Ok(()) };
        keeper.apps.write_all(format!("app {bundle}\n").as_bytes()).await.map_err(PluginError::internal)
    }

    /// Removes the apps that are there for the tests.
    pub async fn leave(&self) {
        if let Some(Keeper { mut process, apps }) = self.keeper.lock().await.take() {
            drop(apps);
            let _ = timeout(LEAVES_WITHIN, process.wait()).await;
        }
    }

    async fn has(&self, bundle: &str) -> Result<bool> {
        let found = devicectl(&["device", "info", "apps", "--device", &self.udid, "--bundle-id", bundle]).await?;
        Ok(found["apps"].as_array().is_some_and(|apps| !apps.is_empty()))
    }

    /// Installs an app that was not there before the tests.
    pub async fn install(&self, app: &Path, bundle: &str, is_first: bool) -> Result<()> {
        if is_first {
            if self.has(bundle).await? {
                return Err(PluginError::invalid(format!(
                    "{bundle} is on the phone already, and installing it for a test would empty it. Delete it there, or test the \
                     one that is there: iosOptions: {{ bundleId: '{bundle}' }}"
                )));
            }
            self.remove_later(bundle).await?;
        }
        devicectl(&["device", "install", "app", "--device", &self.udid, &app.to_string_lossy()]).await.map(drop)
    }

    pub async fn uninstall(&self, bundle: &str) -> Result<()> {
        devicectl(&["device", "uninstall", "app", "--device", &self.udid, bundle]).await.map(drop)
    }

    /// Starts an app, and answers its process.
    pub async fn launch(&self, bundle: &str, anew: bool, arguments: &[String]) -> Result<u64> {
        let mut command = vec!["device", "process", "launch", "--device", &self.udid];
        command.extend(anew.then_some("--terminate-existing"));
        command.extend(["--", bundle]);
        command.extend(arguments.iter().map(String::as_str));
        let started = devicectl(&command).await?;
        let pid = started["process"]["processIdentifier"].as_u64();
        pid.ok_or_else(|| PluginError::internal(format!("{bundle} did not start: {started}")))
    }

    pub async fn terminate(&self, pid: u64) -> Result<()> {
        devicectl(&["device", "process", "terminate", "--device", &self.udid, "--pid", &pid.to_string()]).await.map(drop)
    }

    pub async fn is_running(&self, pid: u64) -> Result<bool> {
        let running = devicectl(&["device", "info", "processes", "--device", &self.udid]).await?;
        let running = running["runningProcesses"].as_array().cloned().unwrap_or_default();
        Ok(running.iter().any(|process| process["processIdentifier"] == pid))
    }

    /// Builds the helper for the phone, signed by `team`, and starts it.
    pub async fn start_helper(&self, team: Option<&str>) -> Result<Run> {
        let team = match team {
            Some(team) => Some(team.to_owned()),
            None if self.platform == "iOS" => Some(only_team().await?),
            None => None,
        };
        let xcode = simctl::xcode().await?;
        let mut hasher = DefaultHasher::new();
        (
            SOURCES,
            &team,
            xcode,
            fs::metadata(xcode.join("usr/bin/xcodebuild")).and_then(|about| about.modified()).ok(),
            &self.udid,
        )
            .hash(&mut hasher);
        let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let folder = home.join(".cache/everytest/ios-helper").join(format!("{:016x}", hasher.finish()));
        let bundle =
            team.as_ref().map_or("dev.everytest.helper".into(), |team| format!("dev.everytest.helper.{}", team.to_lowercase()));
        // Others that want this phone wait, and so nobody else builds here.
        self.remove_later(&format!("{bundle}.xctrunner")).await?;
        for (name, content) in SOURCES {
            let file = folder.join(name);
            fs::create_dir_all(file.parent().unwrap_or(&folder)).map_err(PluginError::internal)?;
            if fs::read(&file).ok().as_deref() != Some(content.as_bytes()) {
                fs::write(&file, content).map_err(PluginError::internal)?;
            }
        }
        let destination = format!("id={}", self.udid);
        let mut build = tool(&["xcodebuild", "build-for-testing", "-scheme", "EveryTest", "-allowProvisioningUpdates"]).await?;
        build
            .args(["-destination", &destination, "-derivedDataPath", "built", "-project", "EveryTest.xcodeproj"])
            .current_dir(&folder);
        build.arg(format!("PRODUCT_BUNDLE_IDENTIFIER={bundle}"));
        build.args(team.map(|team| format!("DEVELOPMENT_TEAM={team}")));
        // Every time, as a signature is only good for some days. It takes a few seconds when nothing changed.
        let said = program::output(&mut build).await.map_err(PluginError::internal)?;
        if !said.status.success() {
            return Err(failed(
                "build the helper for the phone",
                &(String::from_utf8_lossy(&said.stdout) + &*String::from_utf8_lossy(&said.stderr)),
            ));
        }
        let built =
            fs::read_dir(folder.join("built/Build/Products")).map_err(PluginError::internal)?.flatten().map(|file| file.path());
        let tests = built.into_iter().find(|file| file.extension().is_some_and(|extension| extension == "xctestrun"));
        let tests = tests.ok_or_else(|| PluginError::internal("Xcode built no tests"))?;

        let secret: String = random::<32>()?.iter().map(|byte| format!("{byte:02x}")).collect();
        // Not one that the system gives out by itself.
        let port = 20_000 + u16::from_le_bytes(random()?) % 20_000;
        let log = directory()?.join(format!("{}.log", self.udid));
        let output = fs::File::create(&log).map_err(PluginError::internal)?;
        let mut run = tool(&["xcodebuild", "test-without-building", "-destination", &destination, "-xctestrun"]).await?;
        run.arg(tests).arg("-resultBundlePath").arg(directory()?.join(format!("{port}.xcresult")));
        run.env("TEST_RUNNER_EVERYTEST_PORT", port.to_string()).env("TEST_RUNNER_EVERYTEST_SECRET", &secret);
        run.stdout(output.try_clone().map_err(PluginError::internal)?).stderr(output);
        let mut process = run.spawn().map_err(PluginError::internal)?;
        if let (Some(keeper), Some(id)) = (self.keeper.lock().await.as_mut(), process.id()) {
            keeper.apps.write_all(format!("run {id}\n").as_bytes()).await.map_err(PluginError::internal)?;
        }
        let end = Instant::now() + STARTS_WITHIN;
        loop {
            if let Some(connection) = self.connect(port, &secret).await {
                return Ok(Run { process, connection });
            }
            let is_over = !matches!(process.try_wait(), Ok(None));
            if is_over || Instant::now() >= end {
                return Err(failed("start the helper on the phone", &fs::read_to_string(&log).unwrap_or_default()));
            }
            sleep(Duration::from_millis(200)).await;
        }
    }

    /// The way to the helper once it listens, the same with a cable and without.
    async fn connect(&self, port: u16, secret: &str) -> Option<TcpStream> {
        let about = devicectl(&["device", "info", "details", "--device", &self.udid]).await.ok()?;
        let address = about["connectionProperties"]["tunnelIPAddress"].as_str()?;
        let mut connection = timeout(Duration::from_secs(5), TcpStream::connect((address, port))).await.ok()?.ok()?;
        connection.set_nodelay(true).ok()?;
        connection.write_all(secret.as_bytes()).await.ok()?;
        Some(connection)
    }
}

/// What Xcode said at last, or the next step if that is known.
fn failed(what: &str, said: &str) -> PluginError {
    let explained = explained(said).map(|step| format!("cannot {what}: {step}"));
    let errors: Vec<_> = said.lines().filter(|line| line.contains("error:") || line.contains("Error")).take(10).collect();
    let last: Vec<_> = said.lines().rev().take(10).collect::<Vec<_>>().into_iter().rev().collect();
    let shown = if errors.is_empty() { last } else { errors };
    PluginError::invalid(explained.unwrap_or_else(|| format!("cannot {what}:\n{}", shown.join("\n"))))
}

/// Who signed an app.
pub async fn team_of(app: &Path) -> Option<String> {
    let said = program::output(Command::new("/usr/bin/codesign").args(["-d", "--verbose=2"]).arg(app)).await.ok()?;
    let said = String::from_utf8_lossy(&said.stderr).into_owned();
    let team = said.lines().find_map(|line| line.strip_prefix("TeamIdentifier="))?;
    (team != "not set").then(|| team.to_owned())
}

/// The team that this Mac has a certificate of, if there is only one.
async fn only_team() -> Result<String> {
    let subjects = "security find-certificate -a -c 'Apple Development' -p | \
                    awk '{ print | \"openssl x509 -noout -subject\" } /END/ { close(\"openssl x509 -noout -subject\") }'";
    let said = program::output(Command::new("/bin/sh").args(["-c", subjects])).await.map_err(PluginError::internal)?;
    let teams = teams_in(&String::from_utf8_lossy(&said.stdout));
    let [team] = &teams[..] else {
        let why = if teams.is_empty() { "this Mac has no certificate of any" } else { "this Mac has certificates of several" };
        return Err(PluginError::invalid(format!(
            "the helper for a real iPhone has to be signed by a team, and {why}. Give an `app` that is built for the phone: \
             whoever signed that signs the helper too"
        )));
    };
    Ok(team.clone())
}

fn teams_in(subjects: &str) -> Vec<String> {
    let units = subjects.lines().filter_map(|line| line.split_once("OU=").or_else(|| line.split_once("OU = ")));
    let mut teams: Vec<_> = units.map(|(_, unit)| unit.chars().take_while(char::is_ascii_alphanumeric).collect()).collect();
    teams.sort_unstable();
    teams.dedup();
    teams
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn phone(pairing: &str, tunnel: &str, version: &str, mode: &str) -> Value {
        json!({ "connectionProperties": { "pairingState": pairing, "tunnelState": tunnel },
            "deviceProperties": { "name": "Test phone", "osVersionNumber": version, "developerModeStatus": mode } })
    }

    #[test]
    fn says_the_next_step_for_a_phone_that_is_not_ready() {
        let says = |phone: Value| obstacle(&phone).unwrap_or_default();
        assert_eq!(says(phone("paired", "disconnected", "17.0", "enabled")), "");
        assert_eq!(says(phone("paired", "connected", "26.2", "enabled")), "");
        assert!(says(phone("unpaired", "unavailable", "18.1", "disabled")).contains("tap Trust"));
        assert!(says(phone("paired", "unavailable", "18.1", "enabled")).contains("cannot be reached"));
        assert!(says(phone("paired", "connected", "16.7.2", "enabled")).contains("iOS 17 or newer"));
        assert!(says(phone("paired", "connected", "18.1", "disabled")).contains("Developer Mode"));
    }

    #[test]
    fn explains_what_xcode_says() {
        let says = |reason: &str| explained(reason).unwrap_or_default();
        assert!(
            says("error: No Account for Team \"A\". Add a new account in Accounts settings.")
                .contains("Xcode > Settings > Accounts")
        );
        assert!(says("its profile has not been explicitly trusted by the user").contains("VPN & Device Management"));
        assert!(says("the device was not, or could not be, unlocked").contains("Auto-Lock"));
        assert_eq!(says("something else"), "");
    }

    #[test]
    fn finds_the_teams_in_certificates() {
        let old = "subject= /UID=1/CN=Apple Development: A (B)/OU=TEAM000001/O=A/C=US\n";
        let new = "subject=UID = 1, CN = Apple Development: A (B), OU = TEAM000002, O = A\n";
        assert_eq!(teams_in(old), ["TEAM000001"]);
        assert_eq!(teams_in(&[old, new, old].concat()), ["TEAM000001", "TEAM000002"]);
    }
}
