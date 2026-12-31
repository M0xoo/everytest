//! Entries in a table of DynamoDB. The table has the group of an entry as its partition key and the name in it as its sort key.

use everytest_plugin_sdk::{
    PluginError, Result,
    storage::{Change, Entry, List},
};
use reqwest::Method;
use serde_json::{Value, json};

use crate::{
    aws::{Answer, Aws, Request},
    bucket::now,
};

/// How many changes a transaction can have.
const MOST: usize = 100;

pub struct Table {
    aws: Aws,
    name: String,
}

/// What DynamoDB says when it does not do something.
struct No {
    kind: String,
    whole: Value,
}

impl Table {
    pub fn new(aws: Aws, name: String) -> Self {
        Self { aws, name }
    }

    /// Whether it was sent before is known with the answer.
    async fn ask(&self, action: &str, body: &Value) -> Result<(std::result::Result<Value, No>, bool)> {
        let request = Request {
            service: "dynamodb",
            method: Method::POST,
            path: "/".into(),
            query: String::new(),
            headers: vec![
                ("content-type", "application/x-amz-json-1.0".into()),
                ("x-amz-target", format!("DynamoDB_20120810.{action}")),
            ],
            body: serde_json::to_vec(body).map_err(PluginError::internal)?,
        };
        let answer = self.aws.send(&request, |answer| no(answer).is_some_and(|no| no.is_busy())).await?;
        let is_again = answer.is_again;
        if let Some(no) = no(&answer) {
            return Ok((Err(no), is_again));
        }
        Ok((Ok(serde_json::from_slice(&answer.body).map_err(PluginError::internal)?), is_again))
    }

    fn failed(&self, no: &No) -> PluginError {
        let why = no.whole.get("message").or_else(|| no.whole.get("Message")).and_then(Value::as_str).unwrap_or_default();
        PluginError::internal(format!("the table {}: {} {why}", self.name, no.kind))
    }

    pub async fn read(&self, key: &str) -> Result<Option<Entry>> {
        let body = json!({ "TableName": self.name, "Key": place(key)?, "ConsistentRead": true });
        let answer = self.ask("GetItem", &body).await?.0.map_err(|no| self.failed(&no))?;
        answer.get("Item").filter(|item| is_there(item)).map(entry).transpose()
    }

    pub async fn list(&self, list: List) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        let mut from = Value::Null;
        while entries.len() < list.limit {
            let mut values = json!({ ":group": { "S": list.group } });
            let mut which = "#group = :group".to_owned();
            if let Some(after) = list.after.as_deref().filter(|after| !after.is_empty()) {
                values[":after"] = json!({ "S": after });
                which.push_str(" AND #name > :after");
            }
            let mut body = json!({
                "TableName": self.name,
                "ConsistentRead": true,
                "KeyConditionExpression": which,
                "ExpressionAttributeNames": { "#group": "group" },
                "ExpressionAttributeValues": values,
                "Limit": list.limit - entries.len(),
            });
            if which.contains("#name") {
                body["ExpressionAttributeNames"]["#name"] = "name".into();
            }
            if !from.is_null() {
                body["ExclusiveStartKey"] = from;
            }
            let mut answer = self.ask("Query", &body).await?.0.map_err(|no| self.failed(&no))?;
            for item in answer["Items"].as_array().into_iter().flatten().filter(|item| is_there(item)) {
                entries.push(entry(item)?);
            }
            from = answer["LastEvaluatedKey"].take();
            if from.is_null() {
                break;
            }
        }
        Ok(entries)
    }

    pub async fn write(&self, changes: Vec<Change>) -> Result<bool> {
        if changes.len() > MOST {
            return Err(PluginError::invalid(format!("one write can have {MOST} changes")));
        }
        if changes.is_empty() {
            return Ok(true);
        }
        let version = random()?;
        if let [change @ Change { value: Some(_), .. }] = &changes[..] {
            return self.put(change, version).await;
        }
        let actions = changes.iter().map(|change| self.action(change, version)).collect::<Result<Vec<_>>>()?;
        // With the same token, DynamoDB does it once only.
        let body = json!({ "TransactItems": actions, "ClientRequestToken": format!("{version:020}") });
        match self.ask("TransactWriteItems", &body).await?.0 {
            Ok(_) => Ok(true),
            Err(no) if no.is_too_late() => Ok(false),
            Err(no) => Err(self.failed(&no)),
        }
    }

    /// One entry alone costs half of what it does in a transaction.
    async fn put(&self, change: &Change, version: u64) -> Result<bool> {
        let mut body = self.action(change, version)?["Put"].take();
        body["ReturnValuesOnConditionCheckFailure"] = "ALL_OLD".into();
        match self.ask("PutItem", &body).await? {
            (Ok(_), _) => Ok(true),
            // Sent twice, it may be itself that was there first.
            (Err(no), is_again) if no.is_too_late() => {
                Ok(is_again && no.whole["Item"]["version"]["N"].as_str() == Some(&version.to_string()))
            }
            (Err(no), _) => Err(self.failed(&no)),
        }
    }

    fn action(&self, change: &Change, version: u64) -> Result<Value> {
        let mut key = place(&change.key)?;
        let mut names = json!({ "#expires": "expires" });
        let mut values = json!({ ":now": { "N": now().to_string() } });
        let condition = if let Some(version) = change.version {
            names["#version"] = "version".into();
            values[":version"] = json!({ "N": version.to_string() });
            "#version = :version AND (attribute_not_exists(#expires) OR #expires > :now)"
        } else {
            names["#name"] = "name".into();
            // What is too old may still be there for some days.
            "attribute_not_exists(#name) OR #expires <= :now"
        };
        let mut action = json!({
            "TableName": self.name,
            "ConditionExpression": condition,
            "ExpressionAttributeNames": names,
            "ExpressionAttributeValues": values,
        });
        let Some(value) = &change.value else {
            action["Key"] = key;
            return Ok(json!({ "Delete": action }));
        };
        key["value"] = json!({ "S": value.to_string() });
        key["version"] = json!({ "N": version.to_string() });
        if let Some(expires) = change.expires {
            key["expires"] = json!({ "N": expires.to_string() });
        }
        action["Item"] = key;
        Ok(json!({ "Put": action }))
    }
}

impl No {
    /// Somebody else was first, or writes at this moment.
    fn is_too_late(&self) -> bool {
        match self.kind.as_str() {
            "ConditionalCheckFailedException" | "TransactionConflictException" => true,
            "TransactionCanceledException" => {
                let is_late = |reason: &str| matches!(reason, "None" | "ConditionalCheckFailed" | "TransactionConflict");
                self.reasons().all(is_late)
            }
            _ => false,
        }
    }

    fn is_busy(&self) -> bool {
        const BUSY: [&str; 6] = [
            "ProvisionedThroughputExceededException",
            "ThrottlingException",
            "RequestLimitExceeded",
            "TransactionInProgressException",
            "ProvisionedThroughputExceeded",
            "ThrottlingError",
        ];
        BUSY.contains(&self.kind.as_str()) || self.reasons().any(|reason| BUSY.contains(&reason))
    }

    /// For each part of a transaction why it was not done.
    fn reasons(&self) -> impl Iterator<Item = &str> {
        let reasons = self.whole["CancellationReasons"].as_array().into_iter().flatten();
        reasons.map(|reason| reason["Code"].as_str().unwrap_or("None"))
    }
}

fn no(answer: &Answer) -> Option<No> {
    if answer.status.is_success() {
        return None;
    }
    let whole: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
    let kind = whole["__type"].as_str().unwrap_or_default();
    let kind = kind.rsplit_once('#').map_or(kind, |(_, kind)| kind);
    let kind = if kind.is_empty() { answer.status.to_string() } else { kind.to_owned() };
    Some(No { kind, whole })
}

/// Never twice the same, so that a key that was removed does not get an old one back.
fn random() -> Result<u64> {
    getrandom::u64().map(|random| random >> 1).map_err(PluginError::internal)
}

fn place(key: &str) -> Result<Value> {
    let parts = key.rsplit_once('/').filter(|(group, name)| !group.is_empty() && !name.is_empty());
    let (group, name) = parts.ok_or_else(|| PluginError::invalid(format!("the key {key} has no group")))?;
    Ok(json!({ "group": { "S": group }, "name": { "S": name } }))
}

/// DynamoDB removes what is too old within some days, and until then it is still read.
fn is_there(item: &Value) -> bool {
    let expires = item["expires"]["N"].as_str().and_then(|expires| expires.parse::<u64>().ok());
    expires.is_none_or(|expires| expires > now())
}

fn entry(item: &Value) -> Result<Entry> {
    let odd = || PluginError::internal("the table has an entry that is not one of EveryTest");
    let text = |name: &str| item[name]["S"].as_str().ok_or_else(odd);
    Ok(Entry {
        key: format!("{}/{}", text("group")?, text("name")?),
        value: serde_json::from_str(text("value")?).map_err(|_| odd())?,
        version: item["version"]["N"].as_str().and_then(|version| version.parse().ok()).ok_or_else(odd)?,
    })
}
