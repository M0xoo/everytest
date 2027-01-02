//! Tells a merge request on GitLab how its runs go: one comment for each project, which every run renews. The pipeline shows the
//! job itself, so there is no status besides.

use std::time::Duration;

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    chat::{Message, short},
    connection::Target,
    from_json, is_here,
    news::{KIND, TELL, Tell, Told},
    serve, settings, to_json,
};
use reqwest::{Client, Method, StatusCode, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};
use tokio::time::timeout;
use url::Url;

/// Less than the server waits before it has the merge request told again.
const PATIENCE: Duration = Duration::from_secs(90);
const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
/// How many failures a comment shows.
const SHOWN: usize = 10;
const PAGE: usize = 100;

struct GitLab;

struct Api {
    http: Client,
    address: String,
    token: String,
}

/// What the server keeps for the next time.
#[derive(Serialize, Deserialize)]
struct Kept {
    note: u64,
}

impl Plugin for GitLab {
    type Session = Api;

    fn name(&self) -> &str {
        "gitlab"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        vec![Action { name: TELL.into(), description: "Tells a merge request of a run".into(), kind: ActionKind::Act }]
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("token", "An access token of the project or group that may write comments"),
            ("url", "The address of your own GitLab, such as https://gitlab.example.com"),
        ])
    }

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Api> {
        let Target { mut options, .. } = from_json(config)?;
        let mut option = |name: &str| match options.remove(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(value)) => Ok(Some(value)),
            Some(_) => Err(PluginError::invalid(format!("`{name}` has to be a text"))),
        };
        let token = option("token")?.ok_or_else(|| PluginError::invalid("gitlab needs a `token` that may write comments"))?;
        Api::new(&option("url")?.unwrap_or_else(|| "https://gitlab.com".to_owned()), token)
    }

    async fn call(&self, api: &Api, action: &str, params: Option<&RawValue>) -> Result<Json> {
        if action != TELL {
            return Err(PluginError::unsupported(action));
        }
        let told = timeout(PATIENCE, api.tell(&from_json(params)?)).await;
        to_json(&told.map_err(|_| PluginError::internal("GitLab took too long"))??)
    }

    async fn close(&self, _: &Api) -> Result<()> {
        Ok(())
    }
}

impl Api {
    fn new(address: &str, token: String) -> Result<Self> {
        let url = Url::parse(address).map_err(|error| PluginError::invalid(format!("`url` is no address: {error}")))?;
        let is_near = url.host_str().is_some_and(is_here);
        if url.scheme() != "https" && !is_near {
            return Err(PluginError::invalid("`url` has to begin with https://, as the token goes there"));
        }
        // The token would go wherever a redirect leads.
        let mut http = Client::builder().timeout(ANSWERS_WITHIN).redirect(Policy::none()).user_agent("everytest");
        if is_near {
            http = http.no_proxy();
        }
        let http = http.build().map_err(PluginError::internal)?;
        Ok(Self { http, address: format!("{}/api/v4", address.trim_end_matches('/')), token })
    }

    /// Nothing if there is no such thing.
    async fn ask(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Option<Value>> {
        let failed = |why: String| PluginError::internal(format!("GitLab, {method} {path}: {why}"));
        let mut request =
            self.http.request(method.clone(), format!("{}/{path}", self.address)).header("PRIVATE-TOKEN", &self.token);
        if let Some(body) = body {
            request = request.json(body);
        }
        let answer = request.send().await.map_err(|error| failed(error.without_url().to_string()))?;
        let status = answer.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(failed(status.to_string()));
        }
        answer.json().await.map(Some).map_err(|error| failed(error.without_url().to_string()))
    }

    async fn tell(&self, tell: &Tell) -> Result<Told> {
        let message: Message = from_json(Some(&tell.message))?;
        // Until it is over, people see that in the pipeline.
        if message.happened == "run.started" {
            return Ok(Told { kept: None });
        }
        let number = tell.pull.trim_end_matches('/').rsplit('/').next().and_then(|number| number.parse::<u64>().ok());
        let number = number.ok_or_else(|| PluginError::invalid("the address of the merge request has no number"))?;
        // By its number, as another project can have got the name since.
        let project: u64 = tell.id.parse().map_err(|_| PluginError::invalid("GitLab numbers its projects"))?;
        let notes = format!("projects/{project}/merge_requests/{number}/notes");
        let mark = format!("<!-- everytest {} -->", tell.project);
        let body = json!({ "body": format!("{mark}\n{}", written(&message)) });
        let known = match tell.kept.clone().and_then(|kept| serde_json::from_value::<Kept>(kept).ok()) {
            Some(Kept { note }) => Some(note),
            None => self.find(&notes, &mark).await?,
        };
        if let Some(note) = known
            && self.ask(Method::PUT, &format!("{notes}/{note}"), Some(&body)).await?.is_some()
        {
            return kept(note);
        }
        // The first one, or somebody deleted it.
        let Some(made) = self.ask(Method::POST, &notes, Some(&body)).await? else {
            return Err(PluginError::invalid(format!(
                "{} has no merge request {number}, or the token may not write there",
                tell.repository
            )));
        };
        kept(made["id"].as_u64().ok_or_else(|| PluginError::internal("GitLab gave the comment no number"))?)
    }

    /// A comment of ours from before, if the server does not know about it. Anybody can write the mark, so the author counts too.
    async fn find(&self, notes: &str, mark: &str) -> Result<Option<u64>> {
        let me = self.ask(Method::GET, "user", None).await?.unwrap_or_default();
        for page in 1.. {
            let path = format!("{notes}?sort=asc&per_page={PAGE}&page={page}");
            let found = self.ask(Method::GET, &path, None).await?.unwrap_or_default();
            let found = found.as_array().map(Vec::as_slice).unwrap_or_default();
            let own = found.iter().find(|note| {
                me["id"].is_u64()
                    && note["author"]["id"] == me["id"]
                    && note["body"].as_str().is_some_and(|body| body.starts_with(mark))
            });
            if own.is_some() || found.len() < PAGE {
                return Ok(own.and_then(|note| note["id"].as_u64()));
            }
        }
        Ok(None)
    }
}

fn kept(note: u64) -> Result<Told> {
    Ok(Told { kept: Some(serde_json::to_value(Kept { note }).map_err(PluginError::internal)?) })
}

fn written(message: &Message) -> String {
    let mut text = format!("**EveryTest** {}\n\n", code(&message.headline()));
    text.extend(message.run.why.iter().map(|why| format!("{}\n\n", code(&short(why, 300)))));
    for failure in message.failures.iter().take(SHOWN) {
        // GitLab does what a line says that begins with /, such as /merge, so no line begins with what a test says.
        let reason: String = failure.reason().lines().map(|line| format!("| {}\n", without_ticks(line))).collect();
        text += &format!("{}\n\n```text\n{reason}```\n\n", code(&failure.name()));
    }
    let more = message.failures.len().saturating_sub(SHOWN);
    let more = if more > 0 { format!(" · {more} more reasons") } else { String::new() };
    let commit = message.commit().map(|commit| format!(" · {}", code(commit))).unwrap_or_default();
    text + &format!("[See the run]({}){commit}{more}\n", message.page)
}

/// As code in a line: no links, no HTML, and nobody is called.
fn code(text: &str) -> String {
    format!("`{}`", without_ticks(&text.split_whitespace().collect::<Vec<_>>().join(" ")))
}

/// Text that cannot end the code it is in: with a letter that looks like a `.
fn without_ticks(text: &str) -> String {
    text.replace('`', "ˋ").replace('\r', " ")
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(GitLab).await
}
