//! A run in the format of Chrome's trace events, which Perfetto and other viewers open.

use serde_json::{Value, json};

use super::{Run, Step, shown};

/// Each worker has room for so many rows.
const ROWS: usize = 100;

/// Rows of bars. A viewer wants those of a row to be next to or inside of each other.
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
    for (test, duration) in run.ran() {
        let first = test.worker * ROWS;
        let mut rows = Rows::default();
        // When a test began is known to the millisecond, so it may seem to begin before the one in front of it is over.
        let next = run.ran().filter(|(other, _)| other.worker == test.worker && other.began > test.began);
        let end = next.map(|(other, _)| other.began).fold(test.began + super::ms(duration), f64::min);
        let at = |ms: f64| (test.began + ms).min(end);
        let row = first + rows.place(test.began, end);
        events.push(bar(test.title.clone(), "test", row, test.began, end, json!({})));
        let mut steps = Vec::new();
        flatten(&test.steps, &mut steps);
        for step in steps {
            let (from, to) = (at(step.start), at(step.start + step.duration));
            let row = first + rows.place(from, to).min(ROWS - 2);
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
    use serde_json::json;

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
    fn bars_of_a_row_never_cross() {
        let mut rows = Rows::default();
        let placed =
            [(0.0, 100.0), (10.0, 50.0), (20.0, 30.0), (40.0, 60.0), (60.0, 90.0)].map(|(from, to)| rows.place(from, to));
        assert_eq!(placed, [0, 0, 0, 1, 0]);
    }
}
