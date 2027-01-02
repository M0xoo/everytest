//! Makes `openapi.json`, which tells programs what the key of a project opens, and sees that it is as the code is.
//!
//! What is in there is a promise. The rest of the API is for the pages and the command of the same version.

use std::{collections::BTreeSet, env, fs};

use schemars::{JsonSchema, SchemaGenerator, generate::SchemaSettings};
use serde_json::{Map, Value, json};

use crate::api::{KeyFor, OPENAPI, Refusal, Run, Runs, Tests};

const HTTP: &str = include_str!("http.rs");
const TEXT: &str = "text/plain";

struct Maker(SchemaGenerator);

impl Maker {
    fn json<T: JsonSchema>(&mut self) -> Value {
        json!({ "application/json": { "schema": self.0.subschema_for::<T>() } })
    }

    fn api(mut self) -> Value {
        let number = |name: &str, about: &str, rest: Value| parameter("query", name, about, "integer", rest);
        let text = |name: &str, about: &str| parameter("query", name, about, "string", json!({}));
        let (key, runs, tests, run) = (self.json::<KeyFor>(), self.json::<Runs>(), self.json::<Tests>(), self.json::<Run>());
        let refusal = self.json::<Refusal>();
        let paths = json!({
            "/v1/key": {
                "get": operation("readKey", "What the key is for, and until when", &[], vec![], &key),
            },
            "/v1/accounts/{account}/runs": {
                "get": operation("listRuns", "The runs of the project, the newest first", &["account"], vec![
                    number("before", "Only runs that began before this: `next` of the answer before.", json!({ "minimum": 0 })),
                    number("limit", "How many.", json!({ "minimum": 1, "maximum": 100, "default": 20 })),
                    text("project", "Only those of this project. A key has one only."),
                ], &runs),
            },
            "/v1/accounts/{account}/tests": {
                "get": operation("listTests", "How each test went in the last finished runs", &["account"], vec![
                    text("project", "Only those of this project. A key has one only."),
                    text("branch", "Only runs of this branch."),
                    text("test", "Only the test with this id."),
                    number("runs", "How many runs.", json!({ "minimum": 1, "maximum": 50, "default": 50 })),
                ], &tests),
            },
            "/v1/runs/{run}": { "get": operation("readRun", "One run", &["run"], vec![], &run) },
            "/v1/runs/{run}/text": {
                "get": operation("explainRun", "What failed in a run and why, as text for people and agents", &["run"], vec![],
                    &json!({ TEXT: { "schema": { "type": "string" } } })),
            },
            "/v1/runs/{run}/events": {
                "get": operation("followRun", "What happened in a run, one JSON object in each line. It goes on until the run is over",
                    &["run"], vec![number("from", "How many lines are known already.", json!({ "minimum": 0, "default": 0 }))],
                    &json!({ "application/x-ndjson": { "schema": { "type": "string" } } })),
            },
            "/v1/runs/{run}/pictures/{picture}": {
                "get": operation("readPicture", "A picture that the events of a run name", &["run", "picture"], vec![],
                    &json!({ "image/png": {}, "image/jpeg": {} })),
            },
            "/v1/runs/{run}/stop": {
                "post": operation("stopRun", "Stops a run. A key that only reads cannot", &["run"], vec![],
                    &json!({ "application/json": { "schema": { "type": "null" } } })),
            },
        });
        let header = |about: &str| json!({ "description": about, "schema": { "type": "integer" } });
        json!({
            "openapi": "3.1.0",
            "info": {
                "title": "EveryTest server",
                "version": "1",
                "description": "What a program can read with the key of a project.",
            },
            "security": [{ "key": [] }],
            "paths": paths,
            "components": {
                "securitySchemes": { "key": { "type": "http", "scheme": "bearer", "description": "The key of a project." } },
                "headers": {
                    "RateLimit-Limit": header("How often the key can read in a minute."),
                    "RateLimit-Remaining": header("How often it still can in this minute."),
                    "RateLimit-Reset": header("In how many seconds the next minute begins."),
                    "Retry-After": header("In how many seconds to ask again."),
                },
                "responses": {
                    "TooOften": {
                        "description": "The key has read too often in this minute.",
                        "headers": headers(&["RateLimit-Limit", "RateLimit-Remaining", "RateLimit-Reset", "Retry-After"]),
                        "content": refusal,
                    },
                    "Refused": { "description": "It did not work, and the answer says why.", "content": refusal },
                },
                "schemas": self.0.take_definitions(true),
            },
        })
    }
}

fn parameter(place: &str, name: &str, about: &str, kind: &str, rest: Value) -> Value {
    let mut schema = rest;
    schema["type"] = kind.into();
    json!({ "name": name, "in": place, "required": place == "path", "description": about, "schema": schema })
}

fn headers(names: &[&str]) -> Map<String, Value> {
    names.iter().map(|name| ((*name).to_owned(), json!({ "$ref": format!("#/components/headers/{name}") }))).collect()
}

fn operation(id: &str, about: &str, named: &[&str], asked: Vec<Value>, answer: &Value) -> Value {
    let parameters = named.iter().map(|name| {
        let about = match *name {
            "account" => "Whose project it is, such as `acme`.",
            "run" => "The id of the run, such as `r_…`.",
            _ => "Its name.",
        };
        parameter("path", name, about, "string", json!({}))
    });
    let mut answers = json!({
        "200": { "description": about, "content": answer },
        "default": { "$ref": "#/components/responses/Refused" },
    });
    if id != "stopRun" {
        answers["200"]["headers"] = headers(&["RateLimit-Limit", "RateLimit-Remaining", "RateLimit-Reset"]).into();
        answers["429"] = json!({ "$ref": "#/components/responses/TooOften" });
    }
    json!({ "operationId": id, "summary": about, "parameters": parameters.chain(asked).collect::<Vec<_>>(), "responses": answers })
}

/// Says for programs what is said for whoever works on the server.
fn plain(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            if fields.get("description").and_then(Value::as_str).is_some_and(|about| about.starts_with("`GET ")) {
                fields.remove("description");
            }
            fields.values_mut().for_each(plain);
        }
        Value::Array(values) => values.iter_mut().for_each(plain),
        _ => {}
    }
}

fn made() -> Value {
    let settings = SchemaSettings::draft2020_12().for_serialize().with(|settings| {
        settings.definitions_path = "/components/schemas".into();
        settings.meta_schema = None;
    });
    let mut api = Maker(settings.into_generator()).api();
    plain(&mut api);
    api
}

#[test]
fn the_file_is_as_the_code_is() {
    let made = made();
    if env::var_os("EVERYTEST_WRITE").is_some() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/openapi.json");
        fs::write(file, format!("{made:#}\n")).unwrap();
        return;
    }
    let there: Value = serde_json::from_str(include_str!("../openapi.json")).unwrap();
    assert!(!made.to_string().contains("[`"), "a program does not see the code that this names");
    assert!(there == made, "openapi.json is not as the code is: EVERYTEST_WRITE=1 cargo test -p everytest-server openapi");
}

/// Every address that `reading` knows, and no other.
#[test]
fn all_that_a_key_can_read_is_in_the_file() {
    let (_, reading) = HTTP.split_once("async fn reading(").unwrap();
    let (reading, _) = reading.split_once("\n}\n").unwrap();
    let known: BTreeSet<String> = reading
        .lines()
        .filter_map(|line| line.trim().strip_prefix('[')?.split_once("] =>"))
        .map(|(parts, _)| {
            let parts =
                parts.split(", ").map(|part| part.strip_prefix('"').and_then(|part| part.strip_suffix('"')).unwrap_or("{}"));
            format!("/v1/{}", parts.collect::<Vec<_>>().join("/"))
        })
        .chain(["/v1/key".into()])
        .collect();
    let made = made();
    let told: BTreeSet<String> = made["paths"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, methods)| methods.get("get").is_some())
        .map(|(path, _)| {
            path.split('/').map(|part| if part.starts_with('{') { "{}" } else { part }).collect::<Vec<_>>().join("/")
        })
        .collect();
    assert!(known.len() > 5, "{known:?}");
    assert_eq!(told, known);
    assert!(!told.contains(OPENAPI));
}
