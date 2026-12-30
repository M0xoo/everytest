//! What an app may do without asking.

use std::{env, path::PathBuf, process::Stdio, time::Duration};

use everytest_plugin_sdk::{PluginError, Result};
use tokio::{process::Command, time::timeout};

use crate::simctl;

const WRITTEN_WITHIN: Duration = Duration::from_secs(30);

/// All that an app can ask for, but for the place, by the names of the system.
const SERVICES: &[&str] = &[
    "AddressBook",
    "Calendar",
    "Camera",
    "FaceID",
    "MediaLibrary",
    "Microphone",
    "Motion",
    "Photos",
    "Reminders",
    "Siri",
    "SpeechRecognition",
    "UserTracking",
    "Willow",
];

/// Lets an app do everything.
pub async fn grant_all(udid: &str, bundle: &str) -> Result<()> {
    // On newer versions of iOS it gives nothing but the place.
    simctl::run(&["privacy", udid, "grant", "all", bundle]).await?;
    write(udid, &granting(bundle)).await.map(drop)
}

/// Takes all from an app that an earlier installation of it was given. The system may not have done so yet.
pub async fn take_all(udid: &str, bundle: &str) -> Result<()> {
    simctl::run(&["privacy", udid, "reset", "location", bundle]).await?;
    write(udid, &taking(bundle)).await.map(drop)
}

/// Writes down something about an app, which the system deletes once it has dealt with the removal of the app.
pub async fn mark(udid: &str, bundle: &str) -> Result<()> {
    write(udid, &granting(bundle)).await.map(drop)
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

fn granting(bundle: &str) -> String {
    let bundle = bundle.replace('\'', "''");
    // 2 is yes, and photos are only given by the second version of a permission.
    let row = |service: &&str| format!("('kTCCService{service}', '{bundle}', 0, 2, 2, 2)");
    let rows: Vec<_> = SERVICES.iter().map(row).collect();
    let columns = "service, client, client_type, auth_value, auth_reason, auth_version";
    format!("INSERT OR REPLACE INTO access ({columns}) VALUES {}", rows.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_row_for_every_service() {
        let written = granting("org.it's");
        assert!(written.contains("('kTCCServicePhotos', 'org.it''s', 0, 2, 2, 2)"));
        assert_eq!(written.matches("kTCCService").count(), SERVICES.len());
    }
}
