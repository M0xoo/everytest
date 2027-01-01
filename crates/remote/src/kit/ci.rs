//! What a plugin that knows the jobs of a CI service has to be able to do.

use std::path::Path;

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use everytest_engine::Result;
pub use everytest_protocol::ci::KIND;
use everytest_protocol::{
    ErrorCode, Method,
    ci::{CHECK, Check, Job},
    connection::Target,
    from_json,
};
use serde_json::{Value, json};
use tokio::time::timeout;

use super::{Checked, Checks, SOON, close, later, open, options_of, stranger};
use crate::plugin::Plugin;

const AUDIENCE: &str = "http://127.0.0.1:4700";

/// Sees whether a server can trust a plugin with the tokens of CI jobs, as far as that goes without a job.
pub async fn examine(program: &Path, name: &str, target: &Target) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    checks.tell("refuses an action it does not know", stranger(&plugin, target).await);
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    checks.tell("refuses what is no token", refuses(&plugin, target, &["", "hello", "a.b.c"]).await);
    let unsigned = unsigned();
    let signed_by_nobody = [format!("{unsigned}AAAA"), unsigned];
    checks.tell("refuses a token that nobody signed", refuses(&plugin, target, &signed_by_nobody).await);
    let ended = plugin.hang_up(SOON).await;
    checks.tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    println!("  Whether a real job gets in only shows with one: start `everytest server` with it, and run one");
    Ok(checks.are_fine)
}

/// The token of a job of `acme/shop` that is for our audience, ends in the year 2100, and has no signature.
fn unsigned() -> String {
    let encoded = |part: Value| BASE64_URL_SAFE_NO_PAD.encode(part.to_string());
    let job = json!({ "aud": AUDIENCE, "exp": 4_102_444_800_u64, "repository": "acme/shop", "repository_id": "7" });
    format!("{}.{}.", encoded(json!({ "alg": "none" })), encoded(job))
}

async fn refuses(plugin: &Plugin, target: &Target, tokens: &[impl AsRef<str>]) -> Checked {
    let session = open(plugin, target).await?;
    for token in tokens {
        let check = Check { token: token.as_ref().to_owned(), audience: AUDIENCE.to_owned() };
        let answer = timeout(SOON, plugin.ask(Method::Call, Some(session), Some(CHECK), &check)).await;
        match answer.map_err(|_| "`check` was not answered".to_owned())? {
            Err(error) if error.code == ErrorCode::Invalid => {}
            Err(error) => {
                return Err(format!(
                    "the code has to be `invalid`, so that whoever sent the token reads why, and was {:?}: {error}",
                    error.code
                ));
            }
            Ok(answer) => {
                return Err(match from_json::<Job>(answer.as_deref()) {
                    Ok(job) => format!("it took \"{}\" for a job of \"{}\", with no proof", check.token, job.repository),
                    Err(_) => "`check` answered, and has to fail with the code `invalid`".into(),
                });
            }
        }
    }
    close(plugin, session).await?;
    Ok(String::new())
}
