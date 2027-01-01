//! Checks the tokens that CI services give their jobs, as OpenID Connect has it.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result, Setting,
    ci::{CHECK, Check, Job, KIND, READY},
    connection::Target,
    from_json, is_here, serve, to_json,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json, value::RawValue};
use tokio::sync::Mutex;
use url::Url;

/// How long a service may take to answer.
const PATIENCE: Duration = Duration::from_secs(15);
/// How long its keys are used before it is asked again. A key that is not among them is asked for earlier, but not more often than
/// [`AGAIN`], as anybody can make one up.
const FRESH: Duration = Duration::from_secs(60 * 60);
const AGAIN: Duration = Duration::from_secs(30);
/// How far the clocks may be apart, in seconds.
const APART: u64 = 60;

const OPTIONS: &[(&str, &str)] = &[
    ("service", "github or gitlab; without it, the other three are needed"),
    ("issuer", "Who signs the tokens"),
    ("repository", "The field of a token with the name of the repository"),
    ("id", "The field with what never changes about a repository"),
];

struct Oidc {
    http: reqwest::Client,
    /// For a service on this computer, where no proxy leads.
    here: reqwest::Client,
}

impl Oidc {
    fn http(&self, service: &Url) -> &reqwest::Client {
        if service.host_str().is_some_and(is_here) { &self.here } else { &self.http }
    }
}

/// What `server.yml` says, on top of what is known about the `service`.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Service {
    #[serde(rename = "service")]
    _service: Option<String>,
    /// Who signs the tokens.
    issuer: Url,
    /// Which field of a token has the name of the repository, and which one what never changes.
    repository: String,
    id: String,
}

struct Tokens {
    service: Service,
    keys: Mutex<Option<(Instant, Vec<Key>)>>,
    /// Held while the service is asked for them, which is nothing that a job with a known key waits for.
    asking: Mutex<()>,
}

#[derive(Deserialize)]
struct Published {
    issuer: String,
    jwks_uri: Url,
}

#[derive(Deserialize)]
struct Keys {
    keys: Vec<Value>,
}

#[derive(Clone, Deserialize)]
struct Key {
    kid: String,
    kty: String,
    #[serde(rename = "use")]
    purpose: Option<String>,
    alg: Option<String>,
    n: String,
    e: String,
}

impl Key {
    /// Whether it is there for signatures of the one kind that is known here.
    fn is_for_tokens(&self) -> bool {
        let is = |said: &Option<String>, meant: &str| said.as_ref().is_none_or(|said| said == meant);
        self.kty == "RSA" && is(&self.purpose, "sig") && is(&self.alg, "RS256")
    }
}

#[derive(Deserialize)]
struct Head {
    alg: String,
    kid: String,
}

fn known(service: &str) -> Option<Value> {
    Some(match service {
        "github" => json!({
            "issuer": "https://token.actions.githubusercontent.com",
            "repository": "repository",
            "id": "repository_id",
        }),
        "gitlab" => json!({ "issuer": "https://gitlab.com", "repository": "project_path", "id": "project_id" }),
        _ => return None,
    })
}

fn read(options: Map<String, Value>) -> Result<Service> {
    let mut all = match options.get("service").and_then(Value::as_str) {
        None => Map::new(),
        Some(service) => match known(service) {
            Some(Value::Object(known)) => known,
            _ => {
                let problem = format!("oidc does not know the service {service}, only github and gitlab");
                return Err(PluginError::invalid(problem + ". For another one, leave `service` out and give its `issuer`"));
            }
        },
    };
    all.extend(options);
    let service: Service = serde_json::from_value(all.into()).map_err(|error| PluginError::invalid(format!("oidc: {error}")))?;
    safe(&service.issuer)?;
    Ok(service)
}

/// Keys that somebody on the way could change prove nothing.
fn safe(url: &Url) -> Result<()> {
    let is_here = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if url.scheme() == "https" || url.scheme() == "http" && is_here {
        return Ok(());
    }
    Err(PluginError::invalid(format!("oidc: {url} has to begin with https://")))
}

fn wrong(problem: &str) -> PluginError {
    PluginError::invalid(format!("the token of this job {problem}"))
}

fn decoded(part: &str) -> Result<Vec<u8>> {
    BASE64_URL_SAFE_NO_PAD.decode(part).map_err(|_| wrong("is not complete"))
}

fn parsed<T: DeserializeOwned>(part: &str) -> Result<T> {
    serde_json::from_slice(&decoded(part)?).map_err(|_| wrong("is of a kind that is not known here"))
}

/// Whether `key` signed the first two parts of a token.
fn is_signed(key: &Key, said: &str, signature: &[u8]) -> bool {
    let (Ok(n), Ok(e)) = (decoded(&key.n), decoded(&key.e)) else { return false };
    let key = RsaPublicKeyComponents { n, e };
    key.verify(&RSA_PKCS1_2048_8192_SHA256, said.as_bytes(), signature).is_ok()
}

/// What a token says of its job, if it is from `issuer`, for `audience` and still good at `now`.
fn job(service: &Service, claims: &Map<String, Value>, audience: &str, now: u64) -> Result<Job> {
    let is_for = match claims.get("aud") {
        Some(Value::String(one)) => one.trim_end_matches('/') == audience,
        Some(Value::Array(all)) => all.iter().filter_map(Value::as_str).any(|one| one.trim_end_matches('/') == audience),
        _ => false,
    };
    if !is_for {
        return Err(wrong(&format!("is not for {audience}")));
    }
    let (now, apart) = (now as f64, APART as f64);
    let time =
        |name: &str| claims.get(name).map(|time| time.as_f64().ok_or_else(|| wrong(&format!("has an odd `{name}`")))).transpose();
    if time("exp")?.is_none_or(|end| end + apart <= now) {
        return Err(wrong("has ended"));
    }
    if time("nbf")?.is_some_and(|begin| begin > now + apart) {
        return Err(wrong("is not good yet"));
    }
    let field = |name: &str| match claims.get(name) {
        Some(Value::String(text)) if !text.is_empty() => Ok(text.clone()),
        Some(Value::Number(number)) => Ok(number.to_string()),
        _ => Err(wrong(&format!("has no `{name}`"))),
    };
    Ok(Job { repository: field(&service.repository)?, id: field(&service.id)? })
}

impl Tokens {
    fn issuer(&self) -> &str {
        self.service.issuer.as_str().trim_end_matches('/')
    }

    async fn check(&self, http: &reqwest::Client, check: &Check) -> Result<Job> {
        let parts: Vec<_> = check.token.split('.').collect();
        let [head, claims, signature] = parts[..] else { return Err(wrong("is not complete")) };
        let Head { alg, kid } = parsed(head)?;
        if alg != "RS256" {
            return Err(wrong("is signed in a way that is not known here"));
        }
        let said: Map<String, Value> = parsed(claims)?;
        // Before the keys, as others may have made the token.
        if said.get("iss").and_then(Value::as_str).map(|issuer| issuer.trim_end_matches('/')) != Some(self.issuer()) {
            return Err(wrong(&format!("is not from {}", self.issuer())));
        }
        let key = self.key(http, &kid).await?.ok_or_else(|| wrong("is signed with a key that its service does not have"))?;
        if !is_signed(&key, &format!("{head}.{claims}"), &decoded(signature)?) {
            return Err(wrong("is not signed by its service"));
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        job(&self.service, &said, &check.audience, now)
    }

    async fn key(&self, http: &reqwest::Client, kid: &str) -> Result<Option<Key>> {
        if let Some(known) = self.known(kid).await.filter(Option::is_some) {
            return Ok(known);
        }
        let _asking = self.asking.lock().await;
        // Another job may have asked in the meantime.
        if let Some(known) = self.known(kid).await {
            return Ok(known);
        }
        self.ask(http).await?;
        Ok(self.known(kid).await.flatten())
    }

    /// Gets the keys of the service.
    async fn ask(&self, http: &reqwest::Client) -> Result<()> {
        let published: Published = answer(http, &format!("{}/.well-known/openid-configuration", self.issuer())).await?;
        if published.issuer.trim_end_matches('/') != self.issuer() {
            return Err(PluginError::internal(format!("{} says that it is {}", self.issuer(), published.issuer)));
        }
        safe(&published.jwks_uri)?;
        let keys: Keys = answer(http, published.jwks_uri.as_str()).await?;
        // There may be keys of other kinds among them.
        let keys: Vec<_> = keys.keys.into_iter().filter_map(|key| serde_json::from_value(key).ok()).collect();
        *self.keys.lock().await = Some((Instant::now(), keys));
        Ok(())
    }

    /// The key, or that there is none, if the service does not have to be asked for that.
    async fn known(&self, kid: &str) -> Option<Option<Key>> {
        let kept = self.keys.lock().await;
        let (asked, keys) = kept.as_ref()?;
        let found = keys.iter().find(|key| key.kid == kid && key.is_for_tokens()).cloned();
        (asked.elapsed() < if found.is_some() { FRESH } else { AGAIN }).then_some(found)
    }
}

async fn answer<T: DeserializeOwned>(http: &reqwest::Client, url: &str) -> Result<T> {
    let failed = |error: reqwest::Error| {
        let mut reason: &dyn std::error::Error = &error;
        while let Some(source) = reason.source() {
            reason = source;
        }
        PluginError::internal(format!("cannot reach {url}: {reason}"))
    };
    let answer = http.get(url).send().await.and_then(reqwest::Response::error_for_status).map_err(failed)?;
    let body = answer.bytes().await.map_err(failed)?;
    serde_json::from_slice(&body).map_err(|error| PluginError::internal(format!("{url}: {error}")))
}

impl Plugin for Oidc {
    type Session = Tokens;

    fn name(&self) -> &str {
        "oidc"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        Vec::new()
    }

    fn options(&self) -> Option<Vec<Setting>> {
        let settings =
            OPTIONS.iter().map(|(name, description)| Setting { name: (*name).into(), description: (*description).into() });
        Some(settings.collect())
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    async fn open(&self, config: Option<&RawValue>, _events: Events) -> Result<Tokens> {
        Ok(Tokens { service: read(from_json::<Target>(config)?.options)?, keys: Mutex::default(), asking: Mutex::default() })
    }

    async fn call(&self, tokens: &Tokens, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            CHECK => to_json(&tokens.check(self.http(&tokens.service.issuer), &from_json(params)?).await?),
            READY => to_json(&tokens.ask(self.http(&tokens.service.issuer)).await?),
            _ => Err(PluginError::unsupported(action)),
        }
    }

    async fn close(&self, _tokens: &Tokens) -> Result<()> {
        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let client = || reqwest::Client::builder().timeout(PATIENCE).redirect(reqwest::redirect::Policy::none());
    let [http, here] = [client(), client().no_proxy()].map(|client| client.build().map_err(std::io::Error::other));
    serve(Oidc { http: http?, here: here? }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn knows_the_services_and_asks_only_over_https() {
        for name in ["github", "gitlab"] {
            read(options(json!({ "service": name }))).unwrap();
        }
        let own = json!({ "service": "gitlab", "issuer": "https://git.acme.com" });
        assert_eq!(read(options(own)).unwrap().issuer.as_str(), "https://git.acme.com/");
        for odd in [json!({ "service": "jenkins" }), json!({ "service": "github", "issuer": "http://git.acme.com" })] {
            assert!(read(options(odd)).is_err());
        }
    }

    #[test]
    fn a_token_is_for_one_server_and_not_for_long() {
        let service = read(options(json!({ "service": "github" }))).unwrap();
        let good = json!({ "aud": "https://a", "exp": 1000, "nbf": 500, "repository": "acme/shop", "repository_id": "7" });
        let said = |name: &str, value: Value, now| {
            let mut claims = options(good.clone());
            claims.insert(name.to_owned(), value);
            job(&service, &claims, "https://a", now).map(|job| (job.repository, job.id)).map_err(|error| error.message)
        };
        assert_eq!(said("aud", json!(["https://b", "https://a"]), 900), Ok(("acme/shop".into(), "7".into())));
        for (name, value, now, problem) in [
            ("aud", json!("https://a.evil"), 900, "is not for"),
            ("aud", json!(null), 900, "is not for"),
            ("exp", json!(1000), 1060, "has ended"),
            ("exp", json!(null), 900, "has an odd `exp`"),
            ("exp", json!(-1), 900, "has ended"),
            ("nbf", json!(961), 900, "is not good yet"),
            ("nbf", json!(961.5), 900, "is not good yet"),
            ("nbf", json!("later"), 900, "has an odd `nbf`"),
            ("repository", json!(""), 900, "has no `repository`"),
        ] {
            assert!(said(name, value, now).unwrap_err().contains(problem), "{name}");
        }
    }

    #[test]
    fn a_key_is_only_for_what_it_says() {
        let key = |more: Value| {
            let mut all = options(json!({ "kid": "a", "kty": "RSA", "n": "", "e": "" }));
            all.extend(options(more));
            serde_json::from_value::<Key>(all.into()).unwrap().is_for_tokens()
        };
        assert!(key(json!({})) && key(json!({ "use": "sig", "alg": "RS256" })));
        assert!(!key(json!({ "use": "enc" })) && !key(json!({ "alg": "RS512" })) && !key(json!({ "kty": "EC" })));
    }
}
