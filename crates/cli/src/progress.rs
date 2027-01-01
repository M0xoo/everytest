//! What a run does right now, to tell a coding agent early when nothing in it moves.

use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    time::Duration,
};

use everytest_protocol::event::{Event, Seen};

/// Lines of a page that an answer has at most.
const LINES: usize = 100;

/// The tests that have begun and are not over.
#[derive(Default)]
pub struct Progress {
    names: HashMap<String, String>,
    running: HashMap<String, Running>,
    /// The steps that the agent knows of.
    told: HashSet<(String, u64)>,
}

#[derive(Default)]
struct Running {
    steps: HashMap<u64, Step>,
    stuck: Option<Stuck>,
}

struct Step {
    title: String,
    start: f64,
    place: Option<String>,
}

struct Stuck {
    step: u64,
    at: f64,
    limit: f64,
    covered: Option<String>,
    view: Seen,
}

impl Progress {
    pub fn hear(&mut self, event: Event) {
        match event {
            Event::Found { tests } => self.names.extend(tests.into_iter().map(|test| {
                let name = format!("{}:{} › {}", test.file.display(), test.line, test.titles.join(" › "));
                (test.id, name)
            })),
            Event::Began { test, .. } => {
                self.told.retain(|(told, _)| *told != test);
                self.running.insert(test, Running::default());
            }
            Event::Ended { test, .. } => drop(self.running.remove(&test)),
            Event::StepBegan { test, step, title, start, file, line, .. } => {
                let Some(running) = self.running.get_mut(&test) else { return };
                let place = file.zip(line).map(|(file, line)| format!("{}:{line}", file.display()));
                running.steps.insert(step, Step { title, start, place });
            }
            Event::StepEnded { test, step, .. } => {
                let Some(running) = self.running.get_mut(&test) else { return };
                running.steps.remove(&step);
                running.stuck.take_if(|stuck| stuck.step == step);
            }
            Event::Stuck { test, step, at, limit, covered, view } => {
                if let Some(running) = self.running.get_mut(&test).filter(|running| running.steps.contains_key(&step)) {
                    running.stuck = Some(Stuck { step, at, limit, covered, view });
                }
            }
            _ => {}
        }
    }

    /// Whether every test that runs seems stuck, and the agent does not know it of all of them.
    pub fn is_stuck(&self) -> bool {
        let mut is_news = false;
        let all = self.running.iter().all(|(test, running)| {
            running.stuck.as_ref().is_some_and(|stuck| {
                is_news |= !self.told.contains(&(test.clone(), stuck.step));
                true
            })
        });
        all && is_news
    }

    /// Says what each of them waits for. They are known from then on.
    pub fn tell(&mut self) -> String {
        let mut text = String::new();
        let mut running: Vec<_> = self.running.iter().collect();
        running.sort_by_key(|(test, _)| self.names.get(*test));
        for (test, running) in running {
            let Some(stuck) = &running.stuck else { continue };
            let Some(step) = running.steps.get(&stuck.step) else { continue };
            self.told.insert((test.clone(), stuck.step));
            let seconds = |time: f64| Duration::from_secs_f64(time.max(0.0) / 1000.0).as_secs();
            let of = if stuck.limit > 0.0 { format!(". The test may take {} s", seconds(stuck.limit)) } else { String::new() };
            let place = step.place.as_ref().map(|place| format!(" at {place}")).unwrap_or_default();
            let name = self.names.get(test).unwrap_or(test);
            let _ = writeln!(text, "\n  … {name}\n\n    Seems stuck for {} s in this step{of}:", seconds(stuck.at - step.start));
            let _ = writeln!(text, "      {}{place}", step.title);
            if let Some(covered) = &stuck.covered {
                let _ = writeln!(text, "\n    {covered}");
            } else if stuck.view.similar.is_empty() {
                text += "\n    Nothing on the page matches.\n";
            } else {
                text += "\n    Nothing on the page matches. The closest:\n";
                for element in &stuck.view.similar {
                    let _ = writeln!(text, "      {element}");
                }
            }
            let _ =
                writeln!(text, "\n    The page now: {} {:?}", stuck.view.url.as_deref().unwrap_or_default(), stuck.view.title);
            for line in stuck.view.lines.iter().take(LINES) {
                let _ = writeln!(text, "      {line}");
            }
            if let Some(more @ 1..) = stuck.view.lines.len().checked_sub(LINES) {
                let _ = writeln!(text, "      … {more} more lines");
            }
        }
        text + "\n  This is a hint, not a verdict: the run still goes on, and the step may pass. Call run_tests with `go_on` to wait \
                for the end. If you know what is wrong already, mend it and run the tests again: that stops this run.\n"
    }
}
