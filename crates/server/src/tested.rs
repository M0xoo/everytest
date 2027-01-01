//! How each test went in the last runs. When a run ends, that is written down in short, as nobody can read all that happened in
//! 50 runs each time somebody asks.

use std::collections::HashMap;

use everytest_protocol::{PluginError, storage::Change};
use futures_util::future::try_join_all;
use serde::{Deserialize, Serialize, de::IgnoredAny};

use crate::{
    accounts::Accounts,
    api::{OverTime, State, Tests, Went},
    http::Refused,
    runs::{Kept, Reader, file_name},
    store::{Large, new, removed},
    story::Story,
};

/// How each test of a run went, in their order.
#[derive(Serialize, Deserialize)]
struct Outcomes {
    tests: Large<Vec<Went>>,
}

fn outcomes_key(run: &str) -> String {
    format!("outcomes/{run}")
}

/// Which tests somebody asks for.
pub struct Wanted<'a> {
    pub project: Option<&'a str>,
    pub branch: Option<&'a str>,
    /// Only this one.
    pub test: Option<&'a str>,
    /// In how many runs at most.
    pub runs: usize,
}

impl Accounts {
    /// What is written down of a run that ends, maybe not for the first time.
    pub async fn outcomes(&self, run: &mut Kept, story: &Story) -> Result<Change, PluginError> {
        let tests = story.outcomes();
        run.bytes += serde_json::to_vec(&tests).map_err(PluginError::internal)?.len() as u64;
        let expires = run.expires(self.keep_runs);
        let key = outcomes_key(&run.id);
        let version = self.store.read::<IgnoredAny>(key.clone()).await?.map(|known| known.version);
        let tests = self.store.put_away(file_name(&run.id, ""), tests, expires).await?;
        Ok(Change { version, ..new(key, &Outcomes { tests }, Some(expires)) })
    }

    pub async fn without_outcomes(&self, run: &str) -> Result<(), PluginError> {
        while let Some(known) = self.store.read::<IgnoredAny>(outcomes_key(run)).await? {
            self.store.write(vec![removed(outcomes_key(run), known.version)]).await?;
        }
        Ok(())
    }

    /// The tests of the newest run come first, in its order.
    pub async fn tests(&self, reader: &Reader, account: &str, wanted: Wanted<'_>) -> Result<Tests, Refused> {
        let project = self.project_of(reader, account, wanted.project).await?;
        let project = project.ok_or_else(|| Refused::invalid("`project` has to say of which project"))?;
        let is_meant = |run: &Kept| {
            let is_branch = wanted.branch.is_none_or(|branch| run.branch.as_deref() == Some(branch));
            matches!(run.state, State::Passed | State::Failed) && run.project == project && is_branch
        };
        let (runs, _) = self.newest_runs(account, None, wanted.runs, is_meant).await?;
        let known = try_join_all(runs.into_iter().map(|run| async {
            // One that ended before the server wrote this down has none.
            let Some(known) = self.store.read::<Outcomes>(outcomes_key(&run.id)).await? else { return Ok(None) };
            let tests = self.store.bring(known.value.tests).await?;
            Ok::<_, PluginError>(Some((run, tests)))
        }));
        let (runs, outcomes): (Vec<_>, Vec<_>) = known.await?.into_iter().flatten().unzip();
        let tests = over_time(outcomes, wanted.test);
        Ok(Tests { runs: runs.into_iter().map(|run| run.shown(account)).collect(), tests })
    }
}

/// Puts together what the runs say about the same test.
fn over_time(runs: Vec<Vec<Went>>, only: Option<&str>) -> Vec<OverTime> {
    let count = runs.len();
    let mut tests: Vec<OverTime> = Vec::new();
    let mut places = HashMap::new();
    for (at, run) in runs.into_iter().enumerate() {
        for Went { name, outcome } in run {
            if only.is_some_and(|only| name.test != only) {
                continue;
            }
            let place = *places.entry(name.test.clone()).or_insert_with(|| {
                tests.push(OverTime { name, runs: vec![None; count] });
                tests.len() - 1
            });
            tests[place].runs[at] = Some(outcome);
        }
    }
    tests
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Name, Outcome, Verdict};

    fn went(test: &str, line: u32, verdict: Verdict) -> Went {
        let name = Name { test: test.into(), project: String::new(), file: "a.spec.ts".into(), line, titles: vec![test.into()] };
        Went { name, outcome: Outcome { verdict, duration: None, error: None } }
    }

    #[test]
    fn a_test_is_named_as_in_the_newest_run_and_has_a_place_for_each() {
        let runs = vec![
            vec![went("pays", 9, Verdict::Failed)],
            vec![went("gone", 1, Verdict::Passed), went("pays", 5, Verdict::Flaky)],
            vec![went("gone", 1, Verdict::Passed)],
        ];
        let tests = over_time(runs.clone(), None);
        let all: Vec<_> = tests.iter().map(|test| (test.name.test.as_str(), test.name.line)).collect();
        assert_eq!(all, [("pays", 9), ("gone", 1)]);
        let verdicts: Vec<_> = tests[0].runs.iter().map(|outcome| outcome.as_ref().map(|outcome| outcome.verdict)).collect();
        assert_eq!(verdicts, [Some(Verdict::Failed), Some(Verdict::Flaky), None]);
        assert_eq!(over_time(runs, Some("gone")).len(), 1);
    }
}
