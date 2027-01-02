//! Writes a mail when a branch begins to fail, and one when it passes again.

use std::time::Duration;

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    alert::{Alert, KIND, TELL, Told},
    chat::{Message, short},
    connection::Target,
    from_json, is_here, serve, settings, to_json,
};
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Tokio1Executor,
    message::{Mailbox, Message as Mail, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};

/// How long the mail server may take for each answer.
const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
/// How many failures a mail shows.
const SHOWN: usize = 10;
const SUBJECT: usize = 200;
/// Where TLS begins at once, and not after some words.
const TLS_PORT: u16 = 465;

struct Email;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    server: String,
    #[serde(default = "port")]
    port: u16,
    user: Option<String>,
    password: Option<String>,
    from: Mailbox,
    to: Vec<Mailbox>,
}

fn port() -> u16 {
    587
}

struct Post {
    server: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    to: Vec<Mailbox>,
}

impl Plugin for Email {
    type Session = Post;

    fn name(&self) -> &str {
        "email"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        vec![Action { name: TELL.into(), description: "Writes a mail".into(), kind: ActionKind::Act }]
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("server", "The mail server that sends it, such as smtp.acme.com"),
            ("port", "Its port: 587 if you leave it out, and 465 for one where TLS begins at once"),
            ("user", "Who signs in there"),
            ("password", "The password of the user"),
            ("from", "Whom the mails are from, such as tests@acme.com"),
            ("to", "A list of whom they are for"),
        ])
    }

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Post> {
        let Target { options, .. } = from_json(config)?;
        let options: Options =
            serde_json::from_value(Value::Object(options)).map_err(|error| PluginError::invalid(format!("email: {error}")))?;
        let Options { server, port, user, password, from, to } = options;
        if to.is_empty() {
            return Err(PluginError::invalid("email needs somebody in `to`"));
        }
        let to_server = if is_here(&server) {
            Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&server))
        } else if port == TLS_PORT {
            AsyncSmtpTransport::<Tokio1Executor>::relay(&server)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&server)
        };
        let mut to_server = to_server.map_err(|error| PluginError::invalid(format!("`server`: {error}")))?;
        to_server = to_server.port(port).timeout(Some(ANSWERS_WITHIN));
        if let (Some(user), Some(password)) = (user, password) {
            to_server = to_server.credentials(Credentials::new(user, password));
        }
        Ok(Post { server: to_server.build(), from, to })
    }

    async fn call(&self, post: &Post, action: &str, params: Option<&RawValue>) -> Result<Json> {
        if action != TELL {
            return Err(PluginError::unsupported(action));
        }
        post.tell(&from_json(params)?).await?;
        to_json(&Told::default())
    }

    async fn close(&self, _: &Post) -> Result<()> {
        Ok(())
    }
}

impl Post {
    async fn tell(&self, alert: &Alert) -> Result<()> {
        let message: Message = from_json(Some(&alert.message))?;
        let headline = message.headline().split_whitespace().collect::<Vec<_>>().join(" ");
        let run = message.page.rsplit('/').next().unwrap_or_default();
        let mail = self.to.iter().cloned().fold(Mail::builder().from(self.from.clone()), |mail, to| mail.to(to));
        let mail = mail
            .subject(short(&headline, SUBJECT))
            // The same when it is sent again, so that mail programs show it once.
            .message_id(Some(format!("<{}.{run}@everytest>", alert.key)))
            // All of one streak are one conversation.
            .references(format!("<{}@everytest>", alert.key))
            .header(ContentType::TEXT_PLAIN)
            .body(written(&headline, &message))
            .map_err(PluginError::internal)?;
        match self.server.send(mail).await {
            Ok(_) => Ok(()),
            Err(error) if error.is_permanent() => Err(PluginError::invalid(format!("the mail server refuses it: {error}"))),
            Err(error) => Err(PluginError::internal(format!("the mail server: {error}"))),
        }
    }
}

fn written(headline: &str, message: &Message) -> String {
    let mut text = format!("{headline}\n\n");
    for failure in message.failures.iter().take(SHOWN) {
        let reason: String = failure.reason().lines().map(|line| format!("    {line}\n")).collect();
        text += &format!("{}\n\n{reason}\n", failure.name());
    }
    let more = message.failures.len().saturating_sub(SHOWN);
    if more > 0 {
        text += &format!("and {more} more failures\n\n");
    }
    text + &format!("See the run: {}\n", message.page)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Email).await
}
