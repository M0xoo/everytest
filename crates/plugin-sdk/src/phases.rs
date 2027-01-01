//! What the time of an action goes on, for `everytest profile`.
//!
//! [`spend`] says it about a future, and [`note`] about something that is over. What nobody says anything about is
//! shown as unexplained.

use std::{cell::RefCell, future::Future, time::Duration};

use everytest_protocol::Phase;
pub use everytest_protocol::phase::*;
use tokio::time::Instant;

struct Spent {
    began: Instant,
    phases: RefCell<Vec<Phase>>,
}

tokio::task_local! {
    static SPENT: Spent;
}

/// Answers what the time of `work` went on too: `whole`, unless something more exact is noted.
pub(crate) async fn of<F: Future>(whole: &str, work: F) -> (F::Output, Vec<Phase>) {
    let spent = Spent { began: Instant::now(), phases: RefCell::default() };
    let work = async {
        let outcome = spend(whole, work).await;
        (outcome, SPENT.with(|spent| spent.phases.take()))
    };
    SPENT.scope(spent, work).await
}

/// Does `work`, whose time goes on `kind`, one of the kinds in this module. What is noted inside of it is more exact and counts instead.
pub async fn spend<F: Future>(kind: &str, work: F) -> F::Output {
    // Also noted when it is given up on.
    let _noted = OnEnd { kind, began: Instant::now() };
    work.await
}

struct OnEnd<'a> {
    kind: &'a str,
    began: Instant,
}

impl Drop for OnEnd<'_> {
    fn drop(&mut self) {
        note(self.kind, None, self.began, self.began.elapsed());
    }
}

/// Notes what a time that is over went on. `detail` is shown to people and never has what a test typed.
pub fn note(kind: &str, detail: Option<String>, began: Instant, time: Duration) {
    // Work that an action left behind belongs to none.
    let _ = SPENT.try_with(|spent| {
        let phase =
            Phase { kind: kind.to_owned(), at: tenths(began.saturating_duration_since(spent.began)), ms: tenths(time), detail };
        if phase.ms > 0.0 {
            spent.phases.borrow_mut().push(phase);
        }
    });
}

/// Milliseconds with one digit after the point.
fn tenths(time: Duration) -> f64 {
    (time.as_secs_f64() * 10_000.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use tokio::time::{sleep, timeout};

    use super::*;

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    #[tokio::test(start_paused = true)]
    async fn notes_what_is_inside_of_an_action_also_when_it_is_given_up_on() {
        let work = async {
            sleep(ms(5)).await;
            spend(INPUT, async {
                sleep(ms(10)).await;
                let _ = timeout(ms(20), spend(FIND, sleep(ms(500)))).await;
            })
            .await;
        };
        let ((), phases) = of(UNEXPLAINED, work).await;
        let found: Vec<_> = phases.iter().map(|phase| (phase.kind.as_str(), phase.at, phase.ms)).collect();
        assert_eq!(found, [(FIND, 15.0, 20.0), (INPUT, 5.0, 30.0), (UNEXPLAINED, 0.0, 35.0)]);
    }

    #[tokio::test]
    async fn outside_of_an_action_nothing_is_noted() {
        note(INPUT, None, Instant::now(), ms(5));
        let ((), phases) = of(UNEXPLAINED, async {}).await;
        assert_eq!(phases, []);
    }
}
