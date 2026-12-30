//! What an app may do without asking.

use std::{collections::BTreeMap, env, path::PathBuf, process::Stdio, time::Duration};

use everytest_plugin_sdk::{PluginError, Result};
use serde_json::{Value, json};
use tokio::{process::Command, time::timeout};

use crate::simctl;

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
    write(udid, &statement(bundle, &services)).await.map(drop)
}

/// Takes all from an app that an earlier installation of it was given. The system may not have done so yet.
pub async fn take_all(udid: &str, bundle: &str) -> Result<()> {
    simctl::run(&["privacy", udid, "reset", "location", bundle]).await?;
    write(udid, &taking(bundle)).await.map(drop)
}

/// Writes down something about an app, which the system deletes once it has dealt with the removal of the app.
pub async fn mark(udid: &str, bundle: &str) -> Result<()> {
    write(udid, &statement(bundle, &BTreeMap::from([("Camera", "deny")]))).await.map(drop)
}

/// Whether nothing is written down about an app.
pub async fn are_forgotten(udid: &str, bundle: &str) -> Result<bool> {
    Ok(write(udid, &counting(bundle)).await?.trim() == "0")
}

/// Runs a statement where the system keeps its permissions, and answers what it said.
async fn write(udid: &str, statement: &str) -> Result<String> {
    let home = env::var_os("HOME").map(PathBuf::from).ok_or_else(|| PluginError::internal("HOME is not set"))?;
    let known = home.join("Library/Developer/CoreSimulator/Devices").join(udid).join("data/Library/TCC/TCC.db");
    let mut command = Command::new("/usr/bin/sqlite3");
    command.args(["-bail", "-cmd", ".timeout 10000"]).arg(known).arg(statement);
    command.stdin(Stdio::null()).kill_on_drop(true);
    let output = timeout(WRITTEN_WITHIN, command.output()).await;
    let output = output.map_err(|_| PluginError::timeout("the permissions were not written"))?.map_err(PluginError::internal)?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        return Err(PluginError::internal(format!("the permissions cannot be written: {}", reason.trim())));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn taking(bundle: &str) -> String {
    format!("DELETE FROM access WHERE client = '{}'", bundle.replace('\'', "''"))
}

fn counting(bundle: &str) -> String {
    format!("SELECT count(*) FROM access WHERE client = '{}'", bundle.replace('\'', "''"))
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
    fn one_that_is_named_goes_before_all() {
        let wanted = json!({ "camera": "allow", "all": "deny", "location": "inuse", "notifications": "deny" });
        let (place, services) = read(&wanted).unwrap();
        assert_eq!(place, Some("inuse"));
        assert_eq!((services["Camera"], services["Photos"], services.len()), ("allow", "deny", SERVICES.len()));
        assert_eq!(read(&json!({ "contacts": "unset" })).unwrap(), (None, BTreeMap::from([("AddressBook", "unset")])));
        assert!(read(&json!({ "camera": "maybe" })).unwrap_err().message.ends_with("not \"maybe\""));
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
