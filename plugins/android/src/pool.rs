//! The devices, and which of them are in use.

use std::{
    collections::HashSet,
    env,
    fs::{self, File},
    ops::Range,
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use everytest_app_sdk::Lock;
use everytest_plugin_sdk::{PluginError, Result, program};
use tokio::{
    process::{Child, Command},
    sync::{Mutex, Notify},
    time::{Instant, sleep, timeout},
};

use crate::{
    adb::{self, Adb, tool},
    device::{Device, Emulator},
};

const BOOT_TIMEOUT: Duration = Duration::from_secs(300);
const RESTS_AFTER: Duration = Duration::from_secs(60);
const SETTLES_WITHIN: Duration = Duration::from_secs(60);

/// Without a window or sound, and without changing the virtual device it is made of.
const EMULATOR_FLAGS: &[&str] = &["-read-only", "-no-window", "-no-audio", "-no-boot-anim", "-no-snapshot-save"];

/// Where the emulators are that were started here, or by another run, which stops them when it ends.
const OWN_PORTS: Range<u16> = 5600..5680;

/// Which device a test asks for.
pub struct Wanted<'a> {
    /// Any of these, if there are some.
    pub serials: &'a [String],
    pub avd: Option<&'a str>,
    /// How many devices there may be before no more are started.
    pub at_most: usize,
}

#[derive(Default)]
pub struct Pool {
    state: Mutex<State>,
    returned: Notify,
}

#[derive(Default)]
struct State {
    known: Vec<Arc<Device>>,
    in_use: HashSet<String>,
    /// The emulators that are not ready yet.
    starting: HashSet<String>,
}

impl Pool {
    /// A device nobody else uses until it is given back.
    pub async fn take(&self, wanted: &Wanted<'_>) -> Result<Arc<Device>> {
        loop {
            let returned = self.returned.notified();
            if let Some(device) = self.find(wanted).await? {
                device.is_taken().await;
                return Ok(device);
            }
            returned.await;
        }
    }

    pub async fn give_back(self: &Arc<Self>, device: &Arc<Device>) {
        device.let_go().await;
        let uses = device.uses().await;
        self.free(device).await;
        if device.is_real() {
            let (pool, device) = (Arc::clone(self), Arc::clone(device));
            tokio::spawn(async move {
                sleep(RESTS_AFTER).await;
                pool.rest(&device, uses).await;
            });
        }
    }

    async fn free(&self, device: &Device) {
        self.state.lock().await.in_use.remove(&device.adb.serial);
        self.returned.notify_waiters();
    }

    /// Leaves a real device as it was, unless it was used again. The session may wait much longer for the next run.
    async fn rest(&self, device: &Device, uses: u64) {
        let mut state = self.state.lock().await;
        if device.uses().await != uses || !state.in_use.insert(device.adb.serial.clone()) {
            return;
        }
        drop(state);
        device.restore().await;
        self.free(device).await;
    }

    /// The device, or nothing if one has to be given back first.
    async fn find(&self, wanted: &Wanted<'_>) -> Result<Option<Arc<Device>>> {
        for serial in wanted.serials {
            adb::reach(serial).await?;
        }
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        let running = adb::devices().await?;
        state.known.retain(|device| running.contains(&device.adb.serial));
        if let Some(serial) = wanted.serials.iter().find(|serial| !running.contains(serial)) {
            let there = if running.is_empty() { "none".to_owned() } else { running.join(", ") };
            return Err(PluginError::invalid(format!("there is no device {serial}; those that are ready: {there}")));
        }
        let mut fitting = state.starting.len();
        for serial in running.iter().filter(|serial| !state.starting.contains(*serial)) {
            // Nobody's own phone is touched unless it is asked for by name.
            let fits = match (wanted.serials, wanted.avd) {
                ([_, ..], _) => wanted.serials.contains(serial),
                (_, _) if !serial.starts_with("emulator-") => false,
                (_, _) if is_own(serial) && !state.known.iter().any(|device| device.adb.serial == *serial) => false,
                (_, None) => true,
                (_, Some(avd)) => {
                    let name = Adb { serial: serial.clone() }.shell("getprop ro.boot.qemu.avd_name").await;
                    name.is_ok_and(|name| name.trim() == avd)
                }
            };
            if !fits {
                continue;
            }
            fitting += 1;
            if !state.in_use.contains(serial) {
                let known = state.known.iter().find(|device| device.adb.serial == *serial).cloned();
                let device = known.unwrap_or_else(|| {
                    let device = Arc::new(Device::new(serial.clone(), None));
                    state.known.push(Arc::clone(&device));
                    device
                });
                state.in_use.insert(serial.clone());
                return Ok(Some(device));
            }
        }
        if !wanted.serials.is_empty() || fitting >= wanted.at_most.max(1) {
            return Ok(None);
        }
        let mut serials = OWN_PORTS.step_by(2).map(|port| format!("emulator-{port}"));
        let free = serials.find_map(|serial| {
            let is_free = !running.contains(&serial) && !state.starting.contains(&serial);
            let lock = is_free.then(|| Lock::take("emulators", &serial))?;
            lock.transpose().map(|lock| lock.map(|lock| (serial, lock)))
        });
        let (serial, lock) = free.ok_or_else(|| PluginError::internal("too many emulators are running"))??;
        state.starting.insert(serial.clone());
        // Others give their devices back in the meantime.
        drop(guard);
        let started = start(wanted.avd, &serial, lock).await;
        let mut state = self.state.lock().await;
        state.starting.remove(&serial);
        if started.is_err() {
            self.returned.notify_waiters();
        }
        let device = Arc::new(started.map_err(|error| with_phones(error, &running))?);
        state.known.push(Arc::clone(&device));
        state.in_use.insert(serial);
        Ok(Some(device))
    }

    /// Leaves the devices as they were, and stops the emulators that were started here.
    pub async fn stop(&self) {
        for device in self.state.lock().await.known.drain(..) {
            match device.emulator {
                Some(_) => drop(device.adb.run("reboot -p").await),
                None => device.restore().await,
            }
        }
    }
}

/// Adds how to use the phones that are there, which nobody named.
fn with_phones(error: PluginError, running: &[String]) -> PluginError {
    let Some(phone) = running.iter().find(|serial| !serial.starts_with("emulator-")) else { return error };
    let how = format!(
        "{phone} is connected, but tests only run on a real device that is named: androidOptions: {{ serial: '{phone}' }}"
    );
    PluginError::new(error.code, format!("{}\n{how}", error.message))
}

fn is_own(serial: &str) -> bool {
    let port = serial.strip_prefix("emulator-").and_then(|port| port.parse().ok());
    port.is_some_and(|port: u16| OWN_PORTS.contains(&port))
}

async fn start(avd: Option<&str>, serial: &str, lock: Lock) -> Result<Device> {
    let emulator = tool("emulator", "emulator");
    let missing = |error| PluginError::invalid(format!("cannot run {}: {error}; is it installed?", emulator.display()));
    let avd = match avd {
        Some(avd) => avd.to_owned(),
        None => {
            let list = program::output(Command::new(&emulator).arg("-list-avds")).await.map_err(missing)?;
            let list = String::from_utf8_lossy(&list.stdout).into_owned();
            let first = list.lines().find(|line| !line.contains(' ') && !line.is_empty()).map(ToOwned::to_owned);
            first.ok_or_else(|| PluginError::invalid("there is no virtual device; make one with `avdmanager create avd`"))?
        }
    };
    let mut command = Command::new(&emulator);
    command.args(["-avd", &avd, "-port", serial.trim_start_matches("emulator-")]).args(EMULATOR_FLAGS);
    // Which it says why it ended in.
    let log = env::temp_dir().join(format!("everytest-{serial}-{}.log", std::process::id()));
    let output = File::create(&log).map_err(PluginError::internal)?;
    let errors = output.try_clone().map_err(PluginError::internal)?;
    command.stdin(Stdio::null()).stdout(output).stderr(errors).kill_on_drop(true);
    let mut process = command.spawn().map_err(missing)?;
    let adb = Adb { serial: serial.to_owned() };
    let booted = boot(&adb, &avd, &mut process).await;
    let said = fs::read_to_string(&log).unwrap_or_default();
    let _ = fs::remove_file(&log);
    booted.map_err(|error| {
        let last: Vec<_> = said.lines().rev().take(10).collect();
        PluginError::new(error.code, format!("{}:\n{}", error.message, last.into_iter().rev().collect::<Vec<_>>().join("\n")))
    })?;
    Ok(Device::new(adb.serial, Some(Emulator { _process: process, _lock: lock })))
}

async fn boot(adb: &Adb, avd: &str, process: &mut Child) -> Result<()> {
    let end = Instant::now() + BOOT_TIMEOUT;
    loop {
        if let Ok(Some(status)) = process.try_wait() {
            return Err(PluginError::invalid(format!("the emulator of \"{avd}\" ended right away: {status}")));
        }
        if adb::devices().await?.contains(&adb.serial)
            && adb.shell("getprop sys.boot_completed; pm path android").await.is_ok_and(|said| said.starts_with('1'))
        {
            // It is busy for a while after it says so. Older ones do not know the command.
            let _ = timeout(SETTLES_WITHIN, adb.run("am wait-for-broadcast-idle")).await;
            let version = adb.shell("getprop ro.build.version.sdk").await.unwrap_or_default();
            let is_built_anew = version.trim().parse::<u32>().is_ok_and(|version| version >= 33);
            let _ = timeout(SETTLES_WITHIN, async {
                let events = "logcat -b events -d -v brief -s wm_create_activity configuration_changed input_focus";
                while is_built_anew && !adb.shell(events).await.is_ok_and(|said| is_set_up(&said))
                    || !adb.shell("dumpsys input").await.is_ok_and(|said| takes_touches(&said))
                {
                    sleep(Duration::from_millis(100)).await;
                }
            })
            .await;
            return Ok(());
        }
        if Instant::now() > end {
            return Err(PluginError::timeout(format!("\"{avd}\" did not start within {} s", BOOT_TIMEOUT.as_secs())));
        }
        sleep(Duration::from_millis(200)).await;
    }
}

/// Whether the home screen is there to stay, by what the event log says. At its first start an emulator has an app that chooses
/// how to navigate, and Android builds everything anew that is on the screen for it, some seconds later. From
/// Android 13 on: before that nothing changes with it.
fn is_set_up(events: &str) -> bool {
    let Some((_, after)) = events.split_once("com.android.sdksetup/") else { return true };
    let mut lines = after.lines();
    // The highest bit of what changed: where resources come from.
    lines.any(|line| line.contains("configuration_changed") && line.contains(": -"))
        && lines.any(|line| line.contains("Focus entering") && !line.contains("FallbackHome"))
}

/// Whether the home screen is where Android sends touches, by what `dumpsys input` says. It is the current app a while before
/// that, and Android refuses touches until then. Those before Android 10 do not say.
fn takes_touches(input: &str) -> bool {
    let mut lines = input.lines().map(str::trim).skip_while(|line| !line.starts_with("FocusedWindows:"));
    match lines.next() {
        None => true,
        // An empty one of the settings app stands in for the home screen at first.
        Some("FocusedWindows:") => lines.next().is_some_and(|line| line.contains("name='") && !line.contains("FallbackHome")),
        Some(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use everytest_app_sdk::{Driver, Finger, Point};

    use super::*;

    const NAMES: [&str; 4] =
        ["window_animation_scale", "transition_animation_scale", "animator_duration_scale", "hide_error_dialogs"];
    /// Two that the user chose, and two that were never set.
    const CHOSEN: [&str; 4] = ["0.5", "1.0", "null", "null"];
    const FOR_TESTS: [&str; 4] = ["0", "0", "0", "1"];

    async fn settings(adb: &Adb) -> Vec<String> {
        let ask = NAMES.map(|name| format!("settings get global {name}")).join("; ");
        adb.shell(&ask).await.unwrap().lines().map(ToOwned::to_owned).collect()
    }

    /// The settings once they are as chosen, or as they still are after a while.
    async fn settled(adb: &Adb) -> Vec<String> {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let now = settings(adb).await;
            if now == CHOSEN || Instant::now() >= end {
                return now;
            }
            sleep(Duration::from_millis(200)).await;
        }
    }

    /// As another run of the tests would see it.
    async fn session(serial: &str) -> Device {
        let device = Device::new(serial.to_owned(), None);
        device.prepare().await.unwrap();
        assert_eq!(settings(&device.adb).await, FOR_TESTS);
        device
    }

    #[tokio::test]
    #[ignore = "starts an emulator"]
    async fn the_settings_come_back_however_sessions_end() {
        let pool = Pool::default();
        let own = pool.take(&Wanted { serials: &[], avd: None, at_most: 1 }).await.unwrap();
        let (adb, serial) = (&own.adb, &own.adb.serial);
        let choose = NAMES.iter().zip(CHOSEN).map(|(name, value)| match value {
            "null" => format!("settings delete global {name}"),
            value => format!("settings put global {name} {value}"),
        });
        let choose = choose.collect::<Vec<_>>().join("; ");
        let mut wrong = Vec::new();
        for case in ["first in, first out", "first in, last out", "the first is killed", "both are killed", "no time to restore"]
        {
            adb.shell(&choose).await.unwrap();
            let first = session(serial).await;
            let second = session(serial).await;
            let (ends, stays) = if case == "first in, last out" { (second, first) } else { (first, second) };
            match case {
                "first in, first out" | "first in, last out" => ends.restore().await,
                // Its connections are closed, as those of a process that is gone.
                _ => drop(ends),
            }
            let with_one_left = settings(adb).await;
            match case {
                "both are killed" => drop(stays),
                "no time to restore" => {
                    // As when the device loses its power.
                    adb.run("pkill -9 -f 'everytest-setting[s]'").await.unwrap();
                    drop(stays);
                    session(serial).await.restore().await;
                }
                _ => stays.restore().await,
            }
            let after = settled(adb).await;
            if with_one_left != FOR_TESTS || after != CHOSEN {
                wrong.push(format!("{case}: {with_one_left:?} with one left, {after:?} after both"));
            }
        }
        pool.stop().await;
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn knows_when_there_is_something_to_touch() {
        let input = |focused: &str| {
            format!(
                "Input Dispatcher State:\n  FocusedApplications:\n    displayId=0, name='ActivityRecord{{e99c180 u0 com.android.launcher3/.Launcher t7}}'\n  FocusedWindows:{focused}\n  FocusRequests:\n    displayId=0, name='edee13c com.android.launcher3/.Launcher' result='NO_WINDOW'\n"
            )
        };
        assert!(!takes_touches(&input(" <none>")));
        assert!(!takes_touches(&input(
            "\n    displayId=0, name='812b7a1 com.android.settings/com.android.settings.FallbackHome'"
        )));
        assert!(takes_touches(&input("\n    displayId=0, name='edee13c com.android.launcher3/.Launcher'")));
        assert!(takes_touches("Input Dispatcher State:\n  FocusedWindow: name='edee13c'\n"), "one that does not say");
    }

    #[test]
    fn knows_when_the_home_screen_is_there_to_stay() {
        let setup = "I/wm_create_activity(  611): [0,234128390,6,com.android.sdksetup/.DefaultActivity,android.intent.action.MAIN,NULL,NULL,276824320]\n";
        let change = "I/configuration_changed(  611): -2147483648\n";
        let turned = "I/configuration_changed(  611): 536871936\n";
        let home = "I/input_focus(  611): [Focus entering 35f9909 com.android.launcher3/.QuickstepLauncher (server),reason=Window became focusable]\n";
        let stand_in = "I/input_focus(  611): [Focus entering e6aac9 com.android.settings/com.android.settings.FallbackHome (server),reason=Window became focusable]\n";
        let after = |events: &[&str]| is_set_up(&events.concat());
        assert!(after(&[change, setup, turned, change, home]));
        assert!(after(&[change, setup, home, change, turned, home]));
        assert!(!after(&[change, setup]));
        assert!(!after(&[change, setup, turned, home]), "the first home screen goes again");
        assert!(!after(&[change, setup, home, change]));
        assert!(!after(&[change, setup, home, change, stand_in]));
        assert!(after(&[change, home]), "one that has no such app");
        assert!(after(&[]));
    }

    #[tokio::test]
    #[ignore = "starts an emulator"]
    async fn a_place_is_kept_and_the_device_finds_its_own_again() {
        let pool = Pool::default();
        let own = pool.take(&Wanted { serials: &[], avd: None, at_most: 1 }).await.unwrap();
        let adb = &own.adb;
        let is_at = async |place: &str| {
            let said = adb.shell("dumpsys location").await.unwrap();
            ["gps", "network"].iter().all(|name| said.contains(&format!("last location=Location[{name} {place}")))
        };
        let device = session(&adb.serial).await;
        for (latitude, longitude, place) in
            [(52.3676, 4.9041, "52.367600,4.904100"), (-33.8568, 151.2153, "-33.856800,151.215300")]
        {
            adb.shell(&crate::settings::place(latitude, longitude)).await.unwrap();
            assert!(is_at(place).await, "not at {place}");
        }
        // Setting a place says that it worked, also where nobody may do it any more.
        let is_ours =
            async |name: &str| adb.shell("dumpsys location").await.unwrap().contains(&format!("{name} provider [mock]"));
        for name in ["gps", "network"] {
            assert!(is_ours(name).await, "{name} does not say that it is a test's");
        }
        own.restore().await;
        device.restore().await;
        for name in ["gps", "network"] {
            assert!(!is_ours(name).await, "{name} still has the place of a test");
        }
        pool.stop().await;
    }

    #[tokio::test]
    #[ignore = "starts an emulator"]
    async fn tells_a_touch_that_did_not_begin() {
        let device = Pool::default().take(&Wanted { serials: &[], avd: None, at_most: 1 }).await.unwrap();
        let touch = async |x, y| device.touch(&Finger::tap(Point { x, y })).await.unwrap();
        assert!(!touch(-50.0, -50.0).await, "there is nothing outside of the screen");
        assert!(touch(200.0, 600.0).await);
    }

    /// What Appium and others need the device for as well: the system lets one at a time have it.
    async fn others_can_use(adb: &Adb) -> bool {
        let said = adb.run("uiautomator dump /data/local/tmp/everytest-dump.xml 2>&1").await.unwrap();
        said.stdout.contains("dumped to")
    }

    #[tokio::test]
    #[ignore = "starts an emulator"]
    async fn a_device_that_nobody_uses_is_free_for_others() {
        let pool = Arc::new(Pool::default());
        let wanted = Wanted { serials: &[], avd: None, at_most: 1 };
        let device = pool.take(&wanted).await.unwrap();
        device.look().await.unwrap();
        assert!(!others_can_use(&device.adb).await, "it is in use");
        pool.give_back(&device).await;
        let next = Device::new(device.adb.serial.clone(), None);
        let had = next.look().await.map(drop);
        drop(next);
        sleep(Duration::from_secs(5)).await;
        let is_free = others_can_use(&device.adb).await;
        // The session finds it as before.
        let again = pool.take(&wanted).await.unwrap().look().await.map(drop);
        pool.stop().await;
        assert!(had.is_ok() && is_free && again.is_ok(), "another run: {had:?}, another tool: {is_free}, itself: {again:?}");
    }

    #[tokio::test]
    #[ignore = "starts an emulator"]
    async fn says_who_has_the_device() {
        let pool = Pool::default();
        let device = pool.take(&Wanted { serials: &[], avd: None, at_most: 1 }).await.unwrap();
        device.look().await.unwrap();
        let said = Device::new(device.adb.serial.clone(), None).look().await.unwrap_err().to_string();
        pool.stop().await;
        let folder = env::current_dir().unwrap();
        for part in [&*device.adb.serial, &folder.display().to_string(), "everytest stop"] {
            assert!(said.contains(part), "no {part:?} in {said:?}");
        }
        assert!(!said.contains(|letter: char| letter.is_control() || letter == '\u{fffd}'), "{said:?}");
    }
}
