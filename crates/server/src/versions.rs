//! Whether a command and a server fit together. What `/v1` has only ever becomes more, so most of them do.

use std::sync::atomic::{AtomicBool, Ordering};

use reqwest::{Response, StatusCode};

use crate::http::Refused;

pub const OWN: &str = env!("CARGO_PKG_VERSION");
/// The oldest command that a server takes. It has to be at least two releases behind, and changes together with `/v1`.
pub const OLDEST: &str = "0.0.1";
/// What a command calls itself in `User-Agent`, before its version.
const NAME: &str = "everytest/";
pub const AGENT: &str = concat!("everytest/", env!("CARGO_PKG_VERSION"));
/// Has the version of the server in each of its answers.
pub const VERSION: &str = "everytest-version";

/// A version without what comes before its release, as `-preview.1` does.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut numbers = version.split(['-', '+']).next()?.split('.').map(str::parse);
    let all = [numbers.next()?.ok()?, numbers.next()?.ok()?, numbers.next()?.ok()?];
    numbers.next().is_none().then_some(all)
}

/// Refuses a command that is too old. Whatever else asks, such as a browser, is none.
pub fn check(agent: Option<&str>) -> Result<(), Refused> {
    let Some(version) = agent.and_then(|agent| agent.strip_prefix(NAME)?.split(' ').next()) else { return Ok(()) };
    if numbers(version).is_none_or(|version| Some(version) >= numbers(OLDEST)) {
        return Ok(());
    }
    Err(Refused {
        status: StatusCode::UPGRADE_REQUIRED,
        message: format!(
            "it needs EveryTest {OLDEST} or newer, and this one is {version}. \
             https://everytest.dev/docs/getting-started/ says how to update"
        ),
    })
}

/// What a command knows of the version of its server.
#[derive(Default)]
pub struct Versions {
    is_told: AtomicBool,
}

impl Versions {
    /// Says once that there is something newer, and answers what to add if the server did not do what it was asked for.
    pub fn hear(&self, address: &str, answer: &Response) -> String {
        let theirs = answer.headers().get(VERSION).and_then(|version| version.to_str().ok());
        let (Some(theirs), Some(own)) = (theirs, numbers(OWN)) else { return String::new() };
        let Some(known) = numbers(theirs) else { return String::new() };
        // The last number is for mends, which nobody has to have.
        if known[..2] > own[..2] && !answer.status().is_client_error() && !self.is_told.swap(true, Ordering::Relaxed) {
            eprintln!("  {address} has EveryTest {theirs} already, and this one is {OWN}");
        }
        if known < own && matches!(answer.status(), StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED) {
            return format!(". It has EveryTest {theirs}, which may not know this yet: this one is {OWN}");
        }
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_command_that_is_too_old_is_refused() {
        for agent in [None, Some("Mozilla/5.0"), Some(AGENT), Some("everytest/99.0.0-preview.1"), Some("everytest/own build")] {
            assert!(check(agent).is_ok(), "{agent:?}");
        }
        let refused = check(Some("everytest/0.0.0-preview.2 (CI)")).unwrap_err();
        assert_eq!(refused.status, StatusCode::UPGRADE_REQUIRED);
        assert!(refused.message.contains("this one is 0.0.0-preview.2"), "{}", refused.message);
    }
}
