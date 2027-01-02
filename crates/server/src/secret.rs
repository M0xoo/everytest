//! Texts that nobody can guess.

use base64::{
    Engine,
    prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD},
};
use everytest_engine::{Error, Result};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

/// What the secret of a webhook begins with, as in https://www.standardwebhooks.com.
const WEBHOOK: &str = "whsec_";

fn bytes() -> Result<[u8; 32]> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|error| Error::Setup(format!("this system gives no random numbers: {error}")))?;
    Ok(bytes)
}

pub fn random() -> Result<String> {
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes()?))
}

/// A UUID of version 4.
pub fn uuid() -> Result<String> {
    let mut number = u128::from_be_bytes(bytes()?[..16].try_into().expect("16 bytes"));
    number = number & !(0xf << 76) & !(0x3 << 62) | 0x4 << 76 | 0x2 << 62;
    let digits = format!("{number:032x}");
    Ok([&digits[..8], &digits[8..12], &digits[12..16], &digits[16..20], &digits[20..]].join("-"))
}

pub fn webhook_secret() -> Result<String> {
    Ok(format!("{WEBHOOK}{}", BASE64_STANDARD.encode(bytes()?)))
}

/// What proves that a message comes from here and when, in seconds since 1970.
pub fn signature(secret: &str, id: &str, time: u64, body: &str) -> String {
    let key = BASE64_STANDARD.decode(secret.trim_start_matches(WEBHOOK)).unwrap_or_default();
    let mut signed = Hmac::<Sha256>::new_from_slice(&key).expect("takes a key of any length");
    signed.update(format!("{id}.{time}.{body}").as_bytes());
    format!("v1,{}", BASE64_STANDARD.encode(signed.finalize().into_bytes()))
}

/// What is kept instead of a secret. As nobody can guess the secret, a quick hash is enough.
pub fn hash(secret: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(secret))
}
