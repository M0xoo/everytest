//! Keeps an issue open in Linear for as long as a branch fails. Its id is the key of the alert, so there cannot be a second one.

use std::time::Duration;

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    alert::{Alert, KIND, TELL, Told},
    chat::{Message, code, short, without_ticks},
    connection::Target,
    from_json, is_here, serve, settings, to_json,
};
use reqwest::{Client, redirect::Policy};
use serde_json::{Value, json, value::RawValue};
use tokio::time::timeout;
use url::Url;

/// Less than the server waits before it tells the same again.
const PATIENCE: Duration = Duration::from_secs(90);
const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
/// How many failures an issue shows.
const SHOWN: usize = 10;
const TITLE: usize = 250;

/// Also one in the trash, as its id cannot be had again.
const FIND: &str =
    "query($key: ID!) { issues(filter: { id: { eq: $key } }, includeArchived: true) { nodes { state { type } } } }";
const TEAM: &str =
    "query($team: String!) { teams(filter: { key: { eq: $team } }) { nodes { id states { nodes { id type position } } } } }";

struct Linear;

struct Api {
    http: Client,
    address: String,
    key: String,
    team: String,
}

impl Plugin for Linear {
    type Session = Api;

    fn name(&self) -> &str {
        "linear"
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
            ("key", "An API key that may read and write in the team"),
            ("team", "What the issues of the team begin with, such as SHOP"),
            ("url", "Another address than https://api.linear.app/graphql"),
        ])
    }

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Api> {
        let Target { mut options, .. } = from_json(config)?;
        let mut option = |name: &str| match options.remove(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(value)) => Ok(Some(value)),
            Some(_) => Err(PluginError::invalid(format!("`{name}` has to be a text"))),
        };
        let address = option("url")?.unwrap_or_else(|| "https://api.linear.app/graphql".to_owned());
        let mut needed = |name: &str| option(name)?.ok_or_else(|| PluginError::invalid(format!("linear needs `{name}`")));
        let url = Url::parse(&address).map_err(|error| PluginError::invalid(format!("`url` is no address: {error}")))?;
        let is_near = url.host_str().is_some_and(is_here);
        if url.scheme() != "https" && !is_near {
            return Err(PluginError::invalid("`url` has to begin with https://, as the key goes there"));
        }
        // The key would go wherever a redirect leads.
        let mut http = Client::builder().timeout(ANSWERS_WITHIN).redirect(Policy::none()).user_agent("everytest");
        if is_near {
            http = http.no_proxy();
        }
        Ok(Api { http: http.build().map_err(PluginError::internal)?, address, key: needed("key")?, team: needed("team")? })
    }

    async fn call(&self, api: &Api, action: &str, params: Option<&RawValue>) -> Result<Json> {
        if action != TELL {
            return Err(PluginError::unsupported(action));
        }
        let told = timeout(PATIENCE, api.tell(&from_json(params)?)).await;
        to_json(&told.map_err(|_| PluginError::internal("Linear took too long"))??)
    }

    async fn close(&self, _: &Api) -> Result<()> {
        Ok(())
    }
}

impl Api {
    async fn ask(&self, query: &str, variables: &Value) -> Result<Value> {
        let failed = |why: String| PluginError::internal(format!("Linear: {why}"));
        let request = self.http.post(&self.address).header("Authorization", &self.key);
        let answer = request.json(&json!({ "query": query, "variables": variables })).send().await;
        let answer = answer.map_err(|error| failed(error.without_url().to_string()))?;
        let status = answer.status();
        let said: Value = answer.json().await.map_err(|_| failed(status.to_string()))?;
        if let Some(error) = said["errors"][0]["message"].as_str() {
            return Err(failed(short(error, 300)));
        }
        if !status.is_success() {
            return Err(failed(status.to_string()));
        }
        Ok(said["data"].clone())
    }

    async fn tell(&self, alert: &Alert) -> Result<Told> {
        let known = self.ask(FIND, &json!({ "key": alert.key })).await?;
        match known["issues"]["nodes"][0]["state"]["type"].as_str() {
            None if alert.is_open => self.create(alert).await?,
            None => {}
            Some(state) => {
                let is_closed = ["completed", "canceled", "duplicate"].contains(&state);
                if is_closed == alert.is_open && (!alert.is_open || alert.again) {
                    self.move_to(&alert.key, if alert.is_open { "unstarted" } else { "completed" }).await?;
                }
            }
        }
        Ok(Told::default())
    }

    async fn create(&self, alert: &Alert) -> Result<()> {
        let message: Message = from_json(Some(&alert.message))?;
        let issue = json!({
            "id": alert.key,
            "teamId": self.team().await?["id"],
            "title": short(&message.headline().split_whitespace().collect::<Vec<_>>().join(" "), TITLE),
            "description": written(&message),
        });
        self.ask("mutation($issue: IssueCreateInput!) { issueCreate(input: $issue) { success } }", &json!({ "issue": issue }))
            .await?;
        Ok(())
    }

    async fn team(&self) -> Result<Value> {
        let mut found = self.ask(TEAM, &json!({ "team": self.team })).await?;
        let team = found["teams"]["nodes"][0].take();
        if team.is_null() {
            return Err(PluginError::invalid(format!("Linear has no team {}, or not for this key", self.team)));
        }
        Ok(team)
    }

    /// To the first state of a type.
    async fn move_to(&self, issue: &str, kind: &str) -> Result<()> {
        let team = self.team().await?;
        let states = team["states"]["nodes"].as_array().into_iter().flatten().filter(|state| state["type"] == kind);
        let place = |state: &Value| state["position"].as_f64().unwrap_or_default();
        let state = states.min_by(|one, other| place(one).total_cmp(&place(other)));
        let state = state.ok_or_else(|| PluginError::invalid(format!("the team {} has no state that is {kind}", self.team)))?;
        let change = json!({ "issue": issue, "state": state["id"] });
        let query =
            "mutation($issue: String!, $state: String!) { issueUpdate(id: $issue, input: { stateId: $state }) { success } }";
        self.ask(query, &change).await?;
        Ok(())
    }
}

fn written(message: &Message) -> String {
    let mut text = String::new();
    for failure in message.failures.iter().take(SHOWN) {
        text += &format!("{}\n\n```text\n{}\n```\n\n", code(&failure.name()), without_ticks(&failure.reason()));
    }
    let more = message.failures.len().saturating_sub(SHOWN);
    let more = if more > 0 { format!(" · {more} more failures") } else { String::new() };
    let commit = message.commit().map(|commit| format!(" · {}", code(commit))).unwrap_or_default();
    text + &format!("[See the run]({}){commit}{more}\n", message.page)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Linear).await
}
