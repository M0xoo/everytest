//! Turns what the engine knows into the events of a run.

use std::mem::take;

pub use everytest_protocol::event::{Area, Event, Listed, Problem, Seen, Shown};

use crate::worker::{PageView, SubjectView, Test};

/// What events call `test`: its id, or for one that Node reads, which has none, where it is.
pub fn name(test: &Test) -> String {
    if !test.id.is_empty() {
        return test.id.clone();
    }
    format!("{}:{}:{}:{}", test.project, test.file.display(), test.line, test.titles.join(" › "))
}

pub fn listed(test: &Test, project: &str) -> Listed {
    Listed {
        id: name(test),
        project: project.to_owned(),
        file: test.file.clone(),
        line: test.line,
        titles: test.titles.clone(),
        plugins: test.plugins.iter().map(|need| need.plugin.clone()).collect(),
    }
}

/// Takes what a report has no use for.
pub fn of_page(page: &mut PageView) -> Seen {
    Seen {
        name: "page".to_owned(),
        title: page.title.clone(),
        url: Some(page.url.clone()),
        size: page.size.take(),
        lines: page.outline.clone(),
        areas: take(&mut page.areas),
        similar: page.similar.clone(),
        similar_areas: take(&mut page.similar_areas),
    }
}

pub fn of_subject(subject: &mut SubjectView) -> Seen {
    Seen {
        name: subject.name.clone(),
        title: subject.view.title.clone(),
        size: subject.view.size.take(),
        lines: subject.view.lines.clone(),
        areas: take(&mut subject.view.areas),
        ..Seen::default()
    }
}
