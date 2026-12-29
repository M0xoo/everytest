//! The dialog in which macOS tells that an app quit unexpectedly. It would take the front and the keyboard from whoever sits
//! there, so it is answered as soon as it is made, before it gets that far.

use std::{
    env, fs,
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use core_foundation::{
    base::{CFType, TCFType},
    data::CFData,
    dictionary::CFDictionary,
    propertylist::{create_with_data, kCFPropertyListImmutable},
    string::CFString,
};

use crate::{
    ax::{Known, Node},
    process::Finder,
};

/// The program that shows it.
const SHOWN_BY: &str = "/System/Library/CoreServices/UserNotificationCenter.app/Contents/MacOS/UserNotificationCenter";
/// What it says, in every language.
const WORDS: &str = "/System/Library/PrivateFrameworks/CrashReporterSupport.framework/Resources";
const IGNORE: &str = "unexpectedly_quit_ignore_button";
const HEADERS: [&str; 2] = ["unexpectedly_quit_header", "unexpectedly_quit_missing_library_header"];
/// The first one after a Mac was started took 25 seconds.
const COMES_WITHIN: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_millis(3);

const ASKED: &str = "--ignore-crash-of";

/// Has another process wait for the dialog about an app, as the tests may be over before it comes.
pub fn ignore(app: &str) {
    let Ok(program) = env::current_exe() else { return };
    let mut command = Command::new(program);
    command.args([ASKED, app]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    if let Ok(mut child) = command.spawn() {
        thread::spawn(move || child.wait());
    }
}

/// The app this process was started for by [`ignore`], if it was.
pub fn asked() -> Option<String> {
    let mut args = env::args().skip(1);
    args.next().filter(|arg| arg == ASKED).and_then(|_| args.next())
}

pub fn wait_for(app: &str) {
    let ignore = words(&[IGNORE]);
    let headers: Vec<_> = words(&HEADERS).iter().filter_map(|header| about(app, header)).collect();
    let mut answered = None;
    let mut before = String::new();
    note("waits");
    // It is started for a dialog and ends some time after, and is in front as soon as the dialog is there.
    let mut center = Finder::new(SHOWN_BY);
    let end = Instant::now() + COMES_WITHIN;
    while Instant::now() < end {
        let dialogs = center.find().and_then(|pid| Node::app(pid).windows());
        let state = format!("{:?}", dialogs.as_ref().map(Vec::len));
        if state != before {
            note(&format!("windows {state}"));
            before = state;
        }
        for dialog in dialogs.unwrap_or_default() {
            let number = dialog.window_number();
            if answered != number && answer(&dialog, &headers, &ignore) {
                note("answered");
                answered = number;
            }
        }
        thread::sleep(PAUSE);
    }
}

/// Only for the trial.
fn note(what: &str) {
    use std::io::Write;
    let Some(to) = env::var_os("DIALOG_TRACE") else { return };
    let at = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis();
    let file = fs::OpenOptions::new().append(true).create(true).open(to);
    let _ = file.and_then(|mut file| file.write_all(format!("{at} {} {what}\n", std::process::id()).as_bytes()));
}

fn answer(dialog: &Node, headers: &[String], ignore: &[String]) -> bool {
    let parts = dialog.know().map(|dialog| dialog.children).unwrap_or_default();
    let parts: Vec<(Node, Known)> = parts.into_iter().filter_map(|part| part.know().map(|known| (part, known))).collect();
    let is_about_it = parts.iter().any(|(_, part)| part.role == "AXStaticText" && headers.contains(&part.value));
    let button = parts.iter().find(|(_, part)| part.role == "AXButton" && ignore.contains(&part.title));
    is_about_it && button.is_some_and(|(button, _)| button.perform("AXPress"))
}

/// A header with the name of an app in its place, which is `%@` or, in some languages, `%[tt]@`.
fn about(app: &str, header: &str) -> Option<String> {
    let (before, rest) = header.split_once('%')?;
    let (_, after) = rest.split_once('@')?;
    Some(format!("{before}{app}{after}"))
}

fn words(names: &[&str]) -> Vec<String> {
    let mut words = Vec::new();
    for language in fs::read_dir(WORDS).into_iter().flatten().flatten() {
        let Ok(file) = fs::read(language.path().join("Localizable.strings")) else { continue };
        let Ok((list, _)) = create_with_data(CFData::from_buffer(&file), kCFPropertyListImmutable) else { continue };
        // SAFETY: it was created for us.
        let list = unsafe { CFType::wrap_under_create_rule(list) }.downcast::<CFDictionary>();
        words.extend(names.iter().filter_map(|name| {
            let word = *list.as_ref()?.find(CFString::new(name).as_CFTypeRef())?;
            // SAFETY: the list has it as long as it is there.
            unsafe { CFType::wrap_under_get_rule(word) }.downcast::<CFString>().map(|word| word.to_string())
        }));
    }
    words
}

#[cfg(test)]
mod tests {
    use super::{HEADERS, IGNORE, about, words};

    #[test]
    fn knows_the_dialog_in_every_language() {
        let buttons = words(&[IGNORE]);
        for word in ["Ignore", "Ignorer", "Ignorieren", "無視"] {
            assert!(buttons.iter().any(|known| known == word), "{word}: {buttons:?}");
        }
        let headers: Vec<_> = words(&HEADERS).iter().map(|header| about("Notes", header)).collect();
        assert!(headers.iter().all(|header| header.as_ref().is_some_and(|header| !header.contains('%'))), "{headers:?}");
        for header in ["Notes quit unexpectedly.", "Notesが予期しない理由で終了しました。"] {
            assert!(headers.iter().flatten().any(|known| known == header), "{header}: {headers:?}");
        }
    }
}
