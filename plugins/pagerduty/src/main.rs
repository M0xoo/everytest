//! Keeps an incident open in PagerDuty for as long as a branch fails. PagerDuty itself knows by the key which one it is.

use std::time::Duration;

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    alert::{Alert, KIND, TELL, Told},
    chat::{Message, short},
    connection::Target,
    from_json, is_here, serve, settings, to_json,
};
use reqwest::{Client, StatusCode, redirect::Policy};
use serde_json::{Value, json, value::RawValue};
use url::Url;

const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
/// How many failures an incident shows.
const SHOWN: usize = 10;
/// How many letters PagerDuty takes as the title, with room for the last one of a shortened text.
const TITLE: usize = 1023;

struct PagerDuty;

struct Api {
    http: Client,
    address: String,
    key: String,
}

impl Plugin for PagerDuty {
    type Session = Api;

    fn name(&self) -> &str {
        "pagerduty"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        vec![Action { name: TELL.into(), description: "Opens an incident, or resolves it".into(), kind: ActionKind::Act }]
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("key", "The integration key of a service, for the Events API v2"),
            ("url", "Another address than https://events.pagerduty.com, such as https://events.eu.pagerduty.com"),
        ])
    }

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Api> {
        let Target { mut options, .. } = from_json(config)?;
        let mut option = |name: &str| match options.remove(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(value)) => Ok(Some(value)),
            Some(_) => Err(PluginError::invalid(format!("`{name}` has to be a text"))),
        };
        let key = option("key")?.ok_or_else(|| PluginError::invalid("pagerduty needs the integration `key` of a service"))?;
        let address = option("url")?.unwrap_or_else(|| "https://events.pagerduty.com".to_owned());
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
        Ok(Api {
            http: http.build().map_err(PluginError::internal)?,
            address: format!("{}/v2/enqueue", address.trim_end_matches('/')),
            key,
        })
    }

    async fn call(&self, api: &Api, action: &str, params: Option<&RawValue>) -> Result<Json> {
        if action != TELL {
            return Err(PluginError::unsupported(action));
        }
        api.tell(&from_json(params)?).await?;
        to_json(&Told::default())
    }

    async fn close(&self, _: &Api) -> Result<()> {
        Ok(())
    }
}

impl Api {
    async fn tell(&self, alert: &Alert) -> Result<()> {
        let mut event = json!({
            "routing_key": self.key,
            "dedup_key": alert.key,
            "event_action": if alert.is_open { "trigger" } else { "resolve" },
        });
        if alert.is_open {
            let message: Message = from_json(Some(&alert.message))?;
            let failures = message.failures.iter().take(SHOWN);
            let failures: Vec<_> = failures.map(|failure| format!("{}: {}", failure.name(), failure.reason())).collect();
            event["payload"] = json!({
                "summary": short(&message.headline().split_whitespace().collect::<Vec<_>>().join(" "), TITLE),
                "source": format!("{}/{}", message.run.account, message.run.project),
                "severity": "error",
                "custom_details": { "commit": message.run.commit, "failures": failures },
            });
            event["client"] = "EveryTest".into();
            event["client_url"] = message.page.into();
        }
        let failed = |why: String| PluginError::internal(format!("PagerDuty: {why}"));
        let answer = self.http.post(&self.address).json(&event).send().await;
        let status = answer.map_err(|error| failed(error.without_url().to_string()))?.status();
        match status {
            StatusCode::BAD_REQUEST => Err(PluginError::invalid("PagerDuty does not take it: is the `key` right?")),
            status if !status.is_success() => Err(failed(status.to_string())),
            _ => Ok(()),
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(PagerDuty).await
}
