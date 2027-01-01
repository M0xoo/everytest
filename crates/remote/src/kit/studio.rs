//! What a plugin with pages for Studio has to be able to do.

use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_engine::Result;
pub use everytest_protocol::studio::KIND;
use everytest_protocol::{
    ErrorCode, Method, PluginError, SessionId,
    connection::Target,
    from_json,
    studio::{
        ABOUT, ACT, About, Act, Action, Ask, Block, Done, Entry, LARGEST_PICTURE, Own, PAGE, PAGES, Page, Pages, Subject,
        Target as Lead, Test, Tone,
    },
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;
use tokio::time::timeout;

use super::{Checked, Checks, SOON, close, later, open, options_of, stranger};
use crate::plugin::Plugin;

/// Sees whether Studio can show what the plugin answers. `buttons` are pressed, as each does something real.
pub async fn examine(program: &Path, name: &str, target: &Target, buttons: &[PathBuf]) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    checks.tell("refuses an action it does not know", stranger(&plugin, target).await);
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    checks.tell("has pages that Studio can show", pages(&plugin, target).await);
    checks.tell("refuses a page it does not have", no_page(&plugin, target).await);
    checks.tell("refuses a button it does not have", no_button(&plugin, target).await);
    checks.tell("says of a run and of a test what Studio can show", about(&plugin, target).await);
    checks.tell("goes on when another project is closed", two_projects(&plugin, target).await);
    for button in buttons {
        let button = button.to_string_lossy();
        checks.tell(&format!("does \"{button}\" once when the same press comes twice"), press(&plugin, target, &button).await);
    }
    let ended = plugin.hang_up(SOON).await;
    checks.tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    if buttons.is_empty() {
        println!("  ! Not pressed: its buttons, as they do something real. Name those to press after `--`");
    }
    Ok(checks.are_fine)
}

type Answered<T> = std::result::Result<T, String>;

async fn ask<T: DeserializeOwned>(
    plugin: &Plugin,
    session: SessionId,
    action: &str,
    params: &impl Serialize,
) -> Answered<std::result::Result<T, PluginError>> {
    let answer = timeout(SOON, plugin.ask(Method::Call, Some(session), Some(action), params)).await;
    match answer.map_err(|_| format!("`{action}` was not answered in {} s", SOON.as_secs()))? {
        Ok(answer) => from_json(answer.as_deref()).map(Ok).map_err(|error| format!("the answer to `{action}`: {error}")),
        Err(error) => Ok(Err(error)),
    }
}

async fn entries(plugin: &Plugin, session: SessionId) -> Answered<Pages> {
    ask(plugin, session, PAGES, &()).await?.map_err(|error| format!("`pages` failed: {error}"))
}

async fn page(plugin: &Plugin, session: SessionId, id: &str) -> Answered<Page> {
    let asked = Ask { page: id.to_owned(), at: None };
    ask(plugin, session, PAGE, &asked).await?.map_err(|error| format!("the page \"{id}\" failed: {error}"))
}

async fn said(plugin: &Plugin, session: SessionId, subject: &Subject) -> Answered<Option<About>> {
    match ask(plugin, session, ABOUT, subject).await? {
        Ok(about) => Ok(Some(about)),
        Err(error) if error.code == ErrorCode::Unsupported => Ok(None),
        Err(error) => Err(format!("`about` failed: {error}")),
    }
}

/// A run that passed, and a test that failed in it.
fn subjects() -> [Subject; 2] {
    let test = Test {
        file: "checkout.spec.ts".into(),
        line: 4,
        titles: vec!["places an order".into()],
        status: "failed".into(),
        error: Some("no element matches".into()),
    };
    [
        Subject { run: None, project: None, commit: None, test: None },
        Subject { run: None, project: None, commit: None, test: Some(test) },
    ]
}

async fn pages(plugin: &Plugin, target: &Target) -> Checked {
    let session = open(plugin, target).await?;
    let Pages { pages } = entries(plugin, session).await?;
    for (at, entry) in pages.iter().enumerate() {
        if entry.id.is_empty() || entry.name.is_empty() {
            return Err(format!("page {} needs an `id` and a `name`", at + 1));
        }
        if pages[..at].iter().any(|other| other.id == entry.id) {
            return Err(format!("two pages are called \"{}\"", entry.id));
        }
        if entry.replaces == Some(Own::Unknown) {
            return Err(format!("\"{}\" replaces a page that Studio does not have, or does not give away", entry.id));
        }
        let Page { blocks, .. } = page(plugin, session, &entry.id).await?;
        shown(&blocks, &pages).map_err(|problem| format!("the page \"{}\": {problem}", entry.id))?;
    }
    close(plugin, session).await?;
    Ok(pages.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>().join(", "))
}

async fn no_page(plugin: &Plugin, target: &Target) -> Checked {
    let session = open(plugin, target).await?;
    let answer = ask::<Page>(plugin, session, PAGE, &Ask { page: "fly".into(), at: None }).await?;
    close(plugin, session).await?;
    refused(answer.map(|_| ()))
}

async fn no_button(plugin: &Plugin, target: &Target) -> Checked {
    let session = open(plugin, target).await?;
    let answer =
        ask::<Done>(plugin, session, ACT, &Act { action: "fly".into(), press: a_press(), page: None, about: None }).await?;
    close(plugin, session).await?;
    refused(answer.map(|_| ()))
}

fn refused(answer: std::result::Result<(), PluginError>) -> Checked {
    match answer {
        Err(error) if matches!(error.code, ErrorCode::Invalid | ErrorCode::Unsupported) => Ok(String::new()),
        Err(error) => Err(format!("\"fly\" was answered with the code {:?} and not `invalid`: {error}", error.code)),
        Ok(()) => Err("\"fly\" was answered as if it were there".into()),
    }
}

async fn about(plugin: &Plugin, target: &Target) -> Checked {
    let session = open(plugin, target).await?;
    let Pages { pages } = entries(plugin, session).await?;
    let mut says_nothing = true;
    for subject in subjects() {
        let Some(About { blocks }) = said(plugin, session, &subject).await? else { continue };
        says_nothing &= blocks.is_empty();
        shown(&blocks, &pages)?;
    }
    close(plugin, session).await?;
    Ok(if says_nothing { "nothing for now".into() } else { String::new() })
}

async fn two_projects(plugin: &Plugin, target: &Target) -> Checked {
    let first = open(plugin, target).await?;
    let second = open(plugin, target).await?;
    if first == second {
        return Err("`open` answered the same number twice, so two projects would be one".into());
    }
    close(plugin, first).await?;
    for entry in entries(plugin, second).await?.pages {
        page(plugin, second, &entry.id).await?;
    }
    close(plugin, second).await
}

/// All that can be seen of the plugin.
async fn everything(plugin: &Plugin, session: SessionId) -> Answered<Vec<(Option<Ask>, Option<Subject>, Vec<Block>)>> {
    let mut all = Vec::new();
    for entry in entries(plugin, session).await?.pages {
        let Page { blocks, .. } = page(plugin, session, &entry.id).await?;
        all.push((Some(Ask { page: entry.id, at: None }), None, blocks));
    }
    for subject in subjects() {
        if let Some(About { blocks }) = said(plugin, session, &subject).await? {
            all.push((None, Some(subject), blocks));
        }
    }
    Ok(all)
}

async fn press(plugin: &Plugin, target: &Target, button: &str) -> Checked {
    let session = open(plugin, target).await?;
    let is_it = |block: &Block| matches!(block, Block::Action(action) if action.id == button);
    let place = everything(plugin, session).await?.into_iter().find(|(_, _, blocks)| blocks.iter().any(is_it));
    let (page, about, _) = place.ok_or("no page shows such a button, and no failure does")?;
    let act = Act { action: button.to_owned(), press: a_press(), page, about };
    let mut seen = Vec::new();
    for _ in 0..2 {
        let done = ask::<Done>(plugin, session, ACT, &act).await?.map_err(|error| format!("it failed: {error}"))?;
        let all: Vec<_> = everything(plugin, session).await?.into_iter().map(|(_, _, blocks)| blocks).collect();
        seen.push((json!(done), json!(all)));
    }
    close(plugin, session).await?;
    if seen[0].0 != seen[1].0 {
        return Err(format!("the first answer was {}, and the second {}", seen[0].0, seen[1].0));
    }
    if seen[0].1 != seen[1].1 {
        return Err("after the second one it shows something else, so it was done twice".into());
    }
    Ok(seen[0].0["said"].as_str().unwrap_or_default().to_owned())
}

fn a_press() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("check-{}", now.as_nanos())
}

/// Whether Studio leaves out none of it.
fn shown(blocks: &[Block], pages: &[Entry]) -> Answered<()> {
    for (at, block) in blocks.iter().enumerate() {
        fits(block, pages).map_err(|problem| format!("block {} {problem}", at + 1))?;
    }
    Ok(())
}

fn fits(block: &Block, pages: &[Entry]) -> Answered<()> {
    let mut tones = Vec::new();
    let mut leads = Vec::new();
    match block {
        Block::Unknown => return Err("is of a kind that Studio does not know".into()),
        Block::Sentence { tone, .. } => tones.push(tone),
        Block::List { rows, .. } => {
            for row in rows {
                tones.push(&row.tone);
                tones.extend(row.cells.iter().map(|cell| &cell.tone));
                leads.extend(row.cells.iter().map(|cell| &cell.open).chain([&row.open]));
            }
        }
        Block::Strip { cells, .. } => {
            tones.extend(cells.iter().map(|cell| &cell.tone));
            leads.extend(cells.iter().map(|cell| &cell.open));
        }
        Block::Lanes { start, end, lanes } => {
            if start >= end {
                return Err("ends before it starts".into());
            }
            let bars = lanes.iter().flat_map(|lane| &lane.bars);
            tones.extend(bars.clone().map(|bar| &bar.tone));
            leads.extend(bars.map(|bar| &bar.open));
        }
        Block::Picture { data, .. } => picture(data)?,
        Block::Fields { .. } => {}
        Block::Action(Action { id, name, .. }) => {
            if id.is_empty() || name.is_empty() {
                return Err("is a button and needs an `id` and a `name`".into());
            }
        }
    }
    if tones.contains(&&Tone::Unknown) {
        return Err("has a `tone` that Studio does not know".into());
    }
    leads.into_iter().flatten().try_for_each(|lead| leads_somewhere(lead, pages))
}

fn picture(data: &str) -> Answered<()> {
    let bytes = BASE64_STANDARD.decode(data).map_err(|error| format!("is a picture that is not in base64: {error}"))?;
    if bytes.len() > LARGEST_PICTURE {
        return Err(format!("is a picture of {} bytes, and may have {LARGEST_PICTURE}", bytes.len()));
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") && !bytes.starts_with(b"\xff\xd8\xff") {
        return Err("is a picture that is neither a PNG nor a JPEG".into());
    }
    Ok(())
}

fn leads_somewhere(lead: &Lead, pages: &[Entry]) -> Answered<()> {
    match lead {
        Lead::Unknown => Err("leads to something that Studio does not know".into()),
        Lead::Url { url } if !url.starts_with("http://") && !url.starts_with("https://") => {
            Err(format!("leads to {url}, and Studio only opens http:// and https://"))
        }
        Lead::Page { page, .. } if !pages.iter().any(|entry| entry.id == *page) => {
            Err(format!("leads to the page \"{page}\", which is not among its `pages`"))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_studio_would_leave_out_is_told() {
        let pages = [Entry { id: "tickets".into(), name: "Tickets".into(), replaces: None }];
        let problem = |block: serde_json::Value| fits(&serde_json::from_value(block).unwrap(), &pages).err().unwrap_or_default();
        let row = |open: serde_json::Value| json!({ "block": "list", "rows": [{ "text": "a", "open": open }] });
        assert_eq!(problem(row(json!({ "to": "url", "url": "https://acme.com/1" }))), "");
        assert_eq!(problem(row(json!({ "to": "page", "page": "tickets", "at": "1" }))), "");
        assert!(problem(row(json!({ "to": "url", "url": "file:///etc/passwd" }))).contains("only opens"));
        assert!(problem(row(json!({ "to": "page", "page": "other" }))).contains("not among its `pages`"));
        assert!(problem(json!({ "block": "map" })).contains("does not know"));
        assert!(problem(json!({ "block": "sentence", "text": "a", "tone": "purple" })).contains("`tone`"));
        assert!(problem(json!({ "block": "lanes", "start": 2.0, "end": 1.0, "lanes": [] })).contains("ends before"));
        let drawn = |bytes: &[u8]| problem(json!({ "block": "picture", "name": "a", "data": BASE64_STANDARD.encode(bytes) }));
        assert_eq!(drawn(b"\x89PNG\r\n\x1a\n"), "");
        assert!(drawn(b"<svg/>").contains("neither"));
        assert!(drawn(&vec![0; LARGEST_PICTURE + 1]).contains("may have"));
    }
}
