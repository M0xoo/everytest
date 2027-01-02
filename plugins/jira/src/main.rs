//! Keeps an issue open in Jira for as long as a branch fails. It has a label with the key of the alert, by which it is found again.

use std::time::Duration;

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    alert::{Alert, KIND, TELL, Told},
    chat::{Message, short},
    connection::Target,
    from_json, is_here, serve, settings, to_json,
};
use reqwest::{Client, Method, StatusCode, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};
use tokio::time::timeout;
use url::Url;

/// Less than the server waits before it tells the same again.
const PATIENCE: Duration = Duration::from_secs(90);
const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
/// How many failures an issue shows.
const SHOWN: usize = 10;
/// How many letters Jira takes as the title, with room for the last one of a shortened text.
const TITLE: usize = 254;

struct Jira;

struct Api {
    http: Client,
    address: String,
    user: String,
    token: String,
    project: String,
    kind: String,
}

/// What the server keeps for the next time.
#[derive(Serialize, Deserialize)]
struct Kept {
    issue: String,
}

impl Plugin for Jira {
    type Session = Api;

    fn name(&self) -> &str {
        "jira"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        vec![Action { name: TELL.into(), description: "Opens an issue, or closes it".into(), kind: ActionKind::Act }]
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("url", "The address of your Jira, such as https://acme.atlassian.net"),
            ("user", "The mail address of whoever the token is of"),
            ("token", "An API token that may create issues and move them"),
            ("project", "The key of the project in Jira, such as SHOP"),
            ("type", "What kind of issue it is: Task if you leave it out"),
        ])
    }

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Api> {
        let Target { mut options, .. } = from_json(config)?;
        let mut option = |name: &str| match options.remove(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(value)) => Ok(Some(value)),
            Some(_) => Err(PluginError::invalid(format!("`{name}` has to be a text"))),
        };
        let kind = option("type")?.unwrap_or_else(|| "Task".to_owned());
        let mut needed = |name: &str| option(name)?.ok_or_else(|| PluginError::invalid(format!("jira needs `{name}`")));
        let address = needed("url")?;
        let url = Url::parse(&address).map_err(|error| PluginError::invalid(format!("`url` is no address: {error}")))?;
        let is_near = url.host_str().is_some_and(is_here);
        if url.scheme() != "https" && !is_near {
            return Err(PluginError::invalid("`url` has to begin with https://, as the token goes there"));
        }
        // The token would go wherever a redirect leads.
        let mut http = Client::builder().timeout(ANSWERS_WITHIN).redirect(Policy::none()).user_agent("everytest");
        if is_near {
            http = http.no_proxy();
        }
        Ok(Api {
            http: http.build().map_err(PluginError::internal)?,
            address: format!("{}/rest/api/3", address.trim_end_matches('/')),
            user: needed("user")?,
            token: needed("token")?,
            project: needed("project")?,
            kind,
        })
    }

    async fn call(&self, api: &Api, action: &str, params: Option<&RawValue>) -> Result<Json> {
        if action != TELL {
            return Err(PluginError::unsupported(action));
        }
        let told = timeout(PATIENCE, api.tell(&from_json(params)?)).await;
        to_json(&told.map_err(|_| PluginError::internal("Jira took too long"))??)
    }

    async fn close(&self, _: &Api) -> Result<()> {
        Ok(())
    }
}

impl Api {
    /// Nothing if there is no such thing.
    async fn ask(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Option<Value>> {
        let failed = |why: String| PluginError::internal(format!("Jira, {method} {path}: {why}"));
        let request = self.http.request(method.clone(), format!("{}/{path}", self.address));
        let mut request = request.basic_auth(&self.user, Some(&self.token));
        if let Some(body) = body {
            request = request.json(body);
        }
        let answer = request.send().await.map_err(|error| failed(error.without_url().to_string()))?;
        let status = answer.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let text = answer.text().await.map_err(|error| failed(error.without_url().to_string()))?;
        if !status.is_success() {
            // It says which field is wrong.
            let why = failed(format!("{status} {}", short(&text, 300)));
            return Err(if status == StatusCode::BAD_REQUEST { PluginError::invalid(why.message) } else { why });
        }
        // Moving an issue is answered with nothing.
        if text.is_empty() {
            return Ok(Some(Value::Null));
        }
        serde_json::from_str(&text).map(Some).map_err(|error| failed(error.to_string()))
    }

    async fn tell(&self, alert: &Alert) -> Result<Told> {
        let label = format!("everytest-{}", alert.key);
        let known = match alert.kept.clone().and_then(|kept| serde_json::from_value::<Kept>(kept).ok()) {
            Some(Kept { issue }) => Some(issue),
            None => self.find(&label).await?,
        };
        let Some(issue) = known else {
            return if alert.is_open { self.create(alert, &label).await } else { Ok(Told::default()) };
        };
        if !alert.is_open || alert.again {
            self.move_to(&issue, !alert.is_open).await?;
        }
        kept(issue)
    }

    async fn find(&self, label: &str) -> Result<Option<String>> {
        let query = json!({ "jql": format!("labels = \"{label}\""), "fields": ["status"], "maxResults": 1 });
        let found = self.ask(Method::POST, "search/jql", Some(&query)).await?;
        Ok(found.and_then(|found| found["issues"][0]["id"].as_str().map(ToOwned::to_owned)))
    }

    async fn create(&self, alert: &Alert, label: &str) -> Result<Told> {
        let message: Message = from_json(Some(&alert.message))?;
        let fields = json!({
            "project": { "key": self.project },
            "issuetype": { "name": self.kind },
            "summary": short(&message.headline().split_whitespace().collect::<Vec<_>>().join(" "), TITLE),
            "labels": [label],
            "description": written(&message),
        });
        let made = self.ask(Method::POST, "issue", Some(&json!({ "fields": fields }))).await?;
        let issue = made.and_then(|made| made["id"].as_str().map(ToOwned::to_owned));
        kept(issue.ok_or_else(|| PluginError::invalid("there is no Jira at this address"))?)
    }

    /// Closes an issue or opens it again, unless it is so already or somebody deleted it.
    async fn move_to(&self, issue: &str, is_done: bool) -> Result<()> {
        let is_there = |status: &Value| (status["statusCategory"]["key"] == "done") == is_done;
        let Some(now) = self.ask(Method::GET, &format!("issue/{issue}?fields=status"), None).await? else { return Ok(()) };
        if is_there(&now["fields"]["status"]) {
            return Ok(());
        }
        let path = format!("issue/{issue}/transitions");
        let ways = self.ask(Method::GET, &path, None).await?.unwrap_or_default();
        let way = ways["transitions"].as_array().into_iter().flatten().find(|way| is_there(&way["to"]));
        let Some(way) = way else {
            let what = if is_done { "close" } else { "open" };
            return Err(PluginError::invalid(format!(
                "the workflow in Jira has no way to {what} issue {issue}, or not for this user"
            )));
        };
        self.ask(Method::POST, &path, Some(&json!({ "transition": { "id": way["id"] } }))).await?;
        Ok(())
    }
}

fn kept(issue: String) -> Result<Told> {
    Ok(Told { kept: Some(serde_json::to_value(Kept { issue }).map_err(PluginError::internal)?) })
}

/// A document as Jira has them, where text from tests stays text.
fn written(message: &Message) -> Value {
    let paragraph = |content: Value| json!({ "type": "paragraph", "content": content });
    let mut parts = Vec::new();
    for failure in message.failures.iter().take(SHOWN) {
        parts.push(paragraph(json!([{ "type": "text", "text": failure.name() }])));
        parts.push(json!({ "type": "codeBlock", "content": [{ "type": "text", "text": failure.reason() }] }));
    }
    let mut last = vec![json!({
        "type": "text",
        "text": "See the run",
        "marks": [{ "type": "link", "attrs": { "href": message.page } }],
    })];
    let more = message.failures.len().saturating_sub(SHOWN);
    let more = (more > 0).then(|| format!("{more} more failures"));
    last.extend(
        message
            .commit()
            .map(ToOwned::to_owned)
            .into_iter()
            .chain(more)
            .map(|text| json!({ "type": "text", "text": format!(" · {text}") })),
    );
    parts.push(paragraph(Value::Array(last)));
    json!({ "type": "doc", "version": 1, "content": parts })
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Jira).await
}
