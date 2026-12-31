//! What the device keeps while a test runs, and a client asks for afterwards: a film of its screen, and its log.

use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use tokio::process::Command;

use crate::{
    android::quoted,
    failure::{Failure, Kind, Result},
    session::Session,
};

/// What `screenrecord` films at most in one go, in seconds.
const PART: u64 = 180;
const LONGEST: u64 = 1800;
/// In milliseconds, as `moment` counts it.
const YEAR: i64 = 366 * 86_400_000;

pub struct Recording {
    /// The shell on the device that starts one part after the other.
    process: u32,
    folder: String,
}

/// How far a log was read: the last lines. Their times do not tell, as the clock of a device may be set back.
pub type LogRead = Vec<String>;

/// So many lines in a row are not there twice.
const LAST_LINES: usize = 5;

fn number(options: &Value, name: &str, usual: u64) -> Result<u64> {
    let given = &options[name];
    if given.is_null() {
        return Ok(usual);
    }
    let value = given.as_f64().or_else(|| given.as_str()?.parse().ok()).filter(|value| *value >= 1.0);
    value.map(|value| value.ceil() as u64).ok_or_else(|| Failure::argument(format!("`{name}` has to be a number from 1")))
}

/// The command that films, part after part.
fn film(options: &Value, folder: &str) -> Result<String> {
    const KNOWN: [&str; 5] = ["videoSize", "bugReport", "timeLimit", "bitRate", "forceRestart"];
    let given = options.as_object().into_iter().flatten().filter(|(_, value)| !value.is_null());
    let other: Vec<_> = given.map(|(name, _)| &**name).filter(|name| !KNOWN.contains(name)).collect();
    if !other.is_empty() {
        return Err(Failure::argument(format!("a recording does not support {} yet", other.join(", "))));
    }
    let limit = number(options, "timeLimit", PART)?;
    if limit > LONGEST {
        return Err(Failure::argument(format!("`timeLimit` is at most {LONGEST} seconds")));
    }
    let mut how = format!("--bit-rate {}", number(options, "bitRate", 20_000_000)?);
    if let Some(size) = options["videoSize"].as_str() {
        how += &format!(" --size {}", quoted(size));
    }
    if options["bugReport"] == true {
        how += " --bugreport";
    }
    Ok(format!(
        "left={limit}; part=100; while [ $left -gt 0 ]; do now=$((left > {PART} ? {PART} : left)); \
         screenrecord {how} --time-limit $now {folder}/$part.mp4 2> {folder}/said || exit; \
         left=$((left - now)); part=$((part + 1)); done"
    ))
}

/// The moment of a line, in milliseconds since the year began; no year has a day that another lacks, apart from one.
fn moment(line: &str) -> Option<i64> {
    const BEFORE: [i64; 12] = [0, 31, 60, 91, 121, 152, 182, 213, 244, 274, 305, 335];
    let part = |from: usize, to: usize| line.get(from..to)?.parse::<i64>().ok();
    let days = BEFORE.get(usize::try_from(part(0, 2)? - 1).ok()?)? + part(3, 5)?;
    Some((((days * 24 + part(6, 8)?) * 60 + part(9, 11)?) * 60 + part(12, 14)?) * 1000 + part(15, 18)?)
}

/// The lines that were not read before, and how far that is.
fn unread(said: &str, read: Option<&LogRead>) -> (Vec<String>, LogRead) {
    let all: Vec<_> = said.lines().filter(|line| moment(line).is_some()).map(str::trim_end).collect();
    let read = read.map(Vec::as_slice).unwrap_or_default();
    // Without them, the device has forgotten all that was read.
    let begin = (read.len()..=all.len()).rev().find(|end| !read.is_empty() && all[end - read.len()..*end] == *read);
    let last = if all.is_empty() {
        read.to_vec()
    } else {
        all[all.len().saturating_sub(LAST_LINES)..].iter().map(|line| (*line).to_owned()).collect()
    };
    (all[begin.unwrap_or(0)..].iter().map(|line| (*line).to_owned()).collect(), last)
}

/// Joins the parts of a film, if there is something here that can.
async fn join(parts: Vec<Vec<u8>>, folder: &Path) -> Result<Vec<u8>> {
    let failed = |error: std::io::Error| Failure::unknown(format!("the parts of the film: {error}"));
    std::fs::create_dir_all(folder).map_err(failed)?;
    let mut list = String::new();
    for (index, part) in parts.iter().enumerate() {
        std::fs::write(folder.join(format!("{index}.mp4")), part).map_err(failed)?;
        list += &format!("file '{index}.mp4'\n");
    }
    std::fs::write(folder.join("parts"), list).map_err(failed)?;
    let joined = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "concat", "-safe", "0", "-i", "parts", "-c", "copy", "all.mp4"])
        .current_dir(folder)
        .output()
        .await;
    match joined {
        Ok(done) if done.status.success() => std::fs::read(folder.join("all.mp4")).map_err(failed),
        _ => {
            eprintln!("The recording is longer than {PART} seconds and needs `ffmpeg` on the PATH: only its last part is kept.");
            Ok(parts.into_iter().next_back().unwrap_or_default())
        }
    }
}

impl Session {
    /// Starts to film the screen, and answers what was filmed before that.
    pub async fn start_recording(&mut self, options: &Value) -> Result<Value> {
        let folder = format!("/data/local/tmp/everytest-film-{}", self.phone);
        let film = film(options, &folder)?;
        let before = self.stop_recording().await?;
        let started = format!(
            "mkdir -p {folder}; nohup sh -c {} > /dev/null 2>&1 < /dev/null & film=$!; echo $film; \
             for _ in $(seq 100); do [ -s {folder}/100.mp4 ] && exit; kill -0 $film 2> /dev/null || break; sleep 0.1; done; \
             cat {folder}/said >&2; kill -9 $film 2> /dev/null; rm -rf {folder}; exit 1",
            quoted(&film)
        );
        let process = self.shell(&started).await?;
        let process = process.trim().parse().map_err(|_| Failure::unknown("the recording did not start"))?;
        self.recording = Some(Recording { process, folder });
        Ok(if options["forceRestart"] == true { "".into() } else { before })
    }

    /// Ends the film and answers it, or nothing if there is none.
    pub async fn stop_recording(&mut self) -> Result<Value> {
        let Some(Recording { process, folder }) = self.recording.take() else { return Ok("".into()) };
        let command = format!(
            "films=$(pgrep -P {process}); kill -9 {process} 2> /dev/null; for film in $films; do kill -2 $film; \
             for _ in $(seq 100); do kill -0 $film 2> /dev/null || break; sleep 0.1; done; done; ls {folder}/*.mp4"
        );
        let names = self.shell(&command).await?;
        let mut parts = Vec::new();
        for name in names.lines() {
            let part = self.shell(&format!("base64 {}", quoted(name.trim()))).await?.replace(['\n', '\r'], "");
            let part = STANDARD.decode(part).map_err(|error| Failure::unknown(format!("the film did not arrive: {error}")))?;
            parts.push(part);
        }
        self.shell(&format!("rm -rf {folder}")).await?;
        let film = if parts.len() > 1 {
            let here = std::env::temp_dir().join(format!("everytest-film-{}-{process}", std::process::id()));
            let joined = join(parts, &here).await;
            let _ = std::fs::remove_dir_all(&here);
            joined?
        } else {
            parts.pop().unwrap_or_default()
        };
        Ok(STANDARD.encode(film).into())
    }

    /// What the device logged since it was last asked.
    pub async fn logs(&mut self, kind: &str) -> Result<Value> {
        if kind != "logcat" {
            return Err(Failure::new(Kind::UnsupportedOperation, format!("the log `{kind}` is not supported by EveryTest yet")));
        }
        let said = self.shell("date '+%m-%d %H:%M:%S.%N'; logcat -d -v threadtime").await?;
        let (now, said) = said.split_once('\n').unwrap_or_default();
        let here = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_millis() as i64;
        let now = moment(now).ok_or_else(|| Failure::unknown("the device does not say what time it is"))?;
        let (lines, read) = unread(said, self.log_read.as_ref());
        self.log_read = Some(read);
        let entry = |line: String| {
            let ago = now - moment(&line).unwrap_or(now);
            // It is from before the new year.
            let ago = if ago < -YEAR / 2 { ago + YEAR } else { ago };
            json!({ "timestamp": here - ago, "level": "ALL", "message": line })
        };
        Ok(lines.into_iter().map(entry).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_line_of_a_log_once() {
        let first = "--------- beginning of main\n12-29 10:00:00.100  1  1 I a: one\n12-29 10:00:00.200  1  1 I a: two\n";
        let (lines, read) = unread(first, None);
        assert_eq!(lines.len(), 2);
        // Another one from the same moment, and one after the clock was set back.
        let new = "12-29 10:00:00.200  1  1 I a: two\n12-29 09:59:59.000  1  1 I a: three\n";
        let then = format!("{first}{new}");
        let (lines, read) = unread(&then, Some(&read));
        assert_eq!(lines, new.lines().collect::<Vec<_>>());
        assert_eq!(unread(&then, Some(&read)), (Vec::new(), read.clone()));
        let later = "12-29 11:00:00.000  1  1 I a: four";
        assert_eq!(unread(later, Some(&read)).0, [later]);
        assert_eq!(unread("", Some(&read)), (Vec::new(), read.clone()));
        assert_eq!(moment("01-01 00:00:01.500").unwrap() - moment("01-01 00:00:00.250").unwrap(), 1250);
        assert_eq!(moment("03-01 00:00:00.000").unwrap() - moment("02-29 00:00:00.000").unwrap(), 86_400_000);
    }

    #[test]
    fn films_in_parts() {
        let long = film(&json!({ "timeLimit": "600", "bitRate": "4000000" }), "/a").unwrap();
        assert!(long.starts_with("left=600;") && long.contains("--bit-rate 4000000"), "{long}");
        assert!(film(&json!({ "timeLimit": 1801 }), "/a").is_err());
        assert!(film(&json!({ "remotePath": "http://localhost" }), "/a").is_err());
    }
}
