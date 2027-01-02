//! The mails an app sends: a mail server of its own for every test, which catches them.

mod mail;
mod smtp;

use std::{
    collections::{HashMap, hash_map::Entry},
    sync::Arc,
    time::Duration,
};

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Pattern, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW, View, from_json, serve,
    settings, to_json,
};
use everytest_service_sdk::{Changes, Message, check, shown};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use tokio::{sync::Mutex, time::Instant};

use crate::{
    mail::Mail,
    smtp::{Inbox, Server},
};

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Select, "to", "The mails to an address, or all of them without one"),
    (
        ActionKind::Act,
        "link",
        "Wait for a mail with a link, and answer where it leads; with a text or a regular expression, one that has this",
    ),
    (
        ActionKind::Read,
        "messages",
        "The mails, in the order in which they came: { from, to, subject, text, html, links, attachments }",
    ),
    (ActionKind::Read, "count", "How many mails there are"),
    (ActionKind::Read, "address", "Where the mail server is, for the app to send to"),
    (ActionKind::Read, VIEW, "To whom the mails went, and their subjects"),
    (ActionKind::Expect, "toHaveCount", "There are so many mails"),
    (ActionKind::Expect, "toBeEmpty", "There is no mail"),
    (ActionKind::Expect, "toHaveMessages", "The mails have these fields, in this order"),
    (ActionKind::Expect, "toContainMessage", "One of the mails has these fields"),
];

/// The option `mailOptions`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// Where to listen, for an app that was started before the test. All tests share it then.
    port: Option<u16>,
}

#[derive(Default)]
struct Mails {
    /// Those at a port that the config names.
    shared: Mutex<HashMap<u16, Arc<Server>>>,
}

struct Session {
    server: Arc<Server>,
    inbox: Arc<Inbox>,
}

impl Plugin for Mails {
    type Session = Session;

    fn name(&self) -> &str {
        "mail"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[("port", "Where to listen, for an app that was started before the test. All tests share it then")])
    }

    fn actions(&self) -> Vec<Action> {
        let action = |(kind, name, about): &(ActionKind, &str, &str)| Action {
            name: (*name).into(),
            description: (*about).into(),
            kind: *kind,
        };
        ACTIONS.iter().map(action).collect()
    }

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Session> {
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        let server = match options.port {
            None => Arc::new(Server::start(0).await?),
            Some(port) => match self.shared.lock().await.entry(port) {
                Entry::Occupied(server) => Arc::clone(server.get()),
                Entry::Vacant(place) => Arc::clone(place.insert(Arc::new(Server::start(port).await?))),
            },
        };
        Ok(Session { inbox: server.inbox(), server })
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        usage.refuse_lost(action)?;
        let bodies = |mails: Vec<Mail>| -> Vec<Value> { mails.into_iter().map(|mail| mail.body).collect() };
        match action {
            "link" => to_json(&link(session, &usage).await?),
            "messages" => to_json(&bodies(selected(session, &usage)?)),
            "count" => to_json(&selected(session, &usage)?.len()),
            "address" => to_json(&format!("smtp://127.0.0.1:{}", session.server.port)),
            VIEW => {
                let mails = session.inbox.mails.lock().unwrap();
                let lines =
                    mails.iter().map(|mail| format!("mail to {}: {}", mail.to.join(", "), mail.body["subject"])).collect();
                to_json(&View { title: "Mails".into(), lines, ..View::default() })
            }
            matcher => {
                expect(session, matcher, &usage).await?;
                to_json(&())
            }
        }
    }

    async fn close(&self, _: &Session) -> Result<()> {
        Ok(())
    }
}

fn selected(session: &Session, usage: &Usage) -> Result<Vec<Mail>> {
    let [selected] = &*usage.target else {
        return Err(PluginError::invalid("choose mails with to() first"));
    };
    let address =
        selected.args.first().map(|address| address.as_str().ok_or_else(|| PluginError::invalid("to() needs an address")));
    let address = address.transpose()?;
    let mails = session.inbox.mails.lock().unwrap();
    Ok(mails.iter().filter(|mail| address.is_none_or(|address| mail.is_to(address))).cloned().collect())
}

fn report(mails: &[Mail]) -> String {
    shown(&mails.iter().map(Mail::short).collect::<Vec<_>>())
}

/// The newest link that fits.
async fn link(session: &Session, usage: &Usage) -> Result<String> {
    let end = Instant::now() + Duration::from_millis(usage.timeout);
    let wanted = usage.args.first().filter(|wanted| wanted.is_string() || wanted.get("regex").is_some());
    let pattern = wanted.map(|wanted| Pattern::parse(wanted, false)).transpose()?;
    let mut changes = Changes::new(Some(session.inbox.told.subscribe()), false);
    loop {
        let mails = selected(session, usage)?;
        let fits = |link: &&String| pattern.as_ref().is_none_or(|pattern| pattern.is_in(link));
        if let Some(link) = mails.iter().rev().find_map(|mail| mail.links.iter().find(fits)) {
            return Ok(link.clone());
        }
        if Instant::now() >= end {
            return Err(PluginError::timeout(format!("there is no such link\nReceived: {}", report(&mails))));
        }
        changes.wait(end).await;
    }
}

async fn expect(session: &Session, matcher: &str, usage: &Usage) -> Result<()> {
    let end = Instant::now() + Duration::from_millis(usage.timeout);
    let mut changes = Changes::new(Some(session.inbox.told.subscribe()), false);
    loop {
        let mails = selected(session, usage)?;
        let messages: Vec<_> = mails.iter().map(|mail| Message { to: String::new(), body: mail.body.clone() }).collect();
        let (pass, expected) = check(matcher, usage.args.first(), &messages)?;
        if pass != usage.not {
            return Ok(());
        }
        if Instant::now() >= end {
            let not = if usage.not { "not " } else { "" };
            return Err(PluginError::timeout(format!("Expected: {not}{expected}\nReceived: {}", report(&mails))));
        }
        changes.wait(end).await;
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Mails::default()).await
}
