//! How much an account may run in a month, and how much all of them together may cost.
//!
//! What a run may use at most is set aside before it begins, in the same write that begins it. So two runs cannot both take the
//! last minutes, and the budget is never passed. What it did not use is there again when it has ended.

use std::collections::BTreeMap;

use everytest_protocol::machines::Offer;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::api::By;

const DAY: u64 = 24 * 60 * 60;
/// How old an account at a service has to be before it counts, in seconds.
const OLD: u64 = 30 * DAY;
/// How long it is known what was used, in seconds.
const KNOWN_FOR: u64 = 400 * DAY;
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// What `server.yml` says.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields, default)]
pub struct Limits {
    /// For each account in a month.
    pub minutes: Option<u32>,
    /// The same for somebody whose accounts at all services are new.
    pub start_minutes: Option<u32>,
    /// How many machines the runs of an account have at once.
    pub runs: Option<usize>,
    /// How many machines are on at once, for all accounts.
    pub machines: Option<usize>,
    /// How many minutes one run may take.
    pub longest: u32,
    /// How often a key may read in a minute.
    pub requests: u32,
    /// For all accounts in a month, in dollars.
    pub budget: Option<f64>,
    /// Gets a message when most of the budget is used, and when all is.
    pub tell: Option<Url>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            minutes: None,
            start_minutes: None,
            runs: None,
            machines: None,
            longest: 60,
            requests: 600,
            budget: None,
            tell: None,
        }
    }
}

impl Limits {
    /// How many minutes an account has, whose maker has or has not an account somewhere that is old enough.
    pub fn of(&self, is_proven: bool) -> Option<u32> {
        if is_proven { self.minutes } else { self.start_minutes.or(self.minutes) }
    }
}

/// Whether an account that was made at `since` is old enough.
pub fn is_old(since: u64, now: u64) -> bool {
    since.saturating_add(OLD) <= now
}

/// The day that has this second since 1970, such as `2026-12-30`.
pub fn day(seconds: u64) -> String {
    let month = Month::at(seconds);
    format!("{}-{:02}", month.key(), (seconds - month.begins()) / DAY + 1)
}

/// A calendar month, by the clock of UTC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Month {
    year: u64,
    /// From 1 on.
    month: u64,
}

impl Month {
    /// The month that has this second since 1970.
    pub fn at(seconds: u64) -> Self {
        // Counted from a 1 March, so that the day a leap year has more is the last one.
        let days = seconds / DAY + 719_468;
        let era = days / 146_097;
        let day = days % 146_097;
        let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let month = (5 * day + 2) / 153;
        let (year, month) = (era * 400 + year, if month < 10 { month + 3 } else { month - 9 });
        Self { year: if month <= 2 { year + 1 } else { year }, month }
    }

    pub fn next(self) -> Self {
        if self.month == 12 { Self { year: self.year + 1, month: 1 } } else { Self { month: self.month + 1, ..self } }
    }

    pub fn before(self) -> Self {
        if self.month == 1 { Self { year: self.year - 1, month: 12 } } else { Self { month: self.month - 1, ..self } }
    }

    /// Its first second since 1970.
    pub fn begins(self) -> u64 {
        let year = if self.month <= 2 { self.year - 1 } else { self.year };
        let month = if self.month > 2 { self.month - 3 } else { self.month + 9 };
        let day = (153 * month + 2) / 5;
        let of_era = year % 400;
        (year / 400 * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + day - 719_468) * DAY
    }

    pub fn name(self) -> &'static str {
        MONTHS[usize::try_from(self.month - 1).unwrap_or_default()]
    }

    pub fn key(self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }

    /// When nobody needs to know any more what was used in it.
    pub fn forgotten(self) -> u64 {
        self.begins() + KNOWN_FOR
    }
}

/// How `seconds` is written down. Servers of December 2026 wrote `minutes` instead, which are read as well.
mod length_of {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Length {
        Seconds(u32),
        Minutes(u32),
    }

    #[allow(clippy::trivially_copy_pass_by_ref)]
    pub fn serialize<S: Serializer>(seconds: &u32, serializer: S) -> Result<S::Ok, S::Error> {
        Length::Seconds(*seconds).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
        Ok(match Length::deserialize(deserializer)? {
            Length::Seconds(seconds) => seconds,
            Length::Minutes(minutes) => minutes.saturating_mul(60),
        })
    }
}

/// What an account used in a month.
#[derive(Default, Serialize, Deserialize)]
pub struct Used {
    #[serde(flatten, with = "length_of")]
    pub seconds: u32,
    pub parts: Vec<Part>,
    /// What is set aside for the machines that are on, by their names.
    pub held: BTreeMap<String, Part>,
}

/// The time of one who ran something in one project.
#[derive(Clone, Serialize, Deserialize)]
pub struct Part {
    /// The key it was done with.
    pub key: Option<String>,
    pub by: By,
    pub project: String,
    #[serde(flatten, with = "length_of")]
    pub seconds: u32,
}

impl Used {
    /// Gives back what was set aside for a machine, and counts what it used: with who it was and for what, if it still `has_names`.
    pub fn end(&mut self, name: &str, seconds: u32, has_names: bool) {
        let Some(held) = self.held.remove(name) else { return };
        self.seconds += seconds;
        if !has_names || seconds == 0 {
            return;
        }
        let is_same = |part: &&mut Part| {
            part.key == held.key && part.project == held.project && part.by.kind == held.by.kind && part.by.name == held.by.name
        };
        match self.parts.iter_mut().find(is_same) {
            Some(part) => part.seconds += seconds,
            None => self.parts.push(Part { seconds, ..held }),
        }
    }

    /// How many seconds the parts have that `is_meant` picks: those used, and those set aside.
    pub fn sum(&self, is_meant: impl Fn(&Part) -> bool) -> (u32, u32) {
        let sum = |parts: &mut dyn Iterator<Item = &Part>| parts.filter(|part| is_meant(part)).map(|part| part.seconds).sum();
        (sum(&mut self.parts.iter()), sum(&mut self.held.values()))
    }
}

/// What all accounts together cost in a month, in millionths of a dollar.
#[derive(Default, Serialize, Deserialize)]
pub struct Spent {
    pub cost: u64,
    /// Of how much of the budget somebody was told already, in percent.
    pub told: u8,
    /// The machines, by their names.
    pub going: BTreeMap<String, Going>,
}

/// A machine that a run has.
#[derive(Clone, Serialize, Deserialize)]
pub struct Going {
    pub run: String,
    /// A server before this one did not write it down.
    #[serde(default)]
    pub account: String,
    /// Where its account keeps what it used.
    pub used: String,
    /// In milliseconds since 1970.
    pub since: u64,
    /// How many seconds it may take.
    #[serde(flatten, with = "length_of")]
    pub seconds: u32,
    /// The most that it can cost.
    pub most: u64,
    pub is_on: bool,
    /// What it is waited for, if its plugin says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// How often it did not start.
    pub failed: u32,
    /// Until when somebody else looks after it, in milliseconds since 1970. Whoever does may stop at any moment.
    pub busy: u64,
}

impl Going {
    /// In milliseconds since 1970.
    pub fn deadline(&self) -> u64 {
        self.since + u64::from(self.seconds) * 1000
    }
}

impl Spent {
    /// What is set aside for the runs that go on.
    pub fn held(&self) -> u64 {
        self.going.values().map(|going| going.most).sum()
    }

    /// How much of the budget is used that nobody was told of yet, in percent.
    pub fn news(&self, budget: Option<f64>, is_over: bool) -> Option<u8> {
        let budget = millionths(budget?);
        let level = match self.cost {
            cost if is_over || cost >= budget => 100,
            cost if cost * 100 >= budget * 80 => 80,
            _ => return None,
        };
        (level > self.told).then_some(level)
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn millionths(dollars: f64) -> u64 {
    (dollars.max(0.0) * 1e6).ceil() as u64
}

/// The most that a machine costs that is on for so long.
pub fn most(offer: &Offer, seconds: u32) -> u64 {
    millionths(offer.start) + (millionths(offer.minute) * u64::from(seconds)).div_ceil(60)
}

/// How many seconds a machine can be on for so much.
#[allow(clippy::cast_possible_truncation)]
pub fn lasts(offer: &Offer, cost: u64) -> u32 {
    let rest = cost.saturating_sub(millionths(offer.start)).saturating_mul(60);
    rest.checked_div(millionths(offer.minute)).unwrap_or(0).min(u32::MAX.into()) as u32
}

/// How many seconds something took. One that has begun counts.
pub fn seconds(since: u64, until: u64) -> u32 {
    u32::try_from(until.saturating_sub(since).div_ceil(1000)).unwrap_or(u32::MAX).max(1)
}

/// So many seconds as minutes. One that has begun counts.
pub fn minutes(seconds: u32) -> u32 {
    seconds.div_ceil(60)
}

/// So many seconds, for people to read.
pub fn length(seconds: u32) -> String {
    match (seconds / 60, seconds % 60) {
        (minutes, 0) => format!("{minutes} min"),
        (0, seconds) => format!("{seconds} s"),
        (minutes, seconds) => format!("{minutes} min {seconds} s"),
    }
}

/// What there is to say to a run that wants something of which only so much is there.
#[derive(Debug, PartialEq)]
pub enum Left {
    /// This much, which may be less than it asked for.
    Some(u32),
    /// Nothing now, but runs that go on may leave something.
    Later,
    Nothing,
}

/// What is left of `limit` for a run that would take `wanted`, and for which less than `least` is nothing.
pub fn left(limit: Option<u32>, (used, held): (u32, u32), wanted: u32, least: u32) -> Left {
    let Some(limit) = limit else { return Left::Some(wanted) };
    match limit.saturating_sub(used) {
        rest if rest < least => Left::Nothing,
        rest if rest < held + least => Left::Later,
        rest => Left::Some(wanted.min(rest - held)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::api::Kind;

    #[test]
    fn knows_the_months() {
        for (seconds, key, name) in [
            (0, "1970-01", "January"),
            (951_782_399, "2000-02", "February"),
            (951_868_800, "2000-03", "March"),
            (1_798_761_599, "2026-12", "December"),
            (1_798_761_600, "2027-01", "January"),
        ] {
            let month = Month::at(seconds);
            assert_eq!((month.key().as_str(), month.name()), (key, name), "{seconds}");
        }
        let mut month = Month::at(0);
        for _ in 0..12 * 200 {
            let next = month.next();
            assert_eq!((Month::at(next.begins()), Month::at(next.begins() - 1), next.before()), (next, month, month));
            month = next;
        }
    }

    #[test]
    fn a_run_gets_what_no_other_has() {
        assert_eq!(left(None, (900, 90), 10, 1), Left::Some(10));
        assert_eq!(left(Some(200), (100, 10), 10, 1), Left::Some(10));
        assert_eq!(left(Some(200), (185, 10), 10, 1), Left::Some(5));
        assert_eq!(left(Some(200), (190, 10), 10, 1), Left::Later);
        assert_eq!(left(Some(200), (200, 0), 10, 1), Left::Nothing);
        // The limit fell while something was going on.
        assert_eq!(left(Some(50), (45, 10), 10, 1), Left::Later);
        assert_eq!(left(Some(50), (120, 10), 10, 1), Left::Nothing);
        assert_eq!(left(Some(50), (45, 0), 10, 6), Left::Nothing);
        assert_eq!(left(Some(50), (35, 10), 10, 6), Left::Later);
    }

    #[test]
    fn a_second_that_began_counts() {
        assert_eq!([0, 1, 1000, 1001].map(|took| seconds(5, 5 + took)), [1, 1, 1, 2]);
        assert_eq!([0, 1, 60, 61].map(minutes), [0, 1, 1, 2]);
        assert_eq!([20, 60, 90].map(length), ["20 s", "1 min", "1 min 30 s"]);
        let offer = Offer { processors: 2, memory: 4, start: 0.5, minute: 0.1, least: 0, problems: Vec::new() };
        assert_eq!([0, 30, 60].map(|seconds| most(&offer, seconds)), [500_000, 550_000, 600_000]);
        assert_eq!([0, 500_000, 550_000, 551_000].map(|cost| lasts(&offer, cost)), [0, 0, 30, 30]);
    }

    #[test]
    fn counts_what_a_run_used_once() {
        let by = By { name: "Rosa".into(), kind: Kind::Person };
        let part = Part { key: Some("k".into()), by, project: "shop".into(), seconds: 10 };
        let mut used = Used::default();
        for run in ["a", "b", "c"] {
            used.held.insert(run.into(), part.clone());
        }
        used.end("a", 3, true);
        used.end("a", 3, true);
        used.end("b", 2, false);
        assert_eq!((used.seconds, used.parts.len(), used.sum(|part| part.project == "shop")), (5, 1, (3, 10)));
    }

    #[test]
    fn reads_minutes_as_seconds() {
        let by = json!({ "name": "Rosa", "kind": "person" });
        let part = |length: &str, count: u32| json!({ "key": null, "by": by, "project": "shop", length: count });
        let whole = |length: &str, count: u32| json!({ length: count, "parts": [part(length, count)], "held": { "a": part(length, count) } });
        let used: Used = serde_json::from_value(whole("minutes", 2)).unwrap();
        assert_eq!(serde_json::to_value(used).unwrap(), whole("seconds", 120));
        let used: Used = serde_json::from_value(whole("seconds", 7)).unwrap();
        assert_eq!(serde_json::to_value(used).unwrap(), whole("seconds", 7));
    }

    #[test]
    fn tells_of_the_budget_once() {
        let news = |cost, told, is_over| Spent { cost, told, going: BTreeMap::new() }.news(Some(10.0), is_over);
        assert_eq!(news(7_999_999, 0, false), None);
        assert_eq!(news(8_000_000, 0, false), Some(80));
        assert_eq!(news(9_000_000, 80, false), None);
        assert_eq!(news(9_000_000, 80, true), Some(100));
        assert_eq!(news(10_000_000, 100, true), None);
    }

    #[test]
    fn names_a_day() {
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(1_709_164_800), "2024-02-29");
        assert_eq!(day(1_798_674_000), "2026-12-30");
    }
}
