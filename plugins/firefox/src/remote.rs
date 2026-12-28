//! What the browser says of values in a page, in the words of the engine.

use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Value, json};

/// The text of bytes that the browser tells about.
pub fn text(bytes: &Value) -> String {
    let value = bytes["value"].as_str().unwrap_or_default();
    if bytes["type"] == "base64" {
        return String::from_utf8_lossy(&BASE64_STANDARD.decode(value).unwrap_or_default()).into_owned();
    }
    value.to_owned()
}

/// Something a page wrote into its console.
pub fn describe(value: &Value) -> Value {
    let inner = &value["value"];
    let kind = value["type"].as_str().unwrap_or_default();
    let members = || inner.as_array().into_iter().flatten();
    let preview = |properties: Vec<Value>| json!({ "properties": properties });
    match kind {
        "string" | "boolean" => json!({ "type": kind, "value": inner }),
        "number" if inner.is_string() => json!({ "type": kind, "unserializableValue": inner, "description": inner }),
        "number" => json!({ "type": kind, "value": inner, "description": inner.to_string() }),
        "bigint" => json!({ "type": kind, "unserializableValue": format!("{}n", plain(inner)) }),
        "undefined" => json!({ "type": kind }),
        "null" => json!({ "type": "object", "subtype": "null", "value": null }),
        "node" => json!({ "type": "object", "subtype": "node", "description": "node" }),
        "array" => {
            let properties =
                members().enumerate().map(|(index, member)| json!({ "name": index.to_string(), "value": brief(member) }));
            let preview = preview(properties.collect());
            json!({ "type": "object", "subtype": "array", "description": brief(value), "preview": preview })
        }
        "object" => {
            let properties = members().map(|member| json!({ "name": plain(&member[0]), "value": brief(&member[1]) }));
            json!({ "type": "object", "description": "Object", "preview": preview(properties.collect()) })
        }
        _ => json!({ "type": "object", "description": brief(value) }),
    }
}

/// A value inside of another.
fn brief(value: &Value) -> String {
    let inner = &value["value"];
    match value["type"].as_str().unwrap_or_default() {
        "string" | "number" | "boolean" | "bigint" | "date" => plain(inner),
        "array" => format!("Array({})", inner.as_array().map_or(0, Vec::len)),
        "regexp" => format!("/{}/{}", plain(&inner["pattern"]), inner["flags"].as_str().unwrap_or_default()),
        kind @ ("undefined" | "null" | "function") => kind.to_owned(),
        "" => String::new(),
        kind => kind[..1].to_uppercase() + &kind[1..],
    }
}

fn plain(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

/// A line of a stack, as pages elsewhere show it.
pub fn describe_call(call: &Value) -> String {
    let number = |name: &str| call[name].as_u64().unwrap_or_default() + 1;
    let place = format!("{}:{}:{}", plain(&call["url"]), number("lineNumber"), number("columnNumber"));
    match call["functionName"].as_str().filter(|name| !name.is_empty()) {
        Some(name) => format!("\n    at {name} ({place})"),
        None => format!("\n    at {place}"),
    }
}
