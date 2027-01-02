//! What the server and the command say to each other, as JSON over HTTP.

use std::collections::BTreeMap;

use everytest_protocol::machines::{Reach, Wants};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use url::Url;

use crate::{jobs::Running, story::Reason};

/// How much one request can have, in bytes. Many a place that runs functions takes no more.
pub const LARGEST: usize = 4 << 20;
/// Answers [`About`].
pub const ABOUT: &str = "/v1";
/// What a key opens, for programs.
pub const OPENAPI: &str = "/v1/openapi.json";
/// Followed by a way to sign in. Sends a browser there. With [`Leaving`] in the address it ends at the command that waits for it,
/// otherwise at the path `page` of this server, with a cookie that it is signed in by.
pub const SIGN_IN: &str = "/v1/sign-in/";
/// Followed by a way to sign in, which sends the browser back here.
pub const SIGNED_IN: &str = "/v1/signed-in/";
/// `POST` gets [`Claim`] and answers [`Token`]; `DELETE` ends the token that it is asked with.
pub const TOKENS: &str = "/v1/tokens";
/// `POST` gets [`Linked`] and answers [`Token`]. Followed by the secret of a link, it is the page that signs a browser in.
pub const OWNER: &str = "/v1/owner";
/// `POST` gets [`NewJob`] and answers [`JobKey`].
pub const JOBS: &str = "/v1/jobs";
/// Followed by what `everytest server check` left in the storage, it answers whether this server has that storage.
pub const HERE: &str = "/v1/here";
/// `POST` does what is due, for a server that has no clock of its own. It does nothing that is not, so anybody may.
pub const CLOCK: &str = "/v1/clock";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub version: String,
    /// The oldest command that it takes.
    #[serde(default)]
    pub oldest: String,
    /// What `--on` calls this server.
    pub on: String,
    pub sign_in: Vec<Way>,
    /// Missing if this server has no limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<Minutes>,
}

/// How many minutes an account has in a month.
#[derive(Serialize, Deserialize)]
pub struct Minutes {
    /// For somebody who has been at a service for long enough.
    pub proven: u32,
    /// For anybody else.
    pub start: u32,
}

/// A way to sign in.
#[derive(Clone, Serialize, Deserialize)]
pub struct Way {
    pub id: String,
    /// For people to read.
    pub name: String,
}

/// The command listens on `port` of this computer, and has a secret that only it knows.
#[derive(Serialize, Deserialize)]
pub struct Leaving {
    pub port: u16,
    /// The SHA-256 of the secret.
    pub challenge: String,
}

#[derive(Serialize, Deserialize)]
pub struct Claim {
    /// What the browser brought to the command.
    pub code: String,
    /// What [`Leaving::challenge`] was made of.
    pub secret: String,
}

/// What the link for the owner ends with.
#[derive(Serialize, Deserialize)]
pub struct Linked {
    pub secret: String,
}

#[derive(Serialize, Deserialize)]
pub struct Token {
    pub token: String,
    pub name: String,
}

/// What somebody may do in an account, each also what the ones before it may.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Sees everything.
    Viewer,
    /// Also runs tests, and makes projects and keys.
    Member,
    /// Also decides who is in it.
    Owner,
}

/// Who asks: `GET /v1/me`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub id: String,
    pub name: String,
    pub accounts: Vec<Mine>,
    /// One person makes one team, so that new teams do not give new free minutes.
    pub can_make_team: bool,
}

/// A name that projects are under: somebody's own, or that of a team.
#[derive(Serialize)]
pub struct Mine {
    pub id: String,
    pub name: String,
    /// Whether it is their own and not a team.
    pub own: bool,
    pub role: Role,
    pub people: usize,
    /// The minutes used in this month.
    pub used: u32,
    /// Of so many. Missing if this server has no limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<u32>,
}

/// `POST /v1/accounts`
#[derive(Deserialize)]
pub struct NewTeam {
    pub id: String,
    /// For people to read, if it is not the id.
    pub name: Option<String>,
}

/// `GET /v1/accounts/{account}/members`
#[derive(Serialize)]
pub struct People {
    pub members: Vec<Member>,
    /// Only owners see them.
    pub invitations: Vec<Invitation>,
}

#[derive(Serialize)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub role: Role,
    /// In milliseconds since 1970, as all times.
    pub since: u64,
    /// The keys they made, which stop with them. Only owners see them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Key>,
}

/// `GET` and `POST /v1/accounts/{account}/projects`
#[derive(Serialize)]
pub struct Project {
    pub id: String,
    /// How many minutes a month it may use, if that is less than the account has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// Whether the files of a run on a machine wait here for the next one.
    pub keeps_files: bool,
}

#[derive(Deserialize)]
pub struct NewProject {
    pub id: String,
}

/// `PATCH /v1/accounts/{account}/projects/{id}`. What is left out stays as it is.
#[derive(Deserialize)]
pub struct ProjectChange {
    /// `null` takes the limit away.
    #[serde(default, deserialize_with = "told")]
    pub minutes: Option<Option<u32>>,
    pub keeps_files: Option<bool>,
}

fn told<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Option<u32>>, D::Error> {
    Option::deserialize(from).map(Some)
}

/// `GET` and `POST /v1/accounts/{account}/keys`
#[derive(Clone, Serialize)]
pub struct Key {
    pub id: String,
    pub name: String,
    pub project: String,
    /// Whether it only sees runs, and can neither send nor stop one.
    pub reads: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// The minutes used with it in this month.
    pub used: u32,
    /// The name of who made it.
    pub by: String,
    pub made: u64,
    pub ends: u64,
    /// When it was last used, give or take a minute.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<u64>,
}

#[derive(Deserialize)]
pub struct NewKey {
    pub name: String,
    pub project: String,
    /// As in [`Key`].
    #[serde(default)]
    pub reads: bool,
    pub minutes: Option<u32>,
    pub ends: Option<u64>,
}

/// The only answer that has the key itself.
#[derive(Serialize)]
pub struct MadeKey {
    pub key: String,
    #[serde(flatten)]
    pub about: Key,
}

/// What a key is for: `GET /v1/key`, asked with it.
#[derive(Clone, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct KeyFor {
    /// Which key it is, unless it is that of a job.
    #[serde(skip)]
    pub id: Option<String>,
    /// The job that it is of.
    #[serde(skip)]
    pub job: Option<Running>,
    pub name: String,
    pub account: String,
    pub project: String,
    /// Whether it only sees runs, and can neither send nor stop one.
    pub reads: bool,
    /// Milliseconds since 1970.
    pub ends: u64,
}

/// `PATCH /v1/accounts/{account}/members/{id}`
#[derive(Deserialize)]
pub struct NewRole {
    pub role: Role,
}

/// `POST /v1/accounts/{account}/invitations`
#[derive(Deserialize)]
pub struct Invite {
    /// Their name at `how`.
    pub who: String,
    /// A way to sign in of this server, or `mail`.
    pub how: String,
    pub role: Role,
}

#[derive(Serialize)]
pub struct Invitation {
    pub id: String,
    pub who: String,
    pub how: String,
    pub role: Role,
    pub made: u64,
    pub ends: u64,
    /// To hand on. Only the answer to [`Invite`] has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// What somebody sees who was invited: `GET /v1/invitations/{account}/{secret}`. `POST` there accepts it.
#[derive(Serialize)]
pub struct Invited {
    pub account: String,
    pub name: String,
    pub by: String,
    pub who: String,
    pub how: String,
    pub role: Role,
}

/// `POST /v1/accounts/{account}/repositories`: lets its CI jobs in, without a key.
#[derive(Serialize, Deserialize)]
pub struct Allow {
    pub name: String,
    /// A name among `ci` of the server; can be left out if there is one only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub way: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Repository {
    pub name: String,
    pub way: String,
    pub by: String,
    pub since: u64,
    /// When it is not allowed any more unless a job of it comes before, as long as none did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
}

/// A CI job that says where it belongs.
#[derive(Serialize, Deserialize)]
pub struct NewJob {
    /// From its CI service, for the address of this server.
    pub token: String,
    /// Such as `acme/shop`.
    pub project: String,
}

#[derive(Serialize, Deserialize)]
pub struct JobKey {
    /// To be used like a key of the project.
    pub key: String,
}

/// `POST /v1/runs/{id}/token` answers a [`JobKey`] that can only tell what happens in this run.
///
/// Asked with a key: `POST /v1/runs` begins a run, or goes on with the one that has this id already.
#[derive(Serialize, Deserialize)]
pub struct NewRun {
    /// What the command calls it.
    pub id: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
    /// The first line of what the commit says.
    pub message: Option<String>,
    pub person: Option<String>,
    pub agent: Option<String>,
    pub ci: Option<String>,
    /// How many machines of the server it wants, if any.
    #[serde(default)]
    pub machines: u32,
    /// What they have to be like.
    #[serde(default)]
    pub wants: Wants,
}

#[derive(Serialize, Deserialize)]
pub struct Begun {
    pub id: String,
    /// How many lines of its events are here already.
    pub lines: usize,
    /// Where people see it.
    pub page: String,
}

/// The answer to `POST /v1/runs/{id}/events?from=…`, whose body are the lines of `events.jsonl` from there on. Lines that are
/// here already are not taken again.
#[derive(Serialize, Deserialize)]
pub struct Heard {
    pub lines: usize,
    pub state: State,
    /// As in [`Run`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Person,
    Agent,
    Ci,
}

#[derive(Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct By {
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// For a machine.
    Waiting,
    Running,
    Passed,
    Failed,
    /// Nothing was heard of it any more, or its time was over.
    Stopped,
    /// It never began, as a limit was reached or there was no machine.
    Refused,
}

/// `GET /v1/runs/{id}`
#[derive(Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Run {
    pub id: String,
    pub number: u64,
    pub account: String,
    pub project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// The first line of what the commit says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub by: By,
    /// Milliseconds since 1970.
    pub started: u64,
    /// Milliseconds. Missing as long as it goes on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    pub state: State,
    pub tests: usize,
    /// Also those that failed or were skipped.
    pub done: usize,
    pub failed: usize,
    pub skipped: usize,
    /// What it waits for, or why it was stopped or did not begin, for people to read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// The address of the pull request that it tests.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<String>,
}

/// `GET /v1/accounts/{account}/usage`: what it used in this month.
#[derive(Serialize)]
pub struct Use {
    /// In minutes.
    pub used: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<u32>,
    /// When it begins at 0 again.
    pub renews: u64,
    /// Who used most comes first.
    pub by: Vec<Share>,
    /// Missing if this server has no machines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limits: Option<Bounds>,
    /// How many bytes its runs take.
    pub stored: u64,
}

#[derive(Serialize)]
pub struct Share {
    #[serde(flatten)]
    pub by: By,
    /// The minutes in each.
    pub projects: BTreeMap<String, u32>,
}

/// What one run gets.
#[derive(Serialize)]
pub struct Bounds {
    /// How many machines they have at once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs: Option<usize>,
    pub minutes: u32,
    pub processors: u32,
    /// In GB.
    pub memory: u32,
    /// For how many it is kept.
    pub days: u32,
}

/// `GET /v1/accounts/{account}/runs?before=…&limit=…&project=…`, the newest first.
#[derive(Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Runs {
    pub runs: Vec<Run>,
    pub more: bool,
    /// What `before` has to be for the ones before these. Missing if there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<u64>,
}

/// `GET /v1/accounts/{account}/tests?project=…&branch=…&test=…&runs=…`: how each test went in the last finished runs.
#[derive(Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Tests {
    /// The newest first.
    pub runs: Vec<Run>,
    pub tests: Vec<OverTime>,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct OverTime {
    #[serde(flatten)]
    pub name: Name,
    /// One for each of the runs, `null` where it was not among the tests.
    pub runs: Vec<Option<Outcome>>,
}

/// What a run says about one of its tests.
#[derive(Clone, Serialize, Deserialize)]
pub struct Went {
    #[serde(flatten)]
    pub name: Name,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Name {
    pub test: String,
    /// The project of the config, such as a browser.
    pub project: String,
    pub file: String,
    pub line: u32,
    pub titles: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Outcome {
    pub verdict: Verdict,
    /// Milliseconds of its last try.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// In one line, also of a try that failed before it passed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    Passed,
    /// It failed first, and then passed.
    Flaky,
    Failed,
    /// It failed, and the project says that this is fine for now.
    Aside,
    Skipped,
    /// The run was over before it ended.
    NotRun,
}

/// `GET /v1/accounts/{account}/fixes`: what the newest finished run of each project and branch says.
#[derive(Serialize)]
pub struct Fixes {
    pub tests: usize,
    pub failing: usize,
    pub fixes: Vec<Fix>,
    pub projects: Vec<Tested>,
}

/// Tests that fail for the same reason.
#[derive(Serialize)]
pub struct Fix {
    pub project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub run: String,
    #[serde(flatten)]
    pub reason: Reason,
    /// When the first run began that failed for it, with no other in between.
    pub since: u64,
    /// The run that tries it now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub again: Option<Again>,
}

#[derive(Clone, Serialize)]
pub struct Again {
    pub run: String,
    pub by: By,
    pub since: u64,
}

#[derive(Serialize)]
pub struct Tested {
    pub id: String,
    pub tests: usize,
    pub failing: usize,
}

/// What a webhook can hear of.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Happened {
    #[serde(rename = "run.started")]
    Started,
    #[serde(rename = "run.passed")]
    Passed,
    #[serde(rename = "run.failed")]
    Failed,
    /// Somebody stopped it, nothing was heard of it any more, or it got no machine.
    #[serde(rename = "run.stopped")]
    Stopped,
    /// It passed, and the run before it on the same branch failed.
    #[serde(rename = "run.recovered")]
    Recovered,
    /// Tests failed, and passed when they were tried again.
    #[serde(rename = "test.flaky")]
    Flaky,
}

impl Happened {
    pub const ALL: [Self; 6] = [Self::Started, Self::Passed, Self::Failed, Self::Stopped, Self::Recovered, Self::Flaky];
}

/// What a webhook gets.
#[derive(Serialize)]
pub struct Message<'a> {
    /// The same if it is sent again.
    pub id: &'a str,
    #[serde(rename = "type")]
    pub happened: Happened,
    pub version: u32,
    pub at: u64,
    /// Where people see the run.
    pub page: &'a str,
    pub run: Run,
    /// The run that finished before it on the same branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<&'a Previous>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub failures: &'a [Failure],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub flaky: &'a [Flaky],
}

#[derive(Serialize)]
pub struct Previous {
    pub run: String,
    pub state: State,
}

/// Why tests failed, in short.
#[derive(Serialize)]
pub struct Failure {
    pub titles: Vec<String>,
    pub file: String,
    pub line: u32,
    pub error: String,
    /// How many failed for this reason.
    pub tests: usize,
}

#[derive(Serialize)]
pub struct Flaky {
    pub titles: Vec<String>,
    pub file: String,
    pub line: u32,
}

/// `GET /v1/accounts/{account}/projects/{project}/webhooks`
#[derive(Serialize)]
pub struct Webhook {
    pub id: String,
    pub url: Url,
    pub events: Vec<Happened>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub by: String,
    pub made: u64,
    /// What became of the newest message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<Delivered>,
}

/// `POST` there
#[derive(Deserialize)]
pub struct NewWebhook {
    pub url: Url,
    /// All if nothing is said, and for a chat only that it fails and passes again.
    pub events: Option<Vec<Happened>>,
    /// Which chat of `server.yml` the address is a channel of.
    pub chat: Option<String>,
    /// Only runs of this branch. For a chat it is `main` if nothing is said.
    pub branch: Option<String>,
}

/// The only answer that has the secret.
#[derive(Serialize)]
pub struct MadeWebhook {
    pub secret: String,
    #[serde(flatten)]
    pub about: Webhook,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Delivered {
    /// To be sent, or to be tried again.
    Waiting,
    Sent,
    /// Tried too often.
    Failed,
}

/// One time that a message was sent.
#[derive(Clone, Serialize, Deserialize)]
pub struct Try {
    pub at: u64,
    /// What was answered, if anything was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `GET …/webhooks/{id}/deliveries?after=…&limit=…`, the newest first. `POST …/deliveries/{id}/again` sends one again.
#[derive(Serialize)]
pub struct Deliveries {
    pub deliveries: Vec<Delivery>,
    /// What `after` has to be for the ones before these. Missing if there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

#[derive(Serialize)]
pub struct Delivery {
    pub id: String,
    pub event: String,
    #[serde(rename = "type")]
    pub happened: Happened,
    pub run: String,
    pub at: u64,
    pub state: Delivered,
    /// When it is tried next.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<u64>,
    pub tries: Vec<Try>,
    /// What was sent. Missing if the run was removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<Box<RawValue>>,
}

/// How whoever began a run gets onto its machine.
#[derive(Serialize, Deserialize)]
pub struct OnMachine {
    /// Whether it can be used. If not, ask again a moment later.
    pub is_on: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// If there is none, all goes through the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<Reach>,
}

#[derive(Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Refusal {
    /// For people to read.
    pub error: String,
}
