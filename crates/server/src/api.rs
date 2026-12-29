//! What the server and the command say to each other, as JSON over HTTP.

use serde::{Deserialize, Serialize};

/// Answers [`About`].
pub const ABOUT: &str = "/v1";
/// Followed by a way to sign in. Sends a browser there. With [`Leaving`] in the address it ends at the command that waits for it,
/// otherwise at the path `page` of this server, with a cookie that it is signed in by.
pub const SIGN_IN: &str = "/v1/sign-in/";
/// Followed by a way to sign in, which sends the browser back here.
pub const SIGNED_IN: &str = "/v1/signed-in/";
/// `POST` gets [`Claim`] and answers [`Token`]; `DELETE` ends the token that it is asked with.
pub const TOKENS: &str = "/v1/tokens";
/// Answers [`Me`].
pub const ME: &str = "/v1/me";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub version: String,
    pub sign_in: Vec<Way>,
}

/// A way to sign in.
#[derive(Clone, Serialize, Deserialize)]
pub struct Way {
    pub id: String,
    /// For people to read.
    pub name: String,
}

/// The command listens on `port` of this computer, and has a secret that only it knows.
#[derive(Serialize, Deserialize)]
pub struct Leaving {
    pub port: u16,
    /// The SHA-256 of the secret.
    pub challenge: String,
}

#[derive(Serialize, Deserialize)]
pub struct Claim {
    /// What the browser brought to the command.
    pub code: String,
    /// What [`Leaving::challenge`] was made of.
    pub secret: String,
}

#[derive(Serialize, Deserialize)]
pub struct Token {
    pub token: String,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
pub struct Me {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
pub struct Refusal {
    /// For people to read.
    pub error: String,
}
