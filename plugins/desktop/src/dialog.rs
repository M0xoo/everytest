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
    process::running,
};

/// The program that shows it.
const SHOWN_BY: &str = "/System/Library/CoreServices/UserNotificationCenter.app/Contents/MacOS/UserNotificationCenter";
/// What its buttons say, in every language.
const WORDS: &str = "/System/Library/PrivateFrameworks/CrashReporterSupport.framework/Resources";
const IGNORE: &str = "unexpectedly_quit_ignore_button";
/// The first one after a Mac was started took 25 seconds.
const COMES_WITHIN: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_millis(3);
/// How long to go on with a program before looking whether it is still the one.
const STAYS_FOR: Duration = Duration::from_secs(1);
const STARTS_WITHIN: Duration = Duration::from_millis(50);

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
    let words = words();
    let mut answered = None;
    let end = Instant::now() + COMES_WITHIN;
    while Instant::now() < end {
        let Some(pid) = running(SHOWN_BY) else {
            thread::sleep(STARTS_WITHIN);
            continue;
        };
        let program = Node::app(pid);
        let again = Instant::now() + STAYS_FOR;
        while Instant::now() < again {
            for dialog in program.windows().unwrap_or_default() {
                let number = dialog.window_number();
                if answered != number && answer(&dialog, app, &words) {
                    answered = number;
                }
            }
            thread::sleep(PAUSE);
        }
    }
}

fn answer(dialog: &Node, app: &str, words: &[String]) -> bool {
    let parts = dialog.know().map(|dialog| dialog.children).unwrap_or_default();
    let parts: Vec<(Node, Known)> = parts.into_iter().filter_map(|part| part.know().map(|known| (part, known))).collect();
    let is_about_it = parts.iter().any(|(_, part)| part.role == "AXStaticText" && part.value.contains(app));
    let ignore = parts.iter().find(|(_, part)| part.role == "AXButton" && words.contains(&part.title));
    is_about_it && ignore.is_some_and(|(button, _)| button.perform("AXPress"))
}

fn words() -> Vec<String> {
    let languages = fs::read_dir(WORDS).into_iter().flatten().flatten();
    let word = |file| {
        let (list, _) = create_with_data(CFData::from_buffer(&fs::read(file).ok()?), kCFPropertyListImmutable).ok()?;
        // SAFETY: it was created for us.
        let list = unsafe { CFType::wrap_under_create_rule(list) }.downcast::<CFDictionary>()?;
        let word = list.find(CFString::new(IGNORE).as_CFTypeRef()).map(|word| *word)?;
        // SAFETY: the list has it as long as it is there.
        unsafe { CFType::wrap_under_get_rule(word) }.downcast::<CFString>().map(|word| word.to_string())
    };
    languages.filter_map(|language| word(language.path().join("Localizable.strings"))).collect()
}

#[cfg(test)]
mod tests {
    use super::words;

    #[test]
    fn knows_the_button_in_every_language() {
        let words = words();
        for word in ["Ignore", "Ignorer", "Ignorieren", "無視"] {
            assert!(words.iter().any(|known| known == word), "{word}: {words:?}");
        }
    }
}
