//! A profile as people read it.

use std::fmt::{self, Display, Formatter};

use everytest_protocol::phase;

use super::{Comparison, Owner, Profile, Share, compare::Change};

/// Shown; `--json` has more.
const LINES: usize = 5;

/// A kind of phase in words.
fn words(kind: &str) -> &str {
    match kind {
        phase::LOAD => "a page or a screen loads",
        phase::FIND => "the element is not there yet",
        phase::VISIBLE => "the element is not visible yet",
        phase::ENABLED => "the element is not enabled yet",
        phase::STILL => "the element still moves",
        phase::COVERED => "something is in front of the element",
        phase::CONDITION => "what is expected is not so yet",
        phase::REQUEST => "a server has not answered yet",
        phase::HANDLE => "the app or a command works",
        phase::SLEEP => "fixed pauses in the tests",
        phase::CODE => "the tests' own code",
        phase::LIMIT => "waits that ran out",
        phase::START => "starting browsers, apps, devices and plugins",
        phase::CLOSE => "closing them",
        phase::INPUT => "clicking, touching and typing",
        phase::EVIDENCE => "pictures, videos and traces",
        phase::NOTICE => "making sure that the app is ready: up to one drawn frame before an action",
        phase::ENGINE => "EveryTest's own work",
        phase::UNEXPLAINED => "nothing says what it was",
        _ => "",
    }
}

const fn whose(owner: Owner) -> &'static str {
    match owner {
        Owner::App => "app",
        Owner::Test => "test",
        Owner::EveryTest => "EveryTest",
        Owner::Unexplained => "",
    }
}

fn time(ms: f64) -> String {
    if ms.abs() >= 1000.0 { format!("{:.1}s", ms / 1000.0) } else { format!("{ms:.0}ms") }
}

fn percent(part: f64, whole: f64) -> String {
    format!("{:.0} %", if whole > 0.0 { part / whole * 100.0 } else { 0.0 })
}

/// What most of a time went on.
fn mostly(phases: &[Share]) -> String {
    let mut kinds: Vec<(&Share, f64)> = Vec::new();
    for share in phases {
        match kinds
            .iter_mut()
            .find(|(known, _)| known.kind == share.kind && (known.detail == share.detail || share.detail.is_none()))
        {
            Some((_, sum)) => *sum += share.ms,
            None => kinds.push((share, share.ms)),
        }
    }
    let told = kinds.into_iter().take(2).filter(|(_, sum)| *sum >= 1.0).map(|(share, sum)| {
        let (all, part) = (time(sum), time(share.ms));
        let detail =
            share.detail.as_ref().map(|detail| if all == part { format!(" ({detail})") } else { format!(" ({detail}: {part})") });
        format!("{} {all}{}", share.kind, detail.unwrap_or_default())
    });
    told.collect::<Vec<_>>().join(", ")
}

impl Display for Profile {
    fn fmt(&self, to: &mut Formatter) -> fmt::Result {
        let Self { tests, workers, owners, .. } = self;
        let several = |count: usize| if count == 1 { "" } else { "s" };
        if self.tests == 0 {
            return writeln!(to, "  no test ran");
        }
        writeln!(
            to,
            "  {tests} test{} in {}, {workers} worker{}, busy {}",
            several(*tests),
            time(self.ms),
            several(*workers),
            percent(self.busy, 1.0)
        )?;
        let share = |part| percent(part, self.tests_ms);
        writeln!(
            to,
            "  app {}   test {}   EveryTest {}   unexplained {}",
            share(owners.app),
            share(owners.test),
            share(owners.everytest),
            share(owners.unexplained)
        )?;
        if self.findings.is_empty() {
            writeln!(to, "\n  Nothing found that would make this run much faster")?;
        } else {
            writeln!(to, "\n  What would make it faster; the times are estimates")?;
        }
        for finding in self.findings.iter().take(LINES) {
            let limit = if finding.is_at_most { "up to " } else { "about " };
            let place = finding.place.as_ref().map(|place| format!("{place}  ")).unwrap_or_default();
            writeln!(to, "    {limit}{}  {place}{}", time(finding.saves_ms), finding.evidence)?;
            writeln!(to, "             {}", finding.change)?;
        }
        if self.findings.len() > LINES {
            writeln!(to, "    and {} more with --json", self.findings.len() - LINES)?;
        }
        writeln!(to, "\n  Where the {} of the tests went", time(self.tests_ms))?;
        for phase in self.phases.iter().filter(|phase| phase.ms >= 1.0) {
            let (length, kind, owner) = (time(phase.ms), &phase.kind, whose(phase.owner));
            writeln!(to, "    {length:>7}  {kind:<12} {owner:<10} {}", words(kind))?;
        }
        if self.tried_ms >= 1.0 {
            writeln!(to, "    and {} more on tries that failed and were run again", time(self.tried_ms))?;
        }
        if self.silent > 0 {
            let (count, s) = (self.silent, several(self.silent));
            writeln!(to, "    {count} test{s} did not say what the time went on; those that run in Node do not yet")?;
        }
        writeln!(to, "\n  Slowest tests")?;
        for test in self.slowest_tests.iter().take(LINES) {
            writeln!(to, "    {:>7}  {}\n             {}", time(test.ms), test.title, mostly(&test.phases))?;
        }
        if !self.slowest_actions.is_empty() {
            writeln!(to, "\n  Slowest actions")?;
        }
        for action in self.slowest_actions.iter().take(LINES) {
            writeln!(
                to,
                "    {:>7}  {}  {}\n             {}",
                time(action.ms),
                action.place,
                action.title,
                mostly(&action.phases)
            )?;
        }
        if !self.again_and_again.is_empty() {
            writeln!(to, "\n  Set up again and again")?;
        }
        for repeated in self.again_and_again.iter().take(LINES) {
            writeln!(to, "    {:>7}  {}, {} times", time(repeated.ms), repeated.what, repeated.times)?;
        }
        writeln!(to, "\n  {} before the first test", time(self.before_ms))?;
        if let Some(end) = self.end.as_ref().filter(|end| end.alone_ms >= 1.0) {
            let what = end.file.as_ref().map_or_else(|| end.title.clone(), |file| format!("the tests of {file}"));
            writeln!(to, "  Held up the end: {what}, alone for the last {}", time(end.alone_ms))?;
        }
        Ok(())
    }
}

impl Display for Comparison {
    fn fmt(&self, to: &mut Formatter) -> fmt::Result {
        let signed = |ms: f64| format!("{}{}", if ms > 0.0 { "+" } else { "" }, time(ms));
        let told = |changes: &[Change]| {
            let large = changes.iter().take(2).filter(|change| change.ms.abs() >= 1.0);
            large.map(|change| format!("{} {}", change.kind, signed(change.ms))).collect::<Vec<_>>().join(", ")
        };
        writeln!(to, "  {} before, {} now; {} tests in both", time(self.before_ms), time(self.after_ms), self.tests)?;
        if self.added + self.removed > 0 {
            writeln!(to, "  {} new, {} gone", self.added, self.removed)?;
        }
        writeln!(to, "\n  What the tests in both spend more or less on")?;
        for change in self.phases.iter().filter(|change| change.ms.abs() >= 1.0) {
            writeln!(to, "    {:>8}  {:<12} {}", signed(change.ms), change.kind, words(&change.kind))?;
        }
        if self.changed.is_empty() {
            return writeln!(to, "\n  No test changed by more than tests do anyway");
        }
        writeln!(to, "\n  Tests that changed most")?;
        for test in &self.changed {
            let change = signed(test.after_ms - test.before_ms);
            let (before, after) = (time(test.before_ms), time(test.after_ms));
            writeln!(to, "    {change:>8}  {}  {before} → {after}\n              {}", test.title, told(&test.phases))?;
        }
        Ok(())
    }
}
