//! The test's side of `values.js`: values on their way to a page and back.

use std::rc::Rc;

use everytest_protocol::Json;
use serde_json::{Map, Value as JsonValue, json};

use super::{
    bigint::Big,
    builtins, date,
    handles::JsHandle,
    value::{Fields, Flow, Stop, Value},
    web::{self, Address, Bytes},
};
use everytest_language::SYMBOL;

pub fn pack(value: &Value) -> JsonValue {
    pack_with(value, &mut Vec::new())
}

/// Like [`pack`], and collects the handles in it, which the page gets as they are.
pub fn pack_with(value: &Value, handles: &mut Vec<Rc<JsHandle>>) -> JsonValue {
    if let Some(handle) = value.as_host::<JsHandle>() {
        if handle.object.is_none() {
            return pack(&handle.value);
        }
        handles.push(handle);
        return json!({ "$": "handle", "index": handles.len() - 1 });
    }
    match value {
        Value::Null | Value::Bool(_) | Value::Text(_) => value.to_json().unwrap_or_default(),
        Value::Number(number) if number.is_finite() && !(*number == 0.0 && number.is_sign_negative()) => {
            value.to_json().unwrap_or_default()
        }
        Value::Number(number) => {
            json!({ "$": "number", "value": if *number == 0.0 { "-0".to_owned() } else { value.to_text() } })
        }
        Value::Regex(regex) => json!({ "$": "regexp", "source": &*regex.source, "flags": &*regex.flags }),
        Value::Error(error) => json!({ "$": "error", "name": &*error.name, "message": error.message, "stack": value.to_text() }),
        Value::List(items) => {
            json!({ "$": "array", "id": 0, "items": items.borrow().iter().map(|item| pack_with(item, handles)).collect::<Vec<_>>() })
        }
        Value::Object(object) => {
            let fields = object.fields.borrow();
            let named = fields.iter().filter(|(name, _)| !name.starts_with(SYMBOL));
            let entries: Vec<_> = named.map(|(name, value)| json!([&**name, pack_with(value, handles)])).collect();
            json!({ "$": "object", "id": 0, "entries": entries })
        }
        Value::Host(_) if let Some(time) = date::time_of(value) => json!({ "$": "date", "value": time }),
        Value::Host(_) if value.as_host::<Address>().is_some() => json!({ "$": "url", "value": value.to_text() }),
        Value::Host(_) if value.as_host::<Big>().is_some() => json!({ "$": "bigint", "value": value.to_text() }),
        Value::Host(_) if let Some(bytes) = value.as_host::<Bytes>() => {
            json!({ "$": "typed", "kind": "Uint8Array", "items": *bytes.content() })
        }
        // The page gets an empty object for these from Playwright, too.
        Value::Host(host) if matches!(host.kind(), "Map" | "Set") => json!({ "$": "object", "id": 0, "entries": [] }),
        Value::Host(host) => {
            // Node may know what to make of it, so the file goes there.
            let _ = Stop::gap(format_args!("giving the page a {}", host.kind()));
            json!({ "$": "undefined" })
        }
        _ => json!({ "$": "undefined" }),
    }
}

pub fn unpack(packed: Option<&Json>) -> Value {
    // A reply without a value stands for `null`; `undefined` says so.
    let Some(packed) = packed else { return Value::Null };
    let packed = serde_json::from_str::<JsonValue>(packed.get()).unwrap_or_default();
    visit(&packed, &mut Vec::new(), &|_| Ok(Value::Undefined)).unwrap_or_default()
}

/// A number that JSON cannot say.
pub fn number(text: &str) -> Value {
    match text {
        "-0" => (-0.0).into(),
        "Infinity" => f64::INFINITY.into(),
        "-Infinity" => f64::NEG_INFINITY.into(),
        _ => f64::NAN.into(),
    }
}

/// `seen` are lists and objects in the order they came, for those that appear again.
/// `foreign` reads what only the sender knows of.
pub fn visit(packed: &JsonValue, seen: &mut Vec<Value>, foreign: &dyn Fn(&Map<String, JsonValue>) -> Flow<Value>) -> Flow<Value> {
    let JsonValue::Object(fields) = packed else { return Ok(Value::from_json(packed)) };
    let text = |name: &str| fields.get(name).and_then(JsonValue::as_str).unwrap_or_default();
    let list = |name: &str| fields.get(name).and_then(JsonValue::as_array).map(Vec::as_slice).unwrap_or_default();
    Ok(match text("$") {
        "number" => number(text("value")),
        "ref" | "shared" | "callback" => foreign(fields)?,
        "bigint" => Big::read(text("value"))?,
        "seen" => {
            let id = fields.get("id").and_then(JsonValue::as_u64).and_then(|id| usize::try_from(id).ok());
            id.and_then(|id| seen.get(id).cloned()).unwrap_or_default()
        }
        "date" => date::date(fields.get("value").and_then(JsonValue::as_f64).unwrap_or(f64::NAN)),
        "regexp" => builtins::regex(text("source").into(), text("flags").into())?,
        "url" => Address::value(Address::parse(&text("value").into(), &Value::Undefined)?),
        "bytes" if fields.contains_key("id") => foreign(fields)?,
        "bytes" => Bytes::value(web::from_base64(text("value"))),
        "typed" => Value::list(list("items").iter().map(|item| visit(item, seen, foreign)).collect::<Flow<Vec<_>>>()?),
        "array" => {
            let value = Value::list([]);
            seen.push(value.clone());
            for item in list("items") {
                let item = visit(item, seen, foreign)?;
                if let Value::List(items) = &value {
                    items.borrow_mut().push(item);
                }
            }
            value
        }
        "object" => {
            let value = Value::object(Fields::default());
            seen.push(value.clone());
            for entry in list("entries") {
                let name = entry.get(0).and_then(JsonValue::as_str).unwrap_or_default();
                let part = visit(entry.get(1).unwrap_or(&JsonValue::Null), seen, foreign)?;
                if let Value::Object(object) = &value {
                    object.fields.borrow_mut().insert(name.into(), part);
                }
            }
            value
        }
        "error" => builtins::error(text("name"), text("message")),
        _ => Value::Undefined,
    })
}
