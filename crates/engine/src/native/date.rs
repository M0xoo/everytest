//! JavaScript's `Date`.

use std::{cell::Cell, rc::Rc};

use everytest_language::Name;
use jiff::{Timestamp, ZonedDateTime, civil::DateTime, tz::TimeZone};

use super::{
    World,
    builtins::{now, to_number},
    value::{Flow, Host, Local, Stop, Value, miss},
};

/// The furthest from 1970 that a date can be.
const LIMIT: f64 = 8.64e15;

/// Milliseconds since 1970, or not a number.
pub struct Date(Cell<f64>);

pub fn date(milliseconds: f64) -> Value {
    Value::Host(Rc::new(Date(Cell::new(clipped(milliseconds)))))
}

fn clipped(milliseconds: f64) -> f64 {
    if milliseconds.abs() <= LIMIT { milliseconds.trunc() + 0.0 } else { f64::NAN }
}

/// The milliseconds of a date.
pub fn time_of(value: &Value) -> Option<f64> {
    value.as_host::<Date>().map(|date| date.0.get())
}

/// Has a date stand for another time.
pub fn set_time(value: &Value, milliseconds: f64) {
    if let Some(date) = value.as_host::<Date>() {
        date.0.set(clipped(milliseconds));
    }
}

/// `new Date(…)`.
pub fn construct(arguments: &[Value]) -> Value {
    match arguments {
        [] => date(now()),
        [Value::Text(text)] => date(parse(text)),
        [value] => date(time_of(value).unwrap_or_else(|| to_number(value))),
        parts => date(from_parts(&numbers(parts), &TimeZone::system())),
    }
}

/// `Date.UTC(…)`.
pub fn utc(arguments: &[Value]) -> f64 {
    from_parts(&numbers(arguments), &TimeZone::UTC)
}

fn numbers(values: &[Value]) -> Vec<f64> {
    values.iter().map(to_number).collect()
}

/// The time that a year, a month from zero, a day and so on are, any of which may be too large or below zero.
fn from_parts(parts: &[f64], zone: &TimeZone) -> f64 {
    let part = |at: usize, missing: f64| parts.get(at).map_or(missing, |part| part.trunc());
    let mut year = part(0, f64::NAN);
    if (0.0..=99.0).contains(&year) {
        year += 1900.0;
    }
    let time = [part(3, 0.0), part(4, 0.0), part(5, 0.0), part(6, 0.0)];
    assemble([year, part(1, 0.0), part(2, 1.0)], time, zone)
}

#[expect(clippy::cast_possible_truncation, reason = "whole numbers that were checked to be small")]
fn assemble([year, month, day_of_month]: [f64; 3], [hour, minute, second, milli]: [f64; 4], zone: &TimeZone) -> f64 {
    let months = year * 12.0 + month;
    let milliseconds = (day_of_month - 1.0) * 86_400_000.0 + hour * 3_600_000.0 + minute * 60_000.0 + second * 1000.0 + milli;
    if !months.is_finite() || months.abs() > 108_000.0 || !milliseconds.is_finite() || milliseconds.abs() > LIMIT {
        if months.is_finite() && milliseconds.is_finite() {
            miss("a date this far away");
        }
        return f64::NAN;
    }
    let months = months as i32;
    let Ok(year) = i16::try_from(months.div_euclid(12)) else { return f64::NAN };
    let Ok(month) = i8::try_from(months.rem_euclid(12) + 1) else { return f64::NAN };
    let first = jiff::civil::Date::new(year, month, 1).map(|day| day.at(0, 0, 0, 0));
    let moment = first.and_then(|first| first.checked_add(jiff::Span::new().try_milliseconds(milliseconds as i64)?));
    moment.map_or_else(
        |_| {
            miss("a date this far away");
            f64::NAN
        },
        |moment| in_zone(moment, zone),
    )
}

fn in_zone(moment: DateTime, zone: &TimeZone) -> f64 {
    moment.to_zoned_datetime(zone.clone()).map_or(f64::NAN, |zoned| milliseconds(zoned.timestamp()))
}

#[expect(clippy::cast_precision_loss, reason = "times are far below what a number holds exactly")]
fn milliseconds(time: Timestamp) -> f64 {
    time.as_millisecond() as f64
}

/// Reads a date as `Date.parse` does: the format of JSON, and the ones people write.
pub fn parse(text: &str) -> f64 {
    let text = text.trim();
    parse_iso(text).or_else(|| parse_words(text)).unwrap_or_else(|| {
        if text.contains(|character: char| character.is_ascii_digit()) {
            miss("a date written like this");
        }
        f64::NAN
    })
}

fn parse_iso(text: &str) -> Option<f64> {
    let is_digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let (days, time) = text.split_once(['T', ' ', 't']).map_or((text, None), |(days, time)| (days, Some(time)));
    let mut parts = days.split('-');
    let year = parts.next().filter(|year| year.len() == 4 && is_digits(year))?;
    let mut small = || match parts.next() {
        Some(part) if part.len() == 2 && is_digits(part) => part.parse::<i8>().ok(),
        Some(_) => None,
        None => Some(1),
    };
    let days = jiff::civil::Date::new(year.parse().ok()?, small()?, small()?).ok()?;
    // A day alone means the one in Greenwich.
    let Some(time) = time else { return Some(in_zone(days.at(0, 0, 0, 0), &TimeZone::UTC)) };
    let (time, zone) = match time.find(['Z', 'z', '+', '-']) {
        Some(at) => (time[..at].trim_end(), offset(&time[at..])?),
        None => (time, TimeZone::system()),
    };
    Some(in_zone(days.to_datetime(clock(time)?), &zone))
}

fn offset(text: &str) -> Option<TimeZone> {
    let digits: String = text[1..].chars().filter(|character| *character != ':').collect();
    if matches!(text, "Z" | "z") {
        return Some(TimeZone::UTC);
    }
    let whole: i32 = format!("{digits:0<4}").parse().ok()?;
    let seconds = (whole / 100 * 60 + whole % 100) * 60;
    let signed = if text.starts_with('-') { -seconds } else { seconds };
    jiff::tz::Offset::from_seconds(signed).ok().map(TimeZone::fixed)
}

fn clock(text: &str) -> Option<jiff::civil::Time> {
    let (text, is_afternoon) = match text.to_ascii_lowercase() {
        lower if lower.ends_with("am") => (text[..text.len() - 2].trim(), Some(false)),
        lower if lower.ends_with("pm") => (text[..text.len() - 2].trim(), Some(true)),
        _ => (text, None),
    };
    let mut parts = text.split(':');
    let mut hour: i8 = parts.next()?.parse().ok()?;
    let minute: i8 = parts.next()?.parse().ok()?;
    let (second, fraction) = parts.next().map_or(("0", ""), |rest| rest.split_once('.').unwrap_or((rest, "")));
    let nanoseconds: i32 = format!("{fraction:0<9.9}").parse().ok()?;
    if let Some(is_afternoon) = is_afternoon {
        hour = hour % 12 + if is_afternoon { 12 } else { 0 };
    }
    jiff::civil::Time::new(hour, minute, second.parse().ok()?, nanoseconds / 1_000_000 * 1_000_000).ok()
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// Such as `Dec 25, 1995 13:30`, `25 December 1995`, `12/25/1995` and `Mon, 25 Dec 1995 13:30:00 GMT+0430`.
fn parse_words(text: &str) -> Option<f64> {
    let (mut month, mut numbers, mut time, mut zone) = (None, Vec::new(), None, None);
    // What is in brackets names the time zone once more.
    let text = text.split('(').next()?;
    let mut words = text.split([' ', ',', '/']).filter(|word| !word.is_empty()).peekable();
    while let Some(word) = words.next() {
        let begins = |name: &&str| word.len() >= 3 && word.is_char_boundary(3) && word[..3].eq_ignore_ascii_case(name);
        let zoned = word.strip_prefix("GMT").or_else(|| word.strip_prefix("UTC"));
        if word.contains(':') {
            let half = words.next_if(|next| matches!(next.to_ascii_lowercase().as_str(), "am" | "pm")).unwrap_or_default();
            time = Some(clock(&format!("{word}{half}"))?);
        } else if let Some(rest) =
            zoned.or_else(|| (word == "Z").then_some("")).or_else(|| word.starts_with(['+', '-']).then_some(word))
        {
            zone = Some(if rest.is_empty() { TimeZone::UTC } else { offset(rest)? });
        } else if let Some(at) = MONTHS.iter().position(&begins) {
            month = i8::try_from(at + 1).ok();
        } else if let Ok(number) = word.trim_end_matches("st").trim_end_matches("nd").trim_end_matches("th").parse::<i16>() {
            numbers.push(number);
        } else if !DAYS.iter().any(begins) {
            return None;
        }
    }
    let (month, days, year) = match (month, &numbers[..]) {
        (Some(month), [days, year]) if *days <= 31 => (month, *days, *year),
        (Some(month), [year, days]) => (month, *days, *year),
        (None, [year, month, days]) if *year > 31 => (i8::try_from(*month).ok()?, *days, *year),
        (None, [month, days, year]) => (i8::try_from(*month).ok()?, *days, *year),
        _ => return None,
    };
    let year = match year {
        0..=49 => year + 2000,
        50..=99 => year + 1900,
        _ => year,
    };
    let days = jiff::civil::Date::new(year, month, i8::try_from(days).ok()?).ok()?;
    let moment = days.to_datetime(time.unwrap_or(jiff::civil::Time::midnight()));
    Some(in_zone(moment, &zone.unwrap_or_else(TimeZone::system)))
}

impl Date {
    fn at(&self, zone: TimeZone) -> Option<ZonedDateTime> {
        let time = self.0.get();
        #[expect(clippy::cast_possible_truncation, reason = "a date holds whole milliseconds")]
        let time = time.is_finite().then_some(time as i64)?;
        let time = Timestamp::from_millisecond(time).ok().map(|time| time.to_zoned_datetime(zone));
        if time.as_ref().is_none_or(|time| time.year() < 0) {
            miss("a date this far away");
        }
        time
    }

    /// `getHours`, `getUTCDay` and so on.
    fn read(&self, part: &str, zone: TimeZone) -> Option<Value> {
        let read: fn(&ZonedDateTime) -> f64 = match part {
            "FullYear" => |time| time.year().into(),
            "Month" => |time| (time.month() - 1).into(),
            "Date" => |time| time.day().into(),
            "Day" => |time| time.weekday().to_sunday_zero_offset().into(),
            "Hours" => |time| time.hour().into(),
            "Minutes" => |time| time.minute().into(),
            "Seconds" => |time| time.second().into(),
            "Milliseconds" => |time| time.millisecond().into(),
            _ => return None,
        };
        Some(self.at(zone).map_or(f64::NAN, |time| read(&time)).into())
    }

    /// `setHours`, `setUTCDate` and so on, each of which can set the smaller parts too.
    fn change(&self, part: &str, zone: TimeZone, given: &[f64]) -> Option<Value> {
        let first =
            ["FullYear", "Month", "Date", "Hours", "Minutes", "Seconds", "Milliseconds"].iter().position(|name| *name == part)?;
        let last = if first < 3 { 3 } else { 7 };
        let mut parts = match self.at(zone.clone()) {
            Some(time) => {
                let small = [time.hour(), time.minute(), time.second()].map(f64::from);
                let days = [time.year().into(), f64::from(time.month() - 1), time.day().into()];
                [days[0], days[1], days[2], small[0], small[1], small[2], time.millisecond().into()]
            }
            // Only a year makes a date of what is none.
            None if first == 0 => [f64::NAN, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
            None => [f64::NAN; 7],
        };
        let given = if given.is_empty() { &[f64::NAN][..] } else { given };
        for (part, value) in parts[first..last].iter_mut().zip(given) {
            *part = value.trunc();
        }
        let [year, month, days, hour, minute, second, milli] = parts;
        self.0.set(assemble([year, month, days], [hour, minute, second, milli], &zone));
        Some(self.0.get().into())
    }

    fn format(&self, format: &str, zone: TimeZone) -> Value {
        let Some(time) = self.at(zone) else { return "Invalid Date".into() };
        if time.offset().seconds() % 60 != 0 {
            miss("a date from before time zones");
        }
        time.strftime(format).to_string().into()
    }

    fn iso(&self) -> Option<String> {
        let time = self.at(TimeZone::UTC)?;
        let year = if (0..=9999).contains(&time.year()) { format!("{:04}", time.year()) } else { format!("{:+07}", time.year()) };
        Some(format!("{year}{}.{:03}Z", time.strftime("-%m-%dT%H:%M:%S"), time.millisecond()))
    }
}

const DATE: &str = "%a %b %d %Y";
const TIME: &str = "%H:%M:%S GMT%z (%Z)";

impl Host for Date {
    fn kind(&self) -> &'static str {
        "Date"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        let local = TimeZone::system;
        let read = |rest: &str| match rest.strip_prefix("UTC") {
            Some(part) => self.read(part, TimeZone::UTC),
            None => self.read(rest, local()),
        };
        let change = |rest: &str| match rest.strip_prefix("UTC") {
            Some(part) => self.change(part, TimeZone::UTC, &numbers(&arguments)),
            None => self.change(rest, local(), &numbers(&arguments)),
        };
        let known = match &*method {
            "getTime" | "valueOf" => Some(self.0.get().into()),
            "setTime" => {
                self.0.set(clipped(numbers(&arguments).first().copied().unwrap_or(f64::NAN)));
                Some(self.0.get().into())
            }
            "getTimezoneOffset" => {
                Some(self.at(local()).map_or(f64::NAN, |time| f64::from(-time.offset().seconds()) / 60.0 + 0.0).into())
            }
            "toISOString" => {
                let text = self.iso().ok_or_else(|| Stop::named("RangeError", "Invalid time value"));
                return Box::pin(std::future::ready(text.map(Into::into)));
            }
            "toJSON" => Some(self.iso().map_or(Value::Null, Into::into)),
            "toString" => Some(self.describe().into()),
            "toDateString" => Some(self.format(DATE, local())),
            "toTimeString" => Some(self.format(TIME, local())),
            "toUTCString" | "toGMTString" => Some(self.format("%a, %d %b %Y %H:%M:%S GMT", TimeZone::UTC)),
            // How each language and country writes dates is something Node knows.
            "toLocaleString" | "toLocaleDateString" | "toLocaleTimeString" => {
                return Box::pin(async move { world.bridge.format_date(&world, self.0.get(), &method, arguments).await });
            }
            other => other.strip_prefix("get").and_then(read).or_else(|| other.strip_prefix("set").and_then(change)),
        };
        Box::pin(std::future::ready(known.ok_or_else(|| Stop::missing(&method))))
    }

    fn takes_time(&self, _: &str) -> bool {
        false
    }

    fn describe(&self) -> String {
        self.format(&format!("{DATE} {TIME}"), TimeZone::system()).to_text()
    }

    fn to_json(&self) -> Option<serde_json::Value> {
        Some(self.iso().into())
    }

    fn is_equal(&self, other: &Value) -> bool {
        let time = self.0.get();
        time_of(other).is_some_and(|other| other == time || (other.is_nan() && time.is_nan()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iso(time: f64) -> String {
        date(time).to_json().unwrap_or_default().to_string()
    }

    #[test]
    fn reads_what_people_write() {
        for (text, meant) in [
            ("2024-02-29", "2024-02-29T00:00:00.000Z"),
            ("2024-02", "2024-02-01T00:00:00.000Z"),
            ("2024-02-29T12:34:56.007Z", "2024-02-29T12:34:56.007Z"),
            ("2024-02-29T12:34+02:00", "2024-02-29T10:34:00.000Z"),
            ("Mon, 25 Dec 1995 13:30:00 GMT+0430", "1995-12-25T09:00:00.000Z"),
            ("December 25, 1995 1:30 PM UTC", "1995-12-25T13:30:00.000Z"),
            ("12/25/1995 GMT", "1995-12-25T00:00:00.000Z"),
        ] {
            assert_eq!(iso(parse(text)), format!("\"{meant}\""), "{text}");
        }
        for text in ["", "soon", "2024-13-01", "2024-02-30", "12"] {
            assert_eq!(iso(parse(text)), "null", "{text}");
        }
    }

    #[test]
    fn parts_may_overflow() {
        assert_eq!(iso(from_parts(&[2024.0, 13.0, 0.0, 25.0], &TimeZone::UTC)), "\"2025-02-01T01:00:00.000Z\"");
        assert_eq!(iso(from_parts(&[99.0], &TimeZone::UTC)), "\"1999-01-01T00:00:00.000Z\"");
    }
}
