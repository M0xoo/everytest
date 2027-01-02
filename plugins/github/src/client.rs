//! The REST API of GitHub, for one repository.

use std::{env, process::Stdio, time::Duration};

use everytest_plugin_sdk::{PluginError, Result};
use reqwest::{
    Method, StatusCode,
    header::{ACCEPT, RETRY_AFTER},
};
use serde_json::Value;
use tokio::{process::Command, time::sleep};
use url::Url;

/// The variables that can hold the token.
pub const TOKENS: [&str; 2] = ["GITHUB_TOKEN", "GH_TOKEN"];
const PATIENCE: Duration = Duration::from_secs(30);
/// The longest time that GitHub may ask us to wait for.
const LONGEST: Duration = Duration::from_secs(60);
const TRIES: u32 = 3;

pub struct Client {
    http: reqwest::Client,
    /// The address of the repository in the API.
    address: String,
    pub owner: String,
    token: String,
}

impl Client {
    /// `repository` is `owner/name`, and `api` the address of the API if it is not that of github.com.
    pub async fn new(repository: &str, api: Option<String>) -> Result<Self> {
        let parts: Vec<_> = repository.split('/').collect();
        let is_name = |part: &&str| {
            !part.is_empty()
                && !part.starts_with('.')
                && part.chars().all(|letter| letter.is_ascii_alphanumeric() || "-_.".contains(letter))
        };
        let [owner, _] = parts[..] else { return Err(no_repository(repository)) };
        if !parts.iter().all(is_name) {
            return Err(no_repository(repository));
        }
        let api = api.or_else(|| variable("GITHUB_API_URL")).unwrap_or_else(|| "https://api.github.com".to_owned());
        let parsed = Url::parse(&api).map_err(|error| PluginError::invalid(format!("`api` is no address: {error}")))?;
        let host = parsed.host_str().unwrap_or_default();
        if parsed.scheme() != "https" && !matches!(host, "localhost" | "127.0.0.1" | "[::1]") {
            return Err(PluginError::invalid("`api` has to begin with https://, as the token goes there"));
        }
        let token = match TOKENS.into_iter().find_map(variable) {
            Some(token) => token,
            None => of_gh(host).await.ok_or_else(|| {
                PluginError::invalid("there is no token for GitHub: set GITHUB_TOKEN, or sign in with `gh auth login`")
            })?,
        };
        let http = reqwest::Client::builder().timeout(PATIENCE).user_agent("everytest").build();
        let http = http.map_err(|error| PluginError::internal(format!("cannot talk to GitHub: {error}")))?;
        Ok(Self { http, address: format!("{}/repos/{repository}", api.trim_end_matches('/')), owner: owner.to_owned(), token })
    }

    pub async fn get(&self, path: &str) -> Result<Option<Value>> {
        self.send(Method::GET, path, None).await
    }

    pub async fn post(&self, path: &str, body: &Value) -> Result<Value> {
        self.send(Method::POST, path, Some(body)).await?.ok_or_else(|| missing(path))
    }

    pub async fn patch(&self, path: &str, body: &Value) -> Result<Value> {
        self.send(Method::PATCH, path, Some(body)).await?.ok_or_else(|| missing(path))
    }

    pub async fn delete(&self, path: &str) -> Result<()> {
        self.send(Method::DELETE, path, None).await.map(drop)
    }

    /// Nothing is there if it answers so.
    async fn send(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Option<Value>> {
        let failed = |why: String| PluginError::internal(format!("GitHub, {method} {path}: {why}"));
        let mut tried = 0;
        loop {
            tried += 1;
            let mut request = self.http.request(method.clone(), format!("{}/{path}", self.address));
            request = request.bearer_auth(&self.token).header(ACCEPT, "application/vnd.github+json");
            request = request.header("X-GitHub-Api-Version", "2022-11-28");
            if let Some(body) = body {
                request = request.json(body);
            }
            let answer = request.send().await.map_err(|error| failed(error.without_url().to_string()))?;
            let status = answer.status();
            let wait =
                answer.headers().get(RETRY_AFTER).and_then(|wait| wait.to_str().ok()?.parse().ok()).map(Duration::from_secs);
            // Only what changed nothing is asked again.
            let again = match status {
                StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => wait,
                _ if status.is_server_error() && method == Method::GET => Some(wait.unwrap_or(Duration::from_secs(1))),
                _ => None,
            };
            if let Some(wait) = again.filter(|wait| tried < TRIES && *wait <= LONGEST) {
                sleep(wait).await;
                continue;
            }
            if status == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            let said = answer.text().await.map_err(|error| failed(error.without_url().to_string()))?;
            let said: Value = serde_json::from_str(&said).unwrap_or_default();
            if status.is_success() {
                return Ok(Some(said));
            }
            let details = said["errors"].as_array().into_iter().flatten().filter_map(|error| error["message"].as_str());
            let why: Vec<_> = said["message"].as_str().into_iter().chain(details).collect();
            return Err(failed(format!("{status} {}", why.join(". ")).trim_end().to_owned()));
        }
    }
}

pub fn variable(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

/// The token of GitHub's own command line, if somebody is signed in there.
async fn of_gh(api: &str) -> Option<String> {
    let host = if api == "api.github.com" { "github.com" } else { api };
    let mut gh = Command::new("gh");
    gh.args(["auth", "token", "--hostname", host]).stdin(Stdio::null()).kill_on_drop(true);
    let said = tokio::time::timeout(PATIENCE, gh.output()).await.ok()?.ok().filter(|said| said.status.success())?;
    Some(String::from_utf8(said.stdout).ok()?.trim().to_owned()).filter(|token| !token.is_empty())
}

fn no_repository(repository: &str) -> PluginError {
    PluginError::invalid(format!("\"{repository}\" is no repository of GitHub: it is written owner/name"))
}

fn missing(path: &str) -> PluginError {
    PluginError::internal(format!("GitHub does not know {path}, or the token may not write it"))
}
