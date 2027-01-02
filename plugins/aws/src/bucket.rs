//! Files in a bucket of S3.

use std::time::{SystemTime, UNIX_EPOCH};

use aws_lc_rs::digest::{SHA256, digest};
use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_plugin_sdk::{PluginError, Result};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use reqwest::{Method, StatusCode};

use crate::aws::{Answer, Aws, Request};

const IN_QUERY: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');
const IN_PATH: &AsciiSet = &IN_QUERY.remove(b'/');
/// From when on a file counts as gone. The bucket itself has a rule that deletes the old ones.
const EXPIRES: &str = "x-amz-meta-expires";

pub struct Bucket {
    aws: Aws,
    name: String,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl Bucket {
    pub fn new(aws: Aws, name: String) -> Self {
        Self { aws, name }
    }

    async fn send(
        &self,
        method: Method,
        name: &str,
        query: String,
        headers: Vec<(&'static str, String)>,
        body: Vec<u8>,
    ) -> Result<Answer> {
        let path = format!("/{}/{}", self.name, utf8_percent_encode(name, IN_PATH));
        let path = if name.is_empty() { path.trim_end_matches('/').to_owned() } else { path };
        let request = Request { service: "s3", method, path, query, headers, body };
        self.aws.send(&request, |answer| answer.status == StatusCode::TOO_MANY_REQUESTS).await
    }

    pub async fn keep(&self, name: &str, bytes: Vec<u8>, expires: Option<u64>) -> Result<()> {
        let headers = expires.map(|expires| (EXPIRES, expires.to_string())).into_iter().collect();
        good(self.send(Method::PUT, &key(name), String::new(), headers, bytes).await?).map(|_| ())
    }

    pub async fn fetch(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let answer = self.send(Method::GET, &key(name), String::new(), Vec::new(), Vec::new()).await?;
        if answer.status == StatusCode::NOT_FOUND && !text(&answer).contains("NoSuchBucket") {
            return Ok(None);
        }
        let answer = good(answer)?;
        let expires = answer.headers.get(EXPIRES).and_then(|expires| expires.to_str().ok()?.parse::<u64>().ok());
        Ok(expires.is_none_or(|expires| expires > now()).then_some(answer.body))
    }

    /// A bucket that keeps old versions still has them afterwards, unless it is `for_good`.
    pub async fn drop(&self, prefix: &str, for_good: bool) -> Result<()> {
        let prefix = key(prefix);
        let prefix = utf8_percent_encode(&prefix, IN_QUERY);
        let query = if for_good {
            format!("encoding-type=url&prefix={prefix}&versions=")
        } else {
            format!("encoding-type=url&list-type=2&prefix={prefix}")
        };
        loop {
            // What was listed is gone after each round, so the next one begins at the front again.
            let answer = good(self.send(Method::GET, "", query.clone(), Vec::new(), Vec::new()).await?)?;
            let objects = if for_good {
                versions(&text(&answer))
            } else {
                named(&text(&answer)).map(|name| object(&name)).collect::<String>()
            };
            if objects.is_empty() {
                return Ok(());
            }
            let body = format!("<Delete><Quiet>true</Quiet>{objects}</Delete>").into_bytes();
            let sum = BASE64_STANDARD.encode(digest(&SHA256, &body));
            let headers = vec![("content-type", "application/xml".into()), ("x-amz-checksum-sha256", sum)];
            let answer = good(self.send(Method::POST, "", "delete=".into(), headers, body).await?)?;
            if let Some(code) = between(&text(&answer), "Code").next() {
                return Err(PluginError::internal(format!("the bucket {} does not delete: {code}", self.name)));
            }
        }
    }
}

/// What a file is called in the bucket. No part of it is `.` or `..`, as those get lost on the way in an address.
fn key(name: &str) -> String {
    name.replace('%', "%25").replace('.', "%2E")
}

fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).into_owned()
}

fn good(answer: Answer) -> Result<Answer> {
    if answer.status.is_success() {
        return Ok(answer);
    }
    let text = text(&answer);
    let why = between(&text, "Code").next().unwrap_or_default();
    Err(PluginError::internal(format!("S3 answers {} {why}", answer.status.as_u16())))
}

/// What is between each `<name>` and its end.
fn between<'a>(text: &'a str, name: &str) -> impl Iterator<Item = &'a str> {
    let (begin, end) = (format!("<{name}>"), format!("</{name}>"));
    let parts: Vec<_> = text.split(&begin).skip(1).filter_map(|part| Some(part.split_once(&end)?.0)).collect();
    parts.into_iter()
}

/// The names in a list, which has them encoded as in an address.
fn named(list: &str) -> impl Iterator<Item = String> {
    between(list, "Key").map(|name| percent_decode_str(&name.replace('+', " ")).decode_utf8_lossy().into_owned())
}

fn object(name: &str) -> String {
    format!("<Object><Key>{}</Key></Object>", escaped(name))
}

/// Every version in a list, and every mark that something was deleted.
fn versions(list: &str) -> String {
    let all = between(list, "Version").chain(between(list, "DeleteMarker"));
    all.filter_map(|one| {
        let (name, id) = (named(one).next()?, between(one, "VersionId").next()?);
        Some(format!("<Object><Key>{}</Key><VersionId>{id}</VersionId></Object>", escaped(&name)))
    })
    .collect()
}

fn escaped(name: &str) -> String {
    name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
