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

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub version: String,
    /// What `--on` calls this server.
    pub on: String,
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

/// What somebody may do in an account, each also what the ones before it may.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Sees everything.
    Viewer,
    /// Also runs tests, and makes projects and keys.
    Member,
    /// Also decides who is in it.
    Owner,
}

/// Who asks: `GET /v1/me`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub id: String,
    pub name: String,
    pub accounts: Vec<Mine>,
    /// One person makes one team, so that new teams do not give new free minutes.
    pub can_make_team: bool,
}

/// A name that projects are under: somebody's own, or that of a team.
#[derive(Serialize)]
pub struct Mine {
    pub id: String,
    pub name: String,
    /// Whether it is their own and not a team.
    pub own: bool,
    pub role: Role,
    pub people: usize,
}

/// `POST /v1/accounts`
#[derive(Deserialize)]
pub struct NewTeam {
    pub id: String,
    /// For people to read, if it is not the id.
    pub name: Option<String>,
}

/// `GET /v1/accounts/{account}/members`
#[derive(Serialize)]
pub struct People {
    pub members: Vec<Member>,
    /// Only owners see them.
    pub invitations: Vec<Invitation>,
}

#[derive(Serialize)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub role: Role,
    /// In milliseconds since 1970, as all times.
    pub since: u64,
    /// The keys they made, which stop with them. Only owners see them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Key>,
}

/// `GET` and `POST /v1/accounts/{account}/projects`
#[derive(Serialize)]
pub struct Project {
    pub id: String,
    /// How many minutes a month it may use, if that is less than the account has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
}

#[derive(Deserialize)]
pub struct NewProject {
    pub id: String,
}

/// `PATCH /v1/accounts/{account}/projects/{id}`
#[derive(Deserialize)]
pub struct ProjectLimit {
    pub minutes: Option<u32>,
}

/// `GET` and `POST /v1/accounts/{account}/keys`
#[derive(Clone, Serialize)]
pub struct Key {
    pub id: String,
    pub name: String,
    pub project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// The name of who made it.
    pub by: String,
    pub made: u64,
    pub ends: u64,
    /// When it was last used, give or take a minute.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<u64>,
}

#[derive(Deserialize)]
pub struct NewKey {
    pub name: String,
    pub project: String,
    pub minutes: Option<u32>,
    pub ends: Option<u64>,
}

/// The only answer that has the key itself.
#[derive(Serialize)]
pub struct MadeKey {
    pub key: String,
    #[serde(flatten)]
    pub about: Key,
}

/// What a key is for: `GET /v1/key`, asked with it.
#[derive(Serialize)]
pub struct KeyFor {
    pub name: String,
    pub account: String,
    pub project: String,
    pub ends: u64,
}

/// `PATCH /v1/accounts/{account}/members/{id}`
#[derive(Deserialize)]
pub struct NewRole {
    pub role: Role,
}

/// `POST /v1/accounts/{account}/invitations`
#[derive(Deserialize)]
pub struct Invite {
    /// Their name at `how`.
    pub who: String,
    /// A way to sign in of this server, or `mail`.
    pub how: String,
    pub role: Role,
}

#[derive(Serialize)]
pub struct Invitation {
    pub id: String,
    pub who: String,
    pub how: String,
    pub role: Role,
    pub made: u64,
    pub ends: u64,
    /// To hand on. Only the answer to [`Invite`] has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// What somebody sees who was invited: `GET /v1/invitations/{account}/{secret}`. `POST` there accepts it.
#[derive(Serialize)]
pub struct Invited {
    pub account: String,
    pub name: String,
    pub by: String,
    pub who: String,
    pub how: String,
    pub role: Role,
}

#[derive(Serialize, Deserialize)]
pub struct Refusal {
    /// For people to read.
    pub error: String,
}
