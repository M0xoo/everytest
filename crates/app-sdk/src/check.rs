//! What tests expect of a screen.

use everytest_plugin_sdk::{Pattern, PluginError, Result, Usage};
use serde_json::Value;

use crate::{
    nothing,
    screen::{Element, Screen, find},
};

pub struct Seen {
    pub pass: bool,
    pub expected: String,
    pub received: String,
}

type Check<'a> = Box<dyn Fn(&Screen) -> Result<Seen> + Send + Sync + 'a>;

pub fn matcher<'a>(name: &str, usage: &'a Usage) -> Result<Check<'a>> {
    let wanted = usage.args.first().unwrap_or(&Value::Null);
    let shown =
        || wanted.get("regex").map_or_else(|| wanted.to_string(), |source| format!("/{}/", source.as_str().unwrap_or_default()));
    let is = |expected: &'static str, test: fn(&Element) -> bool| -> Check<'a> {
        Box::new(move |screen| {
            let found = find(screen, &usage.target)?.first().copied();
            Ok(Seen {
                pass: found.is_some_and(|element| test(&screen.elements[element])),
                expected: expected.to_owned(),
                received: found.map_or_else(nothing, |element| screen.describe(element)),
            })
        })
    };
    Ok(match name {
        "toBeEnabled" => is("enabled", |element| element.is_enabled),
        "toBeDisabled" => is("disabled", |element| !element.is_enabled),
        "toBeChecked" => is("checked", |element| element.is_checked == Some(true)),
        "toBeSelected" => is("selected", |element| element.is_selected),
        "toBeFocused" => is("focused", |element| element.is_focused),
        "toBeVisible" | "toBeHidden" => {
            let is_wanted = name == "toBeVisible";
            Box::new(move |screen| {
                let found = find(screen, &usage.target)?;
                let visible = found.iter().find(|element| screen.elements[**element].is_visible);
                Ok(Seen {
                    pass: visible.is_some() == is_wanted,
                    expected: if is_wanted { "visible" } else { "hidden" }.to_owned(),
                    received: visible.or(found.first()).map_or_else(nothing, |element| screen.describe(*element)),
                })
            })
        }
        "toHaveCount" => Box::new(move |screen| {
            let count = find(screen, &usage.target)?.len();
            Ok(Seen { pass: wanted.as_f64() == Some(count as f64), expected: shown(), received: count.to_string() })
        }),
        "toHaveText" | "toContainText" | "toHaveValue" => {
            let pattern = Pattern::parse(wanted, true)?;
            let (is_part, is_value) = (name == "toContainText", name == "toHaveValue");
            Box::new(move |screen| {
                let text = |element: &usize| {
                    if is_value { screen.elements[*element].text.clone() } else { screen.text_of(*element) }
                };
                let received = find(screen, &usage.target)?.first().map(text);
                let fits = |text: &String| if is_part { pattern.is_in(text) } else { pattern.is_all_of(text) };
                Ok(Seen {
                    pass: received.as_ref().is_some_and(fits),
                    expected: shown(),
                    received: received.map_or_else(nothing, |text| format!("{text:?}")),
                })
            })
        }
        other => return Err(PluginError::unsupported(other)),
    })
}
