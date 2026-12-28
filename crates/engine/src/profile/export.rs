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
        json!({
            "name": name, "cat": category, "ph": "X", "pid": 1, "tid": row, "args": more,
            "ts": (from * 1000.0).round(), "dur": ((to - from) * 1000.0).round(),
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
        let to = test.began + super::ms(duration);
        let row = first + rows.place(test.began, to);
        events.push(bar(test.title.clone(), "test", row, test.began, to, json!({})));
        let mut steps = Vec::new();
        flatten(&test.steps, &mut steps);
        for step in steps {
            let from = test.began + step.start;
            let to = from + step.duration;
            let row = first + rows.place(from, to).min(ROWS - 2);
            let place = run.place(step);
            events.push(bar(shown(&step.title), &step.kind, row, from, to, json!({ "place": place })));
        }
        for segment in test.segments() {
            let (from, to) = (test.began + super::ms(segment.from), test.began + super::ms(segment.to));
            let more = json!({ "detail": segment.detail, "owner": super::Owner::of(segment.kind) });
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
    use super::Rows;

    #[test]
    fn bars_of_a_row_never_cross() {
        let mut rows = Rows::default();
        let placed =
            [(0.0, 100.0), (10.0, 50.0), (20.0, 30.0), (40.0, 60.0), (60.0, 90.0)].map(|(from, to)| rows.place(from, to));
        assert_eq!(placed, [0, 0, 0, 1, 0]);
    }
}
