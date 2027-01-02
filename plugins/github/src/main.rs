//! Opens a draft pull request on GitHub with a proven repair. It writes the branch over the API, so nobody's folder, hooks or
//! Git settings have to do with it.

mod client;
mod text;

use std::{path::Path, process::Stdio};

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    connection::Target,
    from_json,
    publisher::{KIND, PROPOSE, Proposal, Proposed, State},
    serve, settings, to_json,
};
use serde_json::{Value, json, value::RawValue};
use tokio::process::Command;

use crate::{
    client::{Client, TOKENS, variable},
    text::{block, line},
};

/// The last line of our commits. A branch whose last commit is without it belongs to somebody else.
const OURS: &str = "Repaired-by: everytest fix";
/// How much of the agent's last words people get.
const WORDS: usize = 2000;
const MORE: usize = 500;

struct GitHub;

impl Plugin for GitHub {
    type Session = Client;

    fn name(&self) -> &str {
        "github"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        vec![Action { name: PROPOSE.into(), description: "Opens a draft pull request".into(), kind: ActionKind::Act }]
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    fn keeps(&self) -> Vec<String> {
        TOKENS.map(ToOwned::to_owned).to_vec()
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("repository", "Where the pull request goes, as owner/name; that of the remote `origin` if nothing is said"),
            ("api", "The address of the API of your own GitHub, such as https://github.example.com/api/v3"),
        ])
    }

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Client> {
        let Target { directory, mut options } = from_json(config)?;
        let mut option = |name: &str| match options.remove(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(value)) => Ok(Some(value)),
            Some(_) => Err(PluginError::invalid(format!("`{name}` has to be a text"))),
        };
        let (repository, api) = (option("repository")?, option("api")?);
        let repository = match repository.or_else(|| variable("GITHUB_REPOSITORY")) {
            Some(repository) => repository,
            None => of_origin(&directory).await.ok_or_else(|| {
                PluginError::invalid("the remote `origin` is no repository of GitHub: name it with repository=owner/name")
            })?,
        };
        let client = Client::new(&repository, api).await?;
        match client.get("branches?per_page=1").await? {
            Some(_) => Ok(client),
            None => Err(PluginError::invalid(format!("GitHub has no repository {repository}, or the token may not see it"))),
        }
    }

    async fn call(&self, client: &Client, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            PROPOSE => to_json(&propose(client, &from_json(params)?).await?),
            _ => Err(PluginError::unsupported(action)),
        }
    }

    async fn close(&self, _: &Client) -> Result<()> {
        Ok(())
    }
}

async fn propose(client: &Client, proposal: &Proposal) -> Result<Proposed> {
    let Proposal { base, branch, .. } = proposal;
    let short = base.get(..8).unwrap_or(base);
    let Some(before) = client.get(&format!("git/commits/{base}")).await? else {
        return Ok(left(None, format!("GitHub does not have the commit {short} yet: push it first")));
    };
    let onto = proposal.onto.clone().or_else(|| variable("GITHUB_HEAD_REF")).or_else(|| variable("GITHUB_REF_NAME"));
    let onto =
        onto.ok_or_else(|| PluginError::invalid("no branch has this commit checked out, so nobody knows where it belongs"))?;
    if client.get(&format!("git/ref/heads/{}", escaped(&onto))).await?.is_none() {
        return Ok(left(None, format!("GitHub has no branch {onto}: push it first")));
    }

    let mut there = None;
    for pull in pulls_of(client, branch).await? {
        let url = pull["html_url"].as_str().map(ToOwned::to_owned);
        match (pull["state"].as_str(), pull["merged_at"].is_null()) {
            (Some("open"), _) => there = Some(pull),
            (_, true) => return Ok(left(url, "Somebody closed this repair, so it is not offered again".to_owned())),
            _ => {}
        }
    }
    if let (None, Some(family)) = (&there, &proposal.family) {
        let others = client.get(&format!("git/matching-refs/heads/{}", escaped(family))).await?.unwrap_or_default();
        for other in others.as_array().into_iter().flatten() {
            let Some(other) = other["ref"].as_str().and_then(|name| name.strip_prefix("refs/heads/")) else { continue };
            if let Some(pull) = pulls_of(client, other).await?.iter().find(|pull| pull["state"] == "open") {
                let url = pull["html_url"].as_str().map(ToOwned::to_owned);
                return Ok(left(url, "The same change broke another test, and its repair waits already".to_owned()));
            }
        }
    }
    let head = client.get(&format!("git/ref/heads/{}", escaped(branch))).await?;
    if let Some(last) = head.as_ref().and_then(|head| head["object"]["sha"].as_str()) {
        let commit = client.get(&format!("git/commits/{last}")).await?.unwrap_or_default();
        if commit["message"].as_str().and_then(|message| message.lines().last()) != Some(OURS) {
            let url = there.as_ref().and_then(|pull| pull["html_url"].as_str()).map(ToOwned::to_owned);
            return Ok(left(url, format!("Somebody else committed to {branch}")));
        }
    }

    let mut tree = Vec::new();
    for change in &proposal.files {
        let blob = match &change.content {
            Some(content) => client.post("git/blobs", &json!({ "content": content, "encoding": "base64" })).await?["sha"].take(),
            None => Value::Null,
        };
        let mode = if change.executable { "100755" } else { "100644" };
        tree.push(json!({ "path": change.path, "mode": mode, "type": "blob", "sha": blob }));
    }
    let tree = client.post("git/trees", &json!({ "base_tree": before["tree"]["sha"], "tree": tree })).await?;
    let title = title(proposal);
    let message = format!("{title}\n\n{OURS}");
    let commit = client.post("git/commits", &json!({ "message": message, "tree": tree["sha"], "parents": [base] })).await?;
    let is_new = head.is_none();
    if is_new {
        client.post("git/refs", &json!({ "ref": format!("refs/heads/{branch}"), "sha": commit["sha"] })).await?;
    } else {
        let path = format!("git/refs/heads/{}", escaped(branch));
        client.patch(&path, &json!({ "sha": commit["sha"], "force": true })).await?;
    }

    let body = body(proposal);
    let (pull, state) = match there {
        Some(pull) => {
            let path = format!("pulls/{}", pull["number"]);
            (client.patch(&path, &json!({ "title": title, "body": body })).await?, State::Renewed)
        }
        None => {
            let asked = json!({ "title": title, "body": body, "head": branch, "base": onto, "draft": true });
            match client.post("pulls", &asked).await {
                Ok(pull) => (pull, State::Opened),
                Err(error) => {
                    // Nobody would know what the branch is for.
                    if is_new {
                        let _ = client.delete(&format!("git/refs/heads/{}", escaped(branch))).await;
                    }
                    return Err(error);
                }
            }
        }
    };
    Ok(Proposed { state, url: pull["html_url"].as_str().map(ToOwned::to_owned), why: String::new() })
}

fn left(url: Option<String>, why: String) -> Proposed {
    Proposed { state: State::Left, url, why }
}

async fn pulls_of(client: &Client, branch: &str) -> Result<Vec<Value>> {
    let head = escaped(&format!("{}:{branch}", client.owner));
    let pulls = client.get(&format!("pulls?state=all&per_page=100&head={head}")).await?;
    Ok(pulls.and_then(|mut pulls| pulls.as_array_mut().map(std::mem::take)).unwrap_or_default())
}

/// A name in an address. Its slashes stay, as GitHub wants those of a branch.
fn escaped(name: &str) -> String {
    name.bytes().fold(String::new(), |mut text, byte| {
        if byte.is_ascii_alphanumeric() || b"-_./:".contains(&byte) {
            text.push(char::from(byte));
        } else {
            text += &format!("%{byte:02X}");
        }
        text
    })
}

fn title(proposal: &Proposal) -> String {
    let file = proposal.files.first().map_or("a test", |file| &file.path);
    // GitHub calls people by what follows an @, and closes issues by their number.
    let file: String = file.chars().filter(|letter| letter.is_alphanumeric() || "-_./ ".contains(*letter)).collect();
    match proposal.files.len() {
        0 | 1 => format!("Repair {file}"),
        many => format!("Repair {file} and {} more", many - 1),
    }
}

fn body(proposal: &Proposal) -> String {
    let seen: String = proposal.seen.iter().map(|seen| format!("- {}\n", line(seen))).collect();
    let mut body = format!(
        "{} failed.\n\n{}\n\n**Proven** by `everytest prove`, where the agent that wrote this has no say:\n\n{seen}\n\
         A program can tell no more than that. Whether the test still says what you want, only you know.\n",
        line(&proposal.test),
        block(&proposal.cause, MORE),
    );
    if !proposal.said.is_empty() {
        body += &format!("\nThe agent says, and nobody checked it:\n\n{}\n", block(&proposal.said, WORDS));
    }
    body + "\nOpened by `everytest fix`. Close it, and this repair is not offered again. Commit to it, and it is left to you.\n"
}

/// The repository that `origin` leads to, if it is one of GitHub.
async fn of_origin(directory: &Path) -> Option<String> {
    let mut git = Command::new("git");
    git.arg("-C").arg(directory).args(["remote", "get-url", "origin"]).stdin(Stdio::null());
    let said = git.output().await.ok().filter(|said| said.status.success())?;
    named(String::from_utf8(said.stdout).ok()?.trim())
}

fn named(address: &str) -> Option<String> {
    let rest = ["https://", "ssh://", "git@"].iter().find_map(|start| address.strip_prefix(start))?;
    let rest = rest.split_once('@').map_or(rest, |(_, rest)| rest);
    let rest = rest.strip_prefix("github.com")?;
    let path = rest.strip_prefix([':', '/'])?;
    Some(path.trim_end_matches('/').trim_end_matches(".git").to_owned())
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    serve(GitHub).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_repository_of_a_remote() {
        for address in [
            "https://github.com/acme/shop.git",
            "https://x-access-token:secret@github.com/acme/shop",
            "git@github.com:acme/shop.git",
            "ssh://git@github.com/acme/shop.git",
        ] {
            assert_eq!(named(address).as_deref(), Some("acme/shop"), "{address}");
        }
        assert_eq!(named("https://gitlab.com/acme/shop"), None);
        assert_eq!(named("https://github.com.example.com/acme/shop"), None);
    }
}
