//! A run in the format of Chrome's trace events, which Perfetto and other viewers open.

use serde_json::{Value, json};

use super::{Run, Step, shown};

/// Each worker has room for so many rows. A viewer shows only those that have something in them.
const ROWS: usize = 100_000;

/// Rows of bars. A viewer wants those of a row to be next to or inside of each other. They come in the order they begin,
/// the longest first.
#[derive(Default)]
struct Rows(Vec<Vec<f64>>);

impl Rows {
    fn place(&mut self, from: f64, to: f64) -> usize {
        for (row, open) in self.0.iter_mut().enumerate() {
            while open.last().is_some_and(|end| *end <= from) {
                open.pop();
            }
            if open.last().is_none_or(|end| *end >= to) {
                open.push(to);
                return row;
            }
        }
        self.0.push(vec![to]);
        self.0.len() - 1
    }
}

pub fn trace(run: &Run) -> Value {
    let bar = |name: String, category: &str, row: usize, from: f64, to: f64, more: Value| {
        // Microseconds.
        let (from, to) = ((from * 1000.0).round(), (to * 1000.0).round());
        json!({
            "name": name, "cat": category, "ph": "X", "pid": 1, "tid": row, "args": more,
            "ts": from, "dur": to - from,
        })
    };
    let mut events = vec![json!({ "name": "process_name", "ph": "M", "pid": 1, "args": { "name": "everytest" } })];
    for worker in 0..run.workers() {
        for (row, name) in [(0, format!("worker {worker}")), (ROWS - 1, format!("worker {worker}: why"))] {
            let row = worker * ROWS + row;
            events.push(json!({ "name": "thread_name", "ph": "M", "pid": 1, "tid": row, "args": { "name": name } }));
            events.push(json!({ "name": "thread_sort_index", "ph": "M", "pid": 1, "tid": row, "args": { "sort_index": row } }));
        }
    }
    let mut tests: Vec<_> = run.ran().collect();
    tests.sort_by(|(a, _), (b, _)| a.worker.cmp(&b.worker).then(a.began.total_cmp(&b.began)));
    let mut over = (0, 0.0);
    for (index, (test, duration)) in tests.iter().enumerate() {
        let first = test.worker * ROWS;
        let mut rows = Rows::default();
        // When a test began is known to the millisecond, so it may seem to begin before the one in front of it is over.
        let began = if over.0 == test.worker { test.began.max(over.1) } else { test.began };
        let next = tests[index + 1..].iter().map(|(other, _)| other);
        let next = next.take_while(|other| other.worker == test.worker).map(|other| other.began).find(|next| *next > began);
        let end = next.unwrap_or(f64::MAX).min(began + super::ms(*duration));
        over = (test.worker, end);
        let at = |ms: f64| (began + ms).min(end);
        let row = first + rows.place(began, end);
        events.push(bar(test.title.clone(), "test", row, began, end, json!({})));
        let mut steps = Vec::new();
        flatten(&test.steps, &mut steps);
        // Those that run side by side do not come in the order of time.
        steps.sort_by(|a, b| a.start.total_cmp(&b.start).then(b.duration.total_cmp(&a.duration)));
        for step in steps {
            let (from, to) = (at(step.start), at(step.start + step.duration));
            let row = first + rows.place(from, to);
            let place = run.place(step);
            events.push(bar(shown(&step.title), &step.kind, row, from, to, json!({ "place": place })));
        }
        for segment in test.segments() {
            let (from, to) = (at(super::ms(segment.from)), at(super::ms(segment.to)));
            let more = json!({ "detail": segment.detail, "owner": segment.owner });
            events.push(bar(segment.kind.to_owned(), "phase", first + ROWS - 1, from, to, more));
        }
    }
    json!({ "traceEvents": events, "displayTimeUnit": "ms" })
}

fn flatten<'a>(steps: &'a [Step], into: &mut Vec<&'a Step>) {
    for step in steps {
        into.push(step);
        flatten(&step.steps, into);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Rows, trace};
    use crate::profile::tests::{run, test};

    #[test]
    fn a_test_ends_when_the_next_one_of_its_worker_begins() {
        let phases = json!([{ "kind": "code", "at": 0, "ms": 100.4 }]);
        let mut first = test("a", 0, 4, 0, phases);
        first["duration"] = json!(100.4);
        let told = trace(&run(json!([first, test("b", 0, 104, 50, json!([]))])));
        let bars = told["traceEvents"].as_array().unwrap().iter().filter(|event| event["dur"].is_number());
        let ends: Vec<_> = bars.map(|bar| bar["ts"].as_f64().unwrap() + bar["dur"].as_f64().unwrap()).collect();
        assert_eq!(ends, [104_000.0, 104_000.0, 154_000.0, 154_000.0]);
    }

    #[test]
    fn bars_never_cross_when_steps_or_tests_begin_together() {
        let step = |start: u64, duration: u64, steps: Value| json!({ "title": "s", "kind": "call", "start": start, "duration": duration, "steps": steps });
        let mut first = test("a", 0, 0, 100, json!([]));
        first["steps"] =
            json!([step(0, 100, json!([step(50, 10, json!([]))])), step(10, 20, json!([])), step(20, 70, json!([]))]);
        let mut second = test("b", 0, 200, 0, json!([{ "kind": "code", "at": 0, "ms": 0.8 }]));
        second["duration"] = json!(0.8);
        second["steps"] = json!([{ "title": "s", "kind": "call", "start": 0.2, "duration": 0.6 }]);
        let mut third = second.clone();
        third["duration"] = json!(0.4);
        let told = trace(&run(json!([first, second, third, test("d", 0, 201, 10, json!([]))])));
        let bars = told["traceEvents"].as_array().unwrap().iter().filter(|event| event["dur"].is_number());
        let bars: Vec<_> = bars.map(|bar| ["tid", "ts", "dur"].map(|of| bar[of].as_f64().unwrap())).collect();
        for [row, from, long] in &bars {
            for [other_row, other, other_long] in &bars {
                let crosses = from < other && *other < from + long && from + long < other + other_long;
                #[expect(clippy::float_cmp, reason = "rows are whole numbers")]
                let is_same = row == other_row;
                assert!(!(is_same && crosses), "{from}+{long} and {other}+{other_long} in row {row}");
            }
        }
        let tests = told["traceEvents"].as_array().unwrap().iter().filter(|event| event["cat"] == "test");
        let begin: Vec<_> = tests.map(|bar| bar["ts"].as_f64().unwrap()).collect();
        assert_eq!(begin, [0.0, 200_000.0, 200_800.0, 201_000.0]);
    }

    #[test]
    fn bars_of_a_row_never_cross() {
        let mut rows = Rows::default();
        let placed =
            [(0.0, 100.0), (10.0, 50.0), (20.0, 30.0), (40.0, 60.0), (60.0, 90.0)].map(|(from, to)| rows.place(from, to));
        assert_eq!(placed, [0, 0, 0, 1, 0]);
    }
}
