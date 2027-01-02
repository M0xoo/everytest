//! Gives runs a machine of their own: a MicroVM of AWS Lambda.
//!
//! AWS knows such a machine only by an id that it chooses, so the table has the id under the name that the server chose. The name
//! is there before the machine is, and AWS starts one machine for it however often it is asked. So none is lost if the server
//! stops in between.

use std::collections::BTreeMap;

use everytest_plugin_sdk::{
    PluginError, Result,
    machines::{Find, List, Offer, Reach, Start, Started, Wants},
    storage::{self, Change, Entry},
};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    aws::{Aws, Request},
    bucket::now,
    table::Table,
};

const PATH: &str = "/2025-09-09/microvms";
/// Where whatever lets a connection into the machine listens.
const DOOR: u16 = 8080;
/// For how long a token opens it, in minutes. A connection may last longer.
const LETS_IN_FOR: u32 = 5;
/// How much longer than a machine its name is kept, in seconds.
const SPARE: u64 = 600;

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Options {
    /// The ARN of what is on the disk of a machine.
    pub image: String,
    /// Without it, the newest that works.
    pub image_version: Option<String>,
    pub table: String,
    pub region: Option<String>,
    pub endpoint: Option<String>,
    /// What the image was made for: `arm64` or `x64`, and how many GB.
    pub processor: String,
    pub memory: u32,
    /// What a start and a minute cost at most, in dollars.
    pub start: f64,
    pub minute: f64,
}

pub struct Microvms {
    aws: Aws,
    table: Table,
    image: String,
    image_version: Option<String>,
    processor: String,
    offer: Offer,
}

/// What the table has for a name.
#[derive(Serialize, Deserialize)]
struct Known {
    seconds: u32,
    /// None as long as nobody knows whether it started.
    on: Option<Machine>,
}

#[derive(Serialize, Deserialize)]
struct Machine {
    id: String,
    endpoint: String,
    /// When AWS has ended it for sure, in seconds since 1970.
    #[serde(default)]
    over: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Told {
    microvm_id: String,
    endpoint: String,
    state: String,
}

impl Told {
    fn is_on(&self) -> Result<bool> {
        match self.state.as_str() {
            "RUNNING" => Ok(true),
            "PENDING" => Ok(false),
            state => Err(PluginError::internal(format!("the machine is {}", state.to_lowercase()))),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Token {
    auth_token: BTreeMap<String, String>,
}

fn key(Find { owner, name }: &Find) -> String {
    format!("microvm/{owner}/{name}")
}

/// AWS did not do it, and says so.
struct No {
    status: StatusCode,
    why: String,
}

impl From<No> for PluginError {
    fn from(No { status, why }: No) -> Self {
        let why = format!("AWS answers {}: {why}", status.as_u16());
        match status {
            // There is no such image or machine, or it cannot be like this.
            StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND => PluginError::invalid(why),
            _ => PluginError::internal(why),
        }
    }
}

fn read<T: DeserializeOwned>(answer: &[u8]) -> Result<T> {
    serde_json::from_slice(answer).map_err(PluginError::internal)
}

impl Microvms {
    pub fn new(options: Options) -> Result<Self> {
        let aws = Aws::new(options.region, options.endpoint)?;
        let offer = Offer {
            processors: (options.memory / 2).max(1),
            memory: options.memory,
            start: options.start,
            minute: options.minute,
            least: 0,
            problems: Vec::new(),
        };
        let table = Table::new(aws.clone(), options.table);
        let Options { image, image_version, processor, .. } = options;
        Ok(Self { aws, table, image, image_version, processor, offer })
    }

    pub fn offer(&self) -> &Offer {
        &self.offer
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> Result<std::result::Result<Vec<u8>, No>> {
        let request = Request {
            service: "lambda",
            method,
            path: format!("{PATH}{path}"),
            query: String::new(),
            headers: vec![("content-type", "application/json".into())],
            body: body.map(|body| body.to_string().into_bytes()).unwrap_or_default(),
        };
        let answer = self.aws.send(&request, |answer| answer.status == StatusCode::TOO_MANY_REQUESTS).await?;
        if answer.status.is_success() {
            return Ok(Ok(answer.body));
        }
        let body: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
        let why = body.get("message").or_else(|| body.get("Message")).and_then(Value::as_str).unwrap_or_default();
        Ok(Err(No { status: answer.status, why: why.to_owned() }))
    }

    fn check(&self, wants: &Wants) -> Result<()> {
        let never = |what: String| Err(PluginError::invalid(what));
        if let Some(system) = wants.system.as_ref().filter(|system| *system != "linux") {
            return never(format!("the machines here have linux, not {system}"));
        }
        if let Some(processor) = wants.processor.as_ref().filter(|processor| **processor != self.processor) {
            return never(format!("the machines here have the processor {}, not {processor}", self.processor));
        }
        if let Some(memory) = wants.memory.filter(|memory| *memory > self.offer.memory) {
            return never(format!("the machines here have {} GB, not {memory}", self.offer.memory));
        }
        if let Some(region) = wants.region.as_ref().filter(|region| *region != self.aws.region()) {
            return never(format!("the machines here are in {}, not in {region}", self.aws.region()));
        }
        if let Some(label) = wants.labels.first() {
            return never(format!("no machine here has the label {label}"));
        }
        Ok(())
    }

    async fn known(&self, at: &Find) -> Result<Option<(Known, u64)>> {
        let Some(Entry { value, version, .. }) = self.table.read(&key(at)).await? else { return Ok(None) };
        Ok(Some((serde_json::from_value(value).map_err(PluginError::internal)?, version)))
    }

    async fn note(&self, at: &Find, version: Option<u64>, known: Option<&Known>) -> Result<bool> {
        let expires = known.map(|known| now() + u64::from(known.seconds) + SPARE);
        let value = known.map(serde_json::to_value).transpose().map_err(PluginError::internal)?;
        self.table.write(vec![Change { key: key(at), version, value, expires }]).await
    }

    /// Starts it, or finds the one that was started for this name.
    async fn run(&self, at: &Find, seconds: u32) -> Result<std::result::Result<Told, No>> {
        let region = self.aws.region();
        let mut body = json!({
            "clientToken": format!("{}/{}", at.owner, at.name),
            "imageIdentifier": self.image,
            "maximumDurationInSeconds": seconds,
            "ingressNetworkConnectors": [format!("arn:aws:lambda:{region}:aws:network-connector:aws-network-connector:HTTP_INGRESS")],
            "logging": { "disabled": {} },
        });
        if let Some(version) = &self.image_version {
            body["imageVersion"] = version.as_str().into();
        }
        match self.ask(Method::POST, "", Some(body)).await? {
            Ok(told) => Ok(Ok(read(&told)?)),
            Err(no) => Ok(Err(no)),
        }
    }

    pub async fn start(&self, Start { owner, name, seconds, wants }: Start) -> Result<Started> {
        self.check(&wants)?;
        let at = Find { owner, name };
        if self.known(&at).await?.is_none() {
            // If somebody else was first, it is there as well.
            self.note(&at, None, Some(&Known { seconds, on: None })).await?;
        }
        let late = || PluginError::internal("another server starts this machine at the moment");
        let (known, version) = self.known(&at).await?.ok_or_else(late)?;
        if let Some(Machine { id, .. }) = known.on {
            let told = self.ask(Method::GET, &format!("/{id}"), None).await?;
            return Ok(Started { is_on: read::<Told>(&told?)?.is_on()?, why: None });
        }
        let told = match self.run(&at, known.seconds).await? {
            Ok(told) => told,
            Err(no) => {
                // There is nothing to end.
                self.note(&at, Some(version), None).await?;
                return Err(no.into());
            }
        };
        let is_on = told.is_on()?;
        let over = Some(now() + u64::from(known.seconds));
        let on = Some(Machine { id: told.microvm_id, endpoint: told.endpoint, over });
        if !self.note(&at, Some(version), Some(&Known { seconds: known.seconds, on })).await? {
            return Err(late());
        }
        Ok(Started { is_on, why: None })
    }

    pub async fn stop(&self, at: Find) -> Result<()> {
        let Some((known, version)) = self.known(&at).await? else { return Ok(()) };
        let id = match known.on {
            Some(Machine { id, .. }) => Some(id),
            // Nobody knows whether it started. AWS says so when it is asked for the same again.
            None => self.run(&at, known.seconds).await?.ok().map(|told| told.microvm_id),
        };
        if let Some(id) = id {
            match self.ask(Method::DELETE, &format!("/{id}"), None).await? {
                Err(no) if no.status != StatusCode::NOT_FOUND => return Err(no.into()),
                _ => {}
            }
        }
        self.note(&at, Some(version), None).await?;
        Ok(())
    }

    pub async fn list(&self, List { owner }: List) -> Result<Vec<String>> {
        const MANY: usize = 1000;
        let group = format!("microvm/{owner}");
        let mut names = Vec::new();
        let mut after = None;
        loop {
            let some = self.table.list(storage::List { group: group.clone(), after, limit: MANY }).await?;
            let is_last = some.len() < MANY;
            let mut last = None;
            for Entry { key, value, .. } in some {
                let Some((_, name)) = key.rsplit_once('/') else { continue };
                last = Some(name.to_owned());
                let known: Known = serde_json::from_value(value).map_err(PluginError::internal)?;
                // The name is kept for longer than the machine.
                if known.on.and_then(|machine| machine.over).is_none_or(|over| over > now()) {
                    names.push(name.to_owned());
                }
            }
            if is_last {
                return Ok(names);
            }
            after = last;
        }
    }

    pub async fn reach(&self, at: &Find) -> Result<Reach> {
        let known = self.known(at).await?.and_then(|(known, _)| known.on);
        let Machine { id, endpoint, .. } = known.ok_or_else(|| PluginError::invalid("there is no such machine"))?;
        let body = json!({ "expirationInMinutes": LETS_IN_FOR, "allowedPorts": [{ "port": DOOR }] });
        let token = self.ask(Method::POST, &format!("/{id}/auth-token"), Some(body)).await?;
        let Token { auth_token: mut headers } = read(&token?)?;
        headers.insert("X-aws-proxy-port".into(), DOOR.to_string());
        let url = if endpoint.contains("://") { endpoint } else { format!("https://{endpoint}") };
        Ok(Reach { url, headers })
    }
}
