//! Texts that nobody can guess.

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use everytest_engine::{Error, Result};
use sha2::{Digest, Sha256};

pub fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|error| Error::Setup(format!("this system gives no random numbers: {error}")))?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

/// What is kept instead of a secret. As nobody can guess the secret, a quick hash is enough.
pub fn hash(secret: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(secret))
}
