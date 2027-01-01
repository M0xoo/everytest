//! The few requests of S3 that a test needs.

use std::time::Duration;

use aws_lc_rs::{
    digest,
    hmac::{self, HMAC_SHA256},
};
use everytest_plugin_sdk::{PluginError, Result, is_here};
use everytest_service_sdk::CONNECTS_WITHIN;
use jiff::Timestamp;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use reqwest::{
    Method, StatusCode,
    header::{CONTENT_LENGTH, CONTENT_TYPE, HeaderMap},
};
use url::Url;

const IN_QUERY: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');
const IN_PATH: &AsciiSet = &IN_QUERY.remove(b'/');
/// The region of a server that does not care.
const REGION: &str = "us-east-1";
/// A big file takes a while.
const ANSWERS_WITHIN: Duration = Duration::from_secs(30);

/// A server, and who asks it.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    /// `http://host:port`
    origin: String,
    host: String,
    user: String,
    password: String,
    region: String,
}

pub struct Bucket {
    pub name: String,
    pub made: Option<Timestamp>,
}

pub struct About {
    pub size: u64,
    pub kind: String,
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Client {
    /// Never says the address in an error, which has a password.
    pub fn new(address: &Url) -> Result<Self> {
        let host = match (address.host_str(), address.port()) {
            (Some(host), Some(port)) => format!("{host}:{port}"),
            (Some(host), None) => host.to_owned(),
            (None, _) => return Err(PluginError::invalid("the address of a server needs a host")),
        };
        let decoded = |text: &str| percent_decode_str(text).decode_utf8_lossy().into_owned();
        let region = address.query_pairs().find(|(name, _)| name == "region").map(|(_, region)| region.into_owned());
        let mut http = reqwest::Client::builder().connect_timeout(CONNECTS_WITHIN).timeout(ANSWERS_WITHIN);
        if address.host_str().is_some_and(is_here) {
            http = http.no_proxy();
        }
        Ok(Self {
            http: http.build().map_err(|error| PluginError::internal(error.to_string()))?,
            origin: format!("{}://{host}", address.scheme()),
            host,
            user: decoded(address.username()),
            password: decoded(address.password().unwrap_or_default()),
            region: region.unwrap_or_else(|| REGION.to_owned()),
        })
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        kind: Option<&str>,
        body: Vec<u8>,
    ) -> Result<Answer> {
        let path = utf8_percent_encode(path, IN_PATH).to_string();
        let mut query: Vec<_> =
            query.iter().map(|(name, value)| format!("{name}={}", utf8_percent_encode(value, IN_QUERY))).collect();
        query.sort();
        let query = query.join("&");
        let time = Timestamp::now().strftime("%Y%m%dT%H%M%SZ").to_string();
        let hash = hex(digest::digest(&digest::SHA256, &body).as_ref());
        let signed = self.sign(method.as_str(), &path, &query, &time, &hash);
        let mut request = self.http.request(method, format!("{}{path}?{query}", self.origin));
        request = request.header("x-amz-content-sha256", hash).header("x-amz-date", time).header("authorization", signed);
        if let Some(kind) = kind {
            request = request.header(CONTENT_TYPE, kind);
        }
        let failed = |error: reqwest::Error| {
            let reason = if error.is_timeout() { "no answer" } else { "it does not run there" };
            PluginError::invalid(format!("no connection to {}: {reason}", self.host))
        };
        let answer = request.body(body).send().await.map_err(failed)?;
        let (status, headers) = (answer.status(), answer.headers().clone());
        Ok(Answer { status, headers, body: answer.bytes().await.map_err(failed)?.into() })
    }

    /// See <https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-header-based-auth.html>.
    fn sign(&self, method: &str, path: &str, query: &str, time: &str, hash: &str) -> String {
        const HEADERS: &str = "host;x-amz-content-sha256;x-amz-date";
        let day = &time[..8];
        let request = format!(
            "{method}\n{path}\n{query}\nhost:{}\nx-amz-content-sha256:{hash}\nx-amz-date:{time}\n\n{HEADERS}\n{hash}",
            self.host
        );
        let scope = format!("{day}/{}/s3/aws4_request", self.region);
        let text =
            format!("AWS4-HMAC-SHA256\n{time}\n{scope}\n{}", hex(digest::digest(&digest::SHA256, request.as_bytes()).as_ref()));
        let mut key = format!("AWS4{}", self.password).into_bytes();
        for part in [day, &self.region, "s3", "aws4_request", &text] {
            key = hmac::sign(&hmac::Key::new(HMAC_SHA256, &key), part.as_bytes()).as_ref().to_vec();
        }
        format!("AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={HEADERS}, Signature={}", self.user, hex(&key))
    }

    pub async fn buckets(&self) -> Result<Vec<Bucket>> {
        let answer = self.send(Method::GET, "/", &[], None, Vec::new()).await?.good()?;
        let text = String::from_utf8_lossy(&answer.body).into_owned();
        let bucket = |part: &str| {
            Some(Bucket { name: inside(part, "Name")?, made: inside(part, "CreationDate").and_then(|date| date.parse().ok()) })
        };
        Ok(parts(&text, "Bucket").filter_map(bucket).collect())
    }

    pub async fn make(&self, bucket: &str) -> Result<()> {
        // Only this region must not be named.
        let place = (self.region != REGION).then(|| {
            let place = format!("<LocationConstraint>{}</LocationConstraint>", self.region);
            format!("<CreateBucketConfiguration>{place}</CreateBucketConfiguration>")
        });
        self.send(Method::PUT, &format!("/{bucket}"), &[], None, place.unwrap_or_default().into()).await?.good().map(|_| ())
    }

    /// Deletes a bucket with all that is in it.
    pub async fn drop(&self, bucket: &str) -> Result<()> {
        self.empty(bucket).await?;
        self.send(Method::DELETE, &format!("/{bucket}"), &[], None, Vec::new()).await?.good().map(|_| ())
    }

    pub async fn empty(&self, bucket: &str) -> Result<()> {
        for key in self.keys(bucket, "").await? {
            self.send(Method::DELETE, &format!("/{bucket}/{key}"), &[], None, Vec::new()).await?.good()?;
        }
        Ok(())
    }

    pub async fn put(&self, bucket: &str, key: &str, kind: &str, body: Vec<u8>) -> Result<()> {
        self.send(Method::PUT, &format!("/{bucket}/{key}"), &[], Some(kind), body).await?.good().map(|_| ())
    }

    pub async fn get(&self, bucket: &str, key: &str) -> Result<Option<Vec<u8>>> {
        let answer = self.send(Method::GET, &format!("/{bucket}/{key}"), &[], None, Vec::new()).await?;
        // Without a bucket, no file will come.
        if answer.status == StatusCode::NOT_FOUND && !answer.says("NoSuchBucket") {
            return Ok(None);
        }
        answer.good().map(|answer| Some(answer.body))
    }

    pub async fn about(&self, bucket: &str, key: &str) -> Result<Option<About>> {
        let answer = self.send(Method::HEAD, &format!("/{bucket}/{key}"), &[], None, Vec::new()).await?;
        if answer.status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let answer = answer.good()?;
        let header = |name| answer.headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or_default();
        Ok(Some(About { size: header(CONTENT_LENGTH).parse().unwrap_or_default(), kind: header(CONTENT_TYPE).to_owned() }))
    }

    /// The names of all files that begin with `prefix`, sorted.
    pub async fn keys(&self, bucket: &str, prefix: &str) -> Result<Vec<String>> {
        let mut keys = Vec::new();
        let mut next: Option<String> = None;
        loop {
            let mut query = vec![("list-type", "2"), ("prefix", prefix)];
            query.extend(next.as_deref().map(|next| ("continuation-token", next)));
            let answer = self.send(Method::GET, &format!("/{bucket}"), &query, None, Vec::new()).await?.good()?;
            let text = String::from_utf8_lossy(&answer.body).into_owned();
            keys.extend(parts(&text, "Contents").filter_map(|part| inside(part, "Key")));
            next = inside(&text, "NextContinuationToken").filter(|_| inside(&text, "IsTruncated").as_deref() == Some("true"));
            if next.is_none() {
                return Ok(keys);
            }
        }
    }
}

impl Answer {
    fn says(&self, code: &str) -> bool {
        inside(&String::from_utf8_lossy(&self.body), "Code").as_deref() == Some(code)
    }

    fn good(self) -> Result<Self> {
        if self.status.is_success() {
            return Ok(self);
        }
        let text = String::from_utf8_lossy(&self.body);
        let said = inside(&text, "Message").filter(|said| !said.is_empty()).or_else(|| inside(&text, "Code"));
        Err(PluginError::invalid(said.unwrap_or_else(|| format!("the server answered {}", self.status))))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What is between each `<name>` and its end.
fn parts<'a>(text: &'a str, name: &str) -> impl Iterator<Item = &'a str> {
    let (begin, end) = (format!("<{name}>"), format!("</{name}>"));
    let parts: Vec<_> = text.split(&begin).skip(1).filter_map(|part| Some(part.split_once(&end)?.0)).collect();
    parts.into_iter()
}

fn inside(text: &str, name: &str) -> Option<String> {
    parts(text, name).next().map(plain)
}

/// A text of XML as it is meant.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut parts = text.split('&');
    plain.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let (name, rest) = part.split_once(';').unwrap_or((part, ""));
        let number = |digits: &str, base| u32::from_str_radix(digits, base).ok().and_then(char::from_u32);
        let meant = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name.strip_prefix("#x").map_or_else(|| number(name.strip_prefix('#')?, 10), |digits| number(digits, 16)),
        };
        plain.extend(meant);
        plain.push_str(rest);
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_as_the_example_of_amazon() {
        let address = Url::parse("https://AKIAIOSFODNN7EXAMPLE@examplebucket.s3.amazonaws.com").unwrap();
        let mut client = Client::new(&address).unwrap();
        client.password = ["wJalrXUtnFEMI/K7MDENG", "bPxRfiCYEXAMPLEKEY"].join("/");
        let empty = hex(digest::digest(&digest::SHA256, b"").as_ref());
        let signed = client.sign("GET", "/", "max-keys=2&prefix=J", "20130524T000000Z", &empty);
        assert!(signed.ends_with("Signature=34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7"), "{signed}");
    }

    #[test]
    fn names_are_read_as_they_are_meant() {
        let text = "<A><Contents><Key>a&amp;b&#x20;c&#228;.txt</Key></Contents><Contents><Key>d</Key></Contents></A>";
        let keys: Vec<_> = parts(text, "Contents").filter_map(|part| inside(part, "Key")).collect();
        assert_eq!(keys, ["a&b cä.txt", "d"]);
    }
}
