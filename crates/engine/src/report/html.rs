//! What a run did, as a page for people, with the pictures and videos of its tests beside it.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, UNIX_EPOCH},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Value, json};

use super::{Entry, Report, Run, relative};
use crate::{Error, Result, output::Output, worker::Status};

const PAGE: &str = include_str!("html/page.html");
/// Where the run belongs in it.
const PLACE: &str = "/*RUN*/";
/// How to tell a folder of ours from any other.
const MARK: &str = "<title>EveryTest report</title>";
/// The folder of the files, beside the page.
const FILES: &str = "data";

/// The first of these variables that says something.
pub fn from_env<'a>(env: &'a HashMap<String, String>, names: &[&str]) -> Option<&'a str> {
    names.iter().filter_map(|name| env.get(*name)).map(String::as_str).find(|value| !value.is_empty())
}

/// Whether to show the page to who started the run, as Playwright decides it.
pub fn opens(options: &Value, env: &HashMap<String, String>, all_passed: bool) -> bool {
    let is_set = |name| from_env(env, &[name]).is_some();
    if is_set("CI") || is_set("CLAUDECODE") || is_set("COPILOT_CLI") {
        return false;
    }
    let known = |when: &&str| ["always", "never", "on-failure"].contains(when);
    let when = from_env(env, &["PLAYWRIGHT_HTML_OPEN", "PW_TEST_HTML_REPORT_OPEN"]).filter(known);
    match when.or_else(|| options["open"].as_str()) {
        Some("always") => true,
        Some("never") => false,
        _ => !all_passed,
    }
}

/// The page of the last run or of a folder, which it opens too.
pub fn show(folder: Option<&Path>, directory: &Path, env: &HashMap<String, String>) -> Result<PathBuf> {
    let usual = || from_env(env, &["PLAYWRIGHT_HTML_OUTPUT_DIR", "PLAYWRIGHT_HTML_REPORT"]).unwrap_or("playwright-report");
    let folder = directory.join(folder.unwrap_or_else(|| Path::new(usual())));
    let file = folder.join("index.html");
    if !file.is_file() {
        return Err(Error::Setup(format!("No report found at \"{}\"", folder.display())));
    }
    if from_env(env, &["CLAUDECODE", "COPILOT_CLI"]).is_none() {
        open(&file, env);
    }
    Ok(file)
}

/// Opens the page in the browser of the system. Where there is none, the run has said where the page is.
pub fn open(file: &Path, env: &HashMap<String, String>) {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    };
    let _ = command.arg(file).envs(env).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// Writes the page to `file`, over that of an earlier run.
pub fn write(report: &Report, elapsed: Duration, file: &Path, options: &Value) -> io::Result<()> {
    let folder = file.parent().unwrap_or(&report.config.root);
    if fs::read_to_string(file).is_ok_and(|before| before.contains(MARK)) {
        remove_files(&folder.join(FILES))?;
    }
    fs::create_dir_all(folder)?;
    let address =
        from_env(report.env, &["PLAYWRIGHT_HTML_ATTACHMENTS_BASE_URL"]).or_else(|| options["attachmentsBaseURL"].as_str());
    let address = address.filter(|address| !address.is_empty()).map_or_else(|| format!("{FILES}/"), str::to_owned);
    let mut files = Files { folder, address, count: 0 };
    let tests = report.entries.iter().map(|entry| test(report, entry, &mut files)).collect::<io::Result<Vec<_>>>()?;
    let title = from_env(report.env, &["PLAYWRIGHT_HTML_TITLE"]).or_else(|| options["title"].as_str());
    let began = report.began.duration_since(UNIX_EPOCH).unwrap_or_default();
    let mut run =
        json!({ "started": began.as_millis() as u64, "duration": elapsed.as_millis() as u64, "title": title, "tests": tests });
    report.console.mask().clean_json(&mut run);
    fs::write(file, PAGE.replacen(PLACE, &inside_a_script(&run), 1))
}

/// Removes what an earlier run put there, which has a number for a name.
fn remove_files(folder: &Path) -> io::Result<()> {
    for file in fs::read_dir(folder).into_iter().flatten() {
        let path = file?.path();
        let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        if path.is_file() && stem.chars().all(|character| character.is_ascii_digit()) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// Text that cannot end the element it is in.
fn inside_a_script(value: &Value) -> String {
    value.to_string().replace('<', "\\u003c")
}

fn test(report: &Report, entry: &Entry, files: &mut Files) -> io::Result<Value> {
    let test = entry.test;
    let project = &report.config.projects[test.project].name;
    let mut titles = test.titles.clone();
    if test.round > 0
        && let Some(last) = titles.last_mut()
    {
        *last += &format!(" (round {})", test.round + 1);
    }
    let notes = entry.annotations().iter().filter_map(|note| {
        let kind = note["type"].as_str()?;
        Some(note["description"].as_str().map_or_else(|| kind.to_owned(), |text| format!("{kind}: {text}")))
    });
    Ok(json!({
        "id": format!("{project}-{}-{}", test.id, test.round),
        "file": relative(&test.file, &report.config.root),
        "line": test.line,
        "titles": titles,
        "project": project,
        "verdict": entry.verdict(),
        "notes": notes.collect::<Vec<_>>(),
        "runs": entry.runs.iter().map(|run| tried(run, files)).collect::<io::Result<Vec<_>>>()?,
    }))
}

fn tried(run: &Run, files: &mut Files) -> io::Result<Value> {
    let result = &run.result;
    let mut attachments = Vec::new();
    for attachment in &result.attachments {
        let Some((path, name)) = files.keep(attachment)? else { continue };
        let is_it = |known: &Path| attachment["path"].as_str().is_some_and(|path| Path::new(path) == known);
        let start = result.video_starts.iter().rfind(|(path, _)| is_it(path)).map(|(_, start)| start);
        attachments.push(json!({
            "name": attachment["name"], "contentType": attachment["contentType"], "path": path, "file": name, "start": start,
        }));
    }
    let mut views = Vec::new();
    if let Some(page) = &result.page {
        if page.missing && !page.similar.is_empty() {
            views.push(json!({ "title": "Nothing on the page matches. The closest", "lines": page.similar }));
        }
        views.push(json!({ "title": format!("The page then: {}", page.url), "lines": page.outline }));
    }
    let seen = result.views.iter();
    views.extend(
        seen.map(|seen| json!({ "title": format!("The {} then: {}", seen.name, seen.view.title), "lines": seen.view.lines })),
    );
    if !result.page_errors.is_empty() {
        views.push(json!({ "title": "Errors in the page", "lines": result.page_errors }));
    }
    let said = result.said.iter().filter_map(|output| match output {
        Output::Out(text) | Output::Err(text) => Some(text.as_str()),
        Output::Event(_) | Output::Kept(_) => None,
    });
    let status = match run.status() {
        "timedOut" => "failed",
        status => status,
    };
    let errors = run.errors().iter().map(|error| json!({ "message": error.message, "snippet": error.snippet }));
    Ok(json!({
        "status": status,
        "duration": result.duration,
        "errors": errors.collect::<Vec<_>>(),
        "steps": result.steps,
        "attachments": attachments,
        "views": if result.status == Status::Skipped { Vec::new() } else { views },
        "output": said.collect::<String>(),
    }))
}

struct Files<'a> {
    folder: &'a Path,
    /// What the page puts before the name of a file, for when they are kept elsewhere.
    address: String,
    count: usize,
}

impl Files<'_> {
    /// Puts what was attached beside the page. Answers where it is from there, and what it is called. A test may have
    /// deleted it since.
    fn keep(&mut self, attachment: &Value) -> io::Result<Option<(String, String)>> {
        let from = attachment["path"].as_str().map(Path::new).filter(|path| path.is_file());
        let body = attachment["body"].as_str().and_then(|body| BASE64_STANDARD.decode(body).ok());
        if from.is_none() && body.is_none() {
            return Ok(None);
        }
        self.count += 1;
        let name = match from {
            Some(from) => from.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            None => attachment["name"].as_str().unwrap_or_default().to_owned(),
        };
        let extension = Path::new(&name).extension().and_then(|extension| extension.to_str());
        let extension = extension.filter(|extension| extension.chars().all(|character| character.is_ascii_alphanumeric()));
        let kept = extension.map_or_else(|| self.count.to_string(), |extension| format!("{}.{extension}", self.count));
        fs::create_dir_all(self.folder.join(FILES))?;
        let to = self.folder.join(FILES).join(&kept);
        match (from, body) {
            (Some(from), _) => fs::copy(from, to).map(drop)?,
            (None, body) => fs::write(to, body.unwrap_or_default())?,
        }
        Ok(Some((format!("{}{kept}", self.address), name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_one_place_for_the_run() {
        assert_eq!(PAGE.matches(PLACE).count(), 1);
        assert!(PAGE.contains(MARK));
    }

    #[test]
    fn opens_when_playwright_does() {
        let opens = |open: &str, env: &[(&str, &str)], all_passed| {
            let env = env.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
            super::opens(&json!({ "open": open }), &env, all_passed)
        };
        assert!(super::opens(&Value::Null, &HashMap::new(), false));
        assert!(!super::opens(&Value::Null, &HashMap::new(), true));
        assert!(opens("always", &[], true));
        assert!(!opens("never", &[], false));
        assert!(!opens("always", &[("PLAYWRIGHT_HTML_OPEN", "never")], false));
        assert!(opens("never", &[("PW_TEST_HTML_REPORT_OPEN", "always")], true));
        assert!(!opens("always", &[("PLAYWRIGHT_HTML_OPEN", "on-failure")], true));
        assert!(!opens("always", &[("CI", "1")], false));
    }

    #[test]
    fn stays_inside_its_element() {
        let text = inside_a_script(&json!({ "title": "</script><b>" }));
        assert!(!text.contains('<'));
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["title"], "</script><b>");
    }
}
