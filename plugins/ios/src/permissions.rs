//! What an app may do without asking.

use std::{collections::BTreeMap, env, path::PathBuf, process::Stdio, time::Duration};

use everytest_plugin_sdk::{PluginError, Result, program};
use serde_json::{Value, json};
use tokio::{process::Command, time::timeout};

use crate::{device::Answer, simctl};

const SERVICE: &str = "com.apple.tccd";
const WRITTEN_WITHIN: Duration = Duration::from_secs(30);

/// All that an app can ask for, but for the place, and how the system calls it.
const SERVICES: &[(&str, &str)] = &[
    ("calendar", "Calendar"),
    ("camera", "Camera"),
    ("contacts", "AddressBook"),
    ("faceid", "FaceID"),
    ("homekit", "Willow"),
    ("medialibrary", "MediaLibrary"),
    ("microphone", "Microphone"),
    ("motion", "Motion"),
    ("photos", "Photos"),
    ("reminders", "Reminders"),
    ("siri", "Siri"),
    ("speech", "SpeechRecognition"),
    ("userTracking", "UserTracking"),
];

/// Lets an app do everything.
pub async fn grant_all(udid: &str, bundle: &str) -> Result<()> {
    set(udid, bundle, &json!({ "all": "allow" })).await
}

/// Gives an app permissions, or takes them away: `{ all: 'allow', camera: 'deny' }`. It goes on if it runs.
pub async fn set(udid: &str, bundle: &str, wanted: &Value) -> Result<()> {
    let (place, services) = read(wanted)?;
    if let Some(place) = place {
        let (action, service) = match place {
            "allow" | "always" => ("grant", "location-always"),
            "inuse" => ("grant", "location"),
            "unset" => ("reset", "location-always"),
            _ => ("revoke", "location-always"),
        };
        simctl::run(&["privacy", udid, action, service, bundle]).await?;
    }
    if services.is_empty() {
        return Ok(());
    }
    // `simctl` gives one at a time, ends an app that runs, does not give photos and does not know all of them.
    write(udid, &statement(bundle, &services)).await
}

/// What to answer when an app asks whether it may send notifications, which it cannot be given before.
pub fn notifications(wanted: &Value) -> Option<Answer> {
    match wanted.get("notifications").or_else(|| wanted.get("all"))?.as_str()? {
        "allow" => Some(Answer::Yes),
        "deny" => Some(Answer::No),
        _ => None,
    }
}

/// Takes all from an app that an earlier installation of it was given. The system may not have done so yet.
pub async fn take_all(udid: &str, bundle: &str) -> Result<()> {
    simctl::run(&["privacy", udid, "reset", "location", bundle]).await?;
    write(udid, &taking(bundle)).await
}

/// Ends the service that asks, which starts again by itself. It may write down an answer long after it was given, and also
/// after it dealt with the removal of the app. Then the answer would count for the next installation.
pub async fn end_questions(udid: &str) -> Result<()> {
    let running = simctl::run(&["spawn", udid, "launchctl", "list"]).await?;
    if let Some(process) = process_of(&String::from_utf8_lossy(&running), SERVICE) {
        // What runs in a simulator is a process of this computer. It fails if it ended meanwhile.
        let _ = Command::new("/bin/kill").args(["-KILL", process]).stderr(Stdio::null()).status().await;
    }
    Ok(())
}

/// The process of a service in what `launchctl list` says: its process, how it ended last and its name.
fn process_of<'a>(running: &'a str, service: &str) -> Option<&'a str> {
    let of = |line: &'a str| {
        let mut parts = line.split_whitespace();
        let process = parts.next()?;
        (parts.nth(1) == Some(service) && process.parse::<u32>().is_ok()).then_some(process)
    };
    running.lines().find_map(of)
}

async fn write(udid: &str, statement: &str) -> Result<()> {
    let home = env::var_os("HOME").map(PathBuf::from).ok_or_else(|| PluginError::internal("HOME is not set"))?;
    let known = home.join("Library/Developer/CoreSimulator/Devices").join(udid).join("data/Library/TCC/TCC.db");
    let mut command = Command::new("/usr/bin/sqlite3");
    command.args(["-bail", "-cmd", ".timeout 10000"]).arg(known).arg(statement);
    command.kill_on_drop(true);
    let output = timeout(WRITTEN_WITHIN, program::output(&mut command)).await;
    let output = output.map_err(|_| PluginError::timeout("the permissions were not written"))?.map_err(PluginError::internal)?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        return Err(PluginError::internal(format!("the permissions cannot be written: {}", reason.trim())));
    }
    Ok(())
}

fn taking(bundle: &str) -> String {
    format!("DELETE FROM access WHERE client = '{}'", bundle.replace('\'', "''"))
}

/// What is wanted for the place, and for every service that is named.
fn read(wanted: &Value) -> Result<(Option<&str>, BTreeMap<&'static str, &str>)> {
    let wanted = wanted.as_object();
    let states = wanted.into_iter().flatten().map(|(name, state)| {
        let state = state.as_str().unwrap_or_default();
        let is_place = name == "location" && ["always", "inuse", "never"].contains(&state);
        let is_known = ["allow", "deny", "unset"].contains(&state) || is_place || (name == "photos" && state == "limited");
        let wrong = || PluginError::invalid(format!("{name} can be allow, deny or unset, not {}", wanted.unwrap()[name]));
        is_known.then_some((name.as_str(), state)).ok_or_else(wrong)
    });
    let states: BTreeMap<_, _> = states.collect::<Result<_>>()?;
    let of = |name: &str| states.get(name).or_else(|| states.get("all")).copied();
    let services = SERVICES.iter().filter_map(|(name, service)| Some((*service, of(name)?)));
    Ok((of("location"), services.collect()))
}

fn statement(bundle: &str, services: &BTreeMap<&str, &str>) -> String {
    let bundle = bundle.replace('\'', "''");
    let names: Vec<_> = services.keys().map(|service| format!("'kTCCService{service}'")).collect();
    let rows = services.iter().filter(|(_, state)| **state != "unset").map(|(service, state)| {
        // Photos are only given by the second version of a permission.
        let (value, version) = match *state {
            "allow" => (2, 2),
            "limited" => (3, 2),
            _ => (0, 1),
        };
        format!("INSERT INTO access ({COLUMNS}) VALUES ('kTCCService{service}', '{bundle}', 0, {value}, 2, {version});")
    });
    let rows: String = rows.collect();
    format!("BEGIN IMMEDIATE; DELETE FROM access WHERE client = '{bundle}' AND service IN ({}); {rows} COMMIT;", names.join(", "))
}

const COLUMNS: &str = "service, client, client_type, auth_value, auth_reason, auth_version";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_process_of_a_service() {
        let running = "PID\tStatus\tLabel\n-\t0\tcom.apple.other\n812\t0\tcom.apple.tccd.more\n77\t-9\tcom.apple.tccd\n";
        assert_eq!(process_of(running, SERVICE), Some("77"));
        assert_eq!(process_of("-\t0\tcom.apple.tccd\n", SERVICE), None);
    }

    #[test]
    fn one_that_is_named_goes_before_all() {
        let wanted = json!({ "camera": "allow", "all": "deny", "location": "inuse", "notifications": "deny" });
        let (place, services) = read(&wanted).unwrap();
        assert_eq!(place, Some("inuse"));
        assert_eq!((services["Camera"], services["Photos"], services.len()), ("allow", "deny", SERVICES.len()));
        assert_eq!(read(&json!({ "contacts": "unset" })).unwrap(), (None, BTreeMap::from([("AddressBook", "unset")])));
        assert!(read(&json!({ "camera": "maybe" })).unwrap_err().message.ends_with("not \"maybe\""));
    }

    #[test]
    fn notifications_go_by_their_own_name_before_all() {
        let answer = |wanted: Value| notifications(&wanted);
        assert_eq!(answer(json!({ "all": "allow" })), Some(Answer::Yes));
        assert_eq!(answer(json!({ "all": "allow", "notifications": "deny" })), Some(Answer::No));
        assert_eq!(answer(json!({ "all": "deny", "notifications": "unset" })), None);
        assert_eq!(answer(json!({ "camera": "allow" })), None);
    }

    #[test]
    fn writes_what_is_given_and_forgets_what_is_not_set() {
        let written = statement("org.it's", &BTreeMap::from([("Photos", "allow"), ("Camera", "deny"), ("Siri", "unset")]));
        assert!(
            written.contains("client = 'org.it''s' AND service IN ('kTCCServiceCamera', 'kTCCServicePhotos', 'kTCCServiceSiri')")
        );
        assert!(written.contains("('kTCCServicePhotos', 'org.it''s', 0, 2, 2, 2)"));
        assert!(written.contains("('kTCCServiceCamera', 'org.it''s', 0, 0, 2, 1)"));
        assert_eq!(written.matches("INSERT").count(), 2);
    }
}
