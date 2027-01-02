//! Signs people in with OAuth 2: GitHub, GitLab, Google, Microsoft, or a service that a company runs itself.

use std::time::Duration;

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    connection::Target,
    from_json, is_here, serve,
    sign_in::{BEGIN, Begin, FINISH, Finish, KIND, Page, Person},
    to_json,
};
use serde::Deserialize;
use serde_json::{Map, Value, json, value::RawValue};
use sha2::{Digest, Sha256};
use url::{Position, Url};

/// How long a service may take to answer.
const PATIENCE: Duration = Duration::from_secs(15);

struct OAuth {
    http: reqwest::Client,
    /// For a service on this computer, where no proxy leads.
    here: reqwest::Client,
}

impl OAuth {
    fn http(&self, service: &Url) -> &reqwest::Client {
        if service.host_str().is_some_and(is_here) { &self.here } else { &self.http }
    }
}

const OPTIONS: &[(&str, &str)] = &[
    ("service", "github, gitlab, google or microsoft; without it, the addresses are needed"),
    ("client-id", "What the service calls this server"),
    ("client-secret", "The secret that the service gave out"),
    ("authorize-url", "Where people agree"),
    ("token-url", "Where a code is changed for a token"),
    ("person-url", "What tells who has the token"),
    ("scope", "What the service is asked for"),
    ("id", "The field with what never changes about a person, `sub` if not given"),
    ("name", "The field with their name, `name` if not given"),
    ("since", "The field with the day on which they came to the service, if there is one"),
];

/// What `server.yml` says, on top of what is known about the `service`.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Service {
    #[serde(rename = "service")]
    _service: Option<String>,
    client_id: String,
    client_secret: String,
    authorize_url: Url,
    token_url: Url,
    /// Tells about the person who has the token.
    person_url: Url,
    #[serde(default)]
    scope: String,
    /// Which field of that has what never changes.
    #[serde(default = "sub")]
    id: String,
    #[serde(default = "name")]
    name: String,
    /// Which one has the day on which they came to the service, such as `2026-12-29T01:30:00Z`, if there is one.
    since: Option<String>,
}

fn sub() -> String {
    "sub".into()
}

fn name() -> String {
    "name".into()
}

struct Way {
    service: Service,
}

fn known(service: &str) -> Option<Value> {
    Some(match service {
        "github" => json!({
            "authorize-url": "https://github.com/login/oauth/authorize",
            "token-url": "https://github.com/login/oauth/access_token",
            "person-url": "https://api.github.com/user",
            // Without one, GitHub shows only what is public anyway.
            "scope": "",
            "id": "id",
            "name": "login",
            "since": "created_at",
        }),
        "gitlab" => json!({
            "authorize-url": "https://gitlab.com/oauth/authorize",
            "token-url": "https://gitlab.com/oauth/token",
            // What `openid` tells has no day on which somebody came.
            "person-url": "https://gitlab.com/api/v4/user",
            "scope": "read_user",
            "id": "id",
            "name": "username",
            "since": "created_at",
        }),
        "google" => json!({
            "authorize-url": "https://accounts.google.com/o/oauth2/v2/auth",
            "token-url": "https://oauth2.googleapis.com/token",
            "person-url": "https://openidconnect.googleapis.com/v1/userinfo",
            "scope": "openid profile",
        }),
        "microsoft" => json!({
            "authorize-url": "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "token-url": "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "person-url": "https://graph.microsoft.com/oidc/userinfo",
            "scope": "openid profile",
        }),
        _ => return None,
    })
}

fn read(options: Map<String, Value>) -> Result<Service> {
    let mut all = match options.get("service").and_then(Value::as_str) {
        None => Map::new(),
        Some(service) => match known(service) {
            Some(Value::Object(known)) => known,
            _ => {
                let problem = format!("oauth does not know the service {service}, only github, gitlab, google and microsoft");
                return Err(PluginError::invalid(problem + ". For another one, leave `service` out and give its addresses"));
            }
        },
    };
    all.extend(options);
    let service: Service = serde_json::from_value(all.into()).map_err(|error| PluginError::invalid(format!("oauth: {error}")))?;
    for url in [&service.authorize_url, &service.token_url, &service.person_url] {
        let is_here = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if url.scheme() != "https" && !(url.scheme() == "http" && is_here) {
            return Err(PluginError::invalid(format!("oauth: {url} has to begin with https://")));
        }
    }
    Ok(service)
}

/// When the day began that a time such as `2026-12-29T01:30:00Z` is on, in seconds since 1970.
fn day(time: &str) -> Option<u64> {
    let mut parts = time.get(..10)?.split('-').map(|part| part.parse::<u64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Counted from a 1 March, so that the day a leap year has more is the last one.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1;
    Some((days - 719_468) * 24 * 60 * 60)
}

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(PluginError::internal)?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

impl Way {
    fn begin(&self, begin: &Begin) -> Result<Page> {
        let kept = random()?;
        let mut url = self.service.authorize_url.clone();
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.service.client_id)
            .append_pair("redirect_uri", &begin.back)
            .append_pair("scope", &self.service.scope)
            .append_pair("state", &begin.state)
            .append_pair("code_challenge", &BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&kept)))
            .append_pair("code_challenge_method", "S256");
        Ok(Page { url: url.into(), kept })
    }

    async fn finish(&self, http: &reqwest::Client, finish: &Finish) -> Result<Person> {
        let Some(code) = finish.query.get("code") else {
            let reason = finish.query.get("error_description").or_else(|| finish.query.get("error"));
            return Err(PluginError::invalid(reason.map_or("nobody signed in", String::as_str)));
        };
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "authorization_code")
            .append_pair("code", code)
            .append_pair("redirect_uri", &finish.back)
            .append_pair("client_id", &self.service.client_id)
            .append_pair("client_secret", &self.service.client_secret)
            .append_pair("code_verifier", &finish.kept)
            .finish();
        let asked =
            http.post(self.service.token_url.clone()).header("content-type", "application/x-www-form-urlencoded").body(form);
        let answer = self.answer(asked).await?;
        // GitHub answers 200 when it refuses a code.
        let Some(token) = answer.get("access_token").and_then(Value::as_str) else {
            let reason = answer.get("error_description").or_else(|| answer.get("error")).and_then(Value::as_str);
            return Err(PluginError::invalid(reason.unwrap_or("the service gave no token")));
        };
        let person = self.answer(http.get(self.service.person_url.clone()).bearer_auth(token)).await?;
        let field = |name: &str| match person.get(name) {
            Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
            Some(Value::Number(number)) => Some(number.to_string()),
            _ => None,
        };
        let id = field(&self.service.id);
        let id = id.ok_or_else(|| PluginError::internal(format!("{} has no `{}`", self.service.person_url, self.service.id)))?;
        let since = self.service.since.as_ref().and_then(|name| field(name)).and_then(|time| day(&time));
        Ok(Person { name: field(&self.service.name).unwrap_or_else(|| id.clone()), id, since })
    }

    /// What the service says. An error never has what was sent, as that has secrets.
    async fn answer(&self, asked: reqwest::RequestBuilder) -> Result<Value> {
        let asked = asked.header("accept", "application/json").header("user-agent", "everytest");
        let failed = |error: reqwest::Error| {
            let mut reason: &dyn std::error::Error = &error;
            while let Some(source) = reason.source() {
                reason = source;
            }
            let place = error.url().map_or("the sign-in service", |url| url[..Position::AfterPath].trim_end_matches('/'));
            PluginError::internal(format!("cannot reach {place}: {reason}"))
        };
        let answer = asked.send().await.map_err(failed)?;
        let status = answer.status();
        let body = answer.bytes().await.map_err(failed)?;
        let value = serde_json::from_slice::<Value>(&body).ok();
        // A refused code comes with a reason and the status 400.
        match value {
            Some(value) if status.is_success() || value.get("error").is_some_and(Value::is_string) => Ok(value),
            _ => Err(PluginError::internal(format!("the sign-in service answered {status}"))),
        }
    }
}

impl Plugin for OAuth {
    type Session = Way;

    fn name(&self) -> &str {
        "oauth"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        let action =
            |name: &str, description: &str| Action { name: name.into(), description: description.into(), kind: ActionKind::Read };
        vec![action(BEGIN, "Where the browser has to go"), action(FINISH, "Who came back")]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        let settings =
            OPTIONS.iter().map(|(name, description)| Setting { name: (*name).into(), description: (*description).into() });
        Some(settings.collect())
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    async fn open(&self, config: Option<&RawValue>, _events: Events) -> Result<Way> {
        let service = read(from_json::<Target>(config)?.options)?;
        Ok(Way { service })
    }

    async fn call(&self, way: &Way, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            BEGIN => to_json(&way.begin(&from_json(params)?)?),
            FINISH => to_json(&way.finish(self.http(&way.service.token_url), &from_json(params)?).await?),
            _ => Err(PluginError::unsupported(action)),
        }
    }

    async fn close(&self, _way: &Way) -> Result<()> {
        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let client = || reqwest::Client::builder().timeout(PATIENCE).redirect(reqwest::redirect::Policy::none());
    let [http, here] = [client(), client().no_proxy()].map(|client| client.build().map_err(std::io::Error::other));
    serve(OAuth { http: http?, here: here? }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn knows_the_services_and_lets_the_file_change_them() {
        for name in ["github", "gitlab", "google", "microsoft"] {
            read(options(json!({ "service": name, "client-id": "a", "client-secret": "B" }))).unwrap();
        }
        let own = json!({ "service": "gitlab", "client-id": "a", "client-secret": "B", "token-url": "https://git.acme.com/t" });
        assert_eq!(read(options(own)).unwrap().token_url.as_str(), "https://git.acme.com/t");
    }

    #[test]
    fn knows_the_day_of_a_time() {
        assert_eq!(day("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(day("2000-02-29T12:00:00.000Z"), Some(951_782_400));
        assert_eq!(day("2027-01-01"), Some(1_798_761_600));
        for odd in ["", "yesterday", "2026-13-01T00:00:00Z", "1969-12-31T00:00:00Z", "29/12/2026"] {
            assert_eq!(day(odd), None, "{odd}");
        }
    }

    #[test]
    fn refuses_what_would_send_a_secret_in_the_open() {
        let own = json!({ "service": "gitlab", "client-id": "a", "client-secret": "B", "token-url": "http://git.acme.com/t" });
        assert!(read(options(own)).err().unwrap().message.contains("https://"));
        let own = json!({ "service": "gitlab", "client-id": "a", "client-secret": "B", "token-url": "ftp://localhost/t" });
        assert!(read(options(own)).err().unwrap().message.contains("https://"));
        let odd = read(options(json!({ "service": "gitea", "client-id": "a", "client-secret": "B" })));
        assert!(odd.err().unwrap().message.contains("gitea"));
    }
}
