//! Requests to AWS, signed as in <https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_sigv-create-signed-request.html>.

use std::{env, time::Duration};

use aws_lc_rs::{
    digest::{SHA256, digest},
    hmac::{self, HMAC_SHA256},
};
use everytest_plugin_sdk::{PluginError, Result, is_here};
use jiff::Timestamp;
use reqwest::{Method, StatusCode, header::HeaderMap};
use tokio::time::sleep;
use url::Url;

const CONNECTS_WITHIN: Duration = Duration::from_secs(3);
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);
/// How often a request is sent that AWS had no time for.
const TRIES: u32 = 6;
const PAUSE: Duration = Duration::from_millis(50);

#[derive(Clone)]
pub struct Aws {
    http: reqwest::Client,
    region: String,
    endpoint: Option<Url>,
    who: Who,
}

#[derive(Clone)]
struct Who {
    id: String,
    secret: String,
    /// Those that AWS gives out itself end after some hours, and have this too.
    token: Option<String>,
}

pub struct Request<'a> {
    pub service: &'a str,
    pub method: Method,
    /// With all signs encoded that need it.
    pub path: String,
    /// In the order of the names, encoded.
    pub query: String,
    /// In small letters.
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
    /// Whether it was sent before, and nobody knows what became of that.
    pub is_again: bool,
}

impl Aws {
    pub fn new(region: Option<String>, endpoint: Option<String>) -> Result<Self> {
        let variable = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
        let needed = |name: &str| variable(name).ok_or_else(|| PluginError::invalid(format!("the variable {name} is not set")));
        let region = region.or_else(|| variable("AWS_REGION"));
        let endpoint = endpoint.map(|endpoint| {
            let url = Url::parse(&endpoint).ok().filter(|url| url.has_host() && matches!(url.scheme(), "http" | "https"));
            url.ok_or_else(|| PluginError::invalid("`endpoint` begins with http:// or https://"))
        });
        let endpoint = endpoint.transpose()?;
        let mut http = reqwest::Client::builder().connect_timeout(CONNECTS_WITHIN).timeout(ANSWERS_WITHIN);
        if endpoint.as_ref().and_then(Url::host_str).is_some_and(is_here) {
            http = http.no_proxy();
        }
        Ok(Self {
            http: http.build().map_err(PluginError::internal)?,
            region: region.ok_or_else(|| PluginError::invalid("aws needs a `region`"))?,
            endpoint,
            who: Who {
                id: needed("AWS_ACCESS_KEY_ID")?,
                secret: needed("AWS_SECRET_ACCESS_KEY")?,
                token: variable("AWS_SESSION_TOKEN"),
            },
        })
    }

    pub fn region(&self) -> &str {
        &self.region
    }

    /// Sends a request that does the same when it arrives twice.
    pub async fn send(&self, request: &Request<'_>, is_busy: impl Fn(&Answer) -> bool) -> Result<Answer> {
        let (origin, host) = match &self.endpoint {
            Some(url) => {
                let host = url.host_str().unwrap_or_default();
                let host = url.port().map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
                (format!("{}://{host}", url.scheme()), host)
            }
            None => {
                let host = format!("{}.{}.amazonaws.com", request.service, self.region);
                (format!("https://{host}"), host)
            }
        };
        let address = format!("{origin}{}{}{}", request.path, if request.query.is_empty() { "" } else { "?" }, request.query);
        let mut is_again = false;
        for tried in 1.. {
            let mut sent = self.http.request(request.method.clone(), &address);
            for (name, value) in self.signed(request, &host, Timestamp::now()) {
                sent = sent.header(name, value);
            }
            let answer = async {
                let answer = sent.body(request.body.clone()).send().await?;
                let (status, headers) = (answer.status(), answer.headers().clone());
                reqwest::Result::Ok(Answer { status, headers, body: answer.bytes().await?.into(), is_again })
            };
            let failed = match answer.await {
                Ok(answer) if !answer.status.is_server_error() && !is_busy(&answer) => return Ok(answer),
                Ok(answer) => {
                    is_again |= answer.status.is_server_error();
                    format!("{} is busy: {}", request.service, answer.status)
                }
                Err(error) => {
                    is_again = true;
                    format!("{} cannot be reached: {}", request.service, error.without_url())
                }
            };
            if tried == TRIES {
                return Err(PluginError::internal(failed));
            }
            // Not all at the same moment again.
            let some = getrandom::u32().map_err(PluginError::internal)? % 50;
            sleep(PAUSE * 2_u32.pow(tried - 1) * (50 + some) / 100).await;
        }
        unreachable!("the last try answers")
    }

    /// The headers of a request, with the signature.
    fn signed(&self, request: &Request<'_>, host: &str, now: Timestamp) -> Vec<(&'static str, String)> {
        let time = now.strftime("%Y%m%dT%H%M%SZ").to_string();
        let day = &time[..8];
        let hash = hash(&request.body);
        let mut headers = request.headers.clone();
        headers.extend([("host", host.to_owned()), ("x-amz-content-sha256", hash.clone()), ("x-amz-date", time.clone())]);
        headers.extend(self.who.token.clone().map(|token| ("x-amz-security-token", token)));
        headers.sort_unstable();
        let names = headers.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(";");
        let lines: String = headers.iter().map(|(name, value)| format!("{name}:{}\n", value.trim())).collect();
        let whole = format!("{}\n{}\n{}\n{lines}\n{names}\n{hash}", request.method, request.path, request.query);
        let scope = format!("{day}/{}/{}/aws4_request", self.region, request.service);
        let text = format!("AWS4-HMAC-SHA256\n{time}\n{scope}\n{}", self::hash(whole.as_bytes()));
        let mut key = format!("AWS4{}", self.who.secret).into_bytes();
        for part in [day, &self.region, request.service, "aws4_request", &text] {
            key = hmac::sign(&hmac::Key::new(HMAC_SHA256, &key), part.as_bytes()).as_ref().to_vec();
        }
        let signature =
            format!("AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={names}, Signature={}", self.who.id, hex(&key));
        headers.push(("authorization", signature));
        headers
    }
}

fn hash(bytes: &[u8]) -> String {
    hex(digest(&SHA256, bytes).as_ref())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example "GET Object" of <https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-header-based-auth.html>.
    #[test]
    fn signs_as_amazon_does() {
        let who = Who {
            id: ["AKIAIOSFODNN7", "EXAMPLE"].concat(),
            secret: ["wJalrXUtnFEMI/K7MDENG", "/bPxRfiCY", "EXAMPLEKEY"].concat(),
            token: None,
        };
        let aws = Aws { http: reqwest::Client::new(), region: "us-east-1".into(), endpoint: None, who };
        let request = Request {
            service: "s3",
            method: Method::GET,
            path: "/test.txt".into(),
            query: String::new(),
            headers: vec![("range", "bytes=0-9".into())],
            body: Vec::new(),
        };
        let headers = aws.signed(&request, "examplebucket.s3.amazonaws.com", "2013-05-24T00:00:00Z".parse().unwrap());
        let (_, signature) = headers.last().unwrap();
        assert!(signature.ends_with("Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"), "{signature}");
    }
}
