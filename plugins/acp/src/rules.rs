//! What an agent may do that asks.

use std::path::{Component, Path};

use serde_json::{Value, json};

/// The answer to `session/request_permission` of an agent that works in `folder`. It is allowed once at most, as agents keep
/// what is allowed for ever in the settings of the person whose computer this is.
pub fn answer(folder: &Path, asked: &Value) -> Value {
    let option = |kind: &str| {
        let options = asked["options"].as_array()?;
        options.iter().find(|option| option["kind"] == kind)?["optionId"].as_str()
    };
    let chosen = if may(folder, &asked["toolCall"]) { option("allow_once") } else { None };
    match chosen.or_else(|| option("reject_once")) {
        Some(id) => json!({ "outcome": { "outcome": "selected", "optionId": id } }),
        None => json!({ "outcome": { "outcome": "cancelled" } }),
    }
}

/// Whether it may do `call`: change its own mode never, and files only in `folder`.
fn may(folder: &Path, call: &Value) -> bool {
    let kind = call["kind"].as_str().unwrap_or_default();
    if kind == "switch_mode" {
        return false;
    }
    let paths = |list: &str| call[list].as_array().into_iter().flatten().filter_map(|item| item["path"].as_str());
    matches!(kind, "read" | "search" | "fetch" | "think")
        || paths("locations").chain(paths("content")).all(|path| is_inside(folder, Path::new(path)))
}

/// Whether `path` is in `folder` once all links are followed, be it there or not.
fn is_inside(folder: &Path, path: &Path) -> bool {
    let Ok(folder) = folder.canonicalize() else { return false };
    let path = folder.join(path);
    let Some(there) = path.ancestors().find(|path| path.symlink_metadata().is_ok()) else { return false };
    // A link to nothing is there, and leads who knows where.
    let Ok(real) = there.canonicalize() else { return false };
    let is_plain = |rest: &Path| rest.components().all(|part| matches!(part, Component::Normal(_)));
    real.starts_with(&folder) && path.strip_prefix(there).is_ok_and(is_plain)
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::*;

    fn asked(kind: &str, path: &str, options: &[&str]) -> Value {
        let options: Vec<_> = options.iter().map(|kind| json!({ "kind": kind, "name": kind, "optionId": kind })).collect();
        json!({ "toolCall": { "toolCallId": "1", "kind": kind, "locations": [{ "path": path }] }, "options": options })
    }

    #[test]
    fn allows_once_and_only_in_the_folder() {
        let root = env::temp_dir().join(format!("everytest-acp-{}", process::id()));
        let folder = root.join("project");
        fs::create_dir_all(folder.join("tests")).unwrap();
        fs::write(root.join("secret"), "").unwrap();
        let all = &["allow_always", "allow_once", "reject_once"][..];
        let said = |asked: &Value| {
            let outcome = &answer(&folder, asked)["outcome"];
            outcome["optionId"].as_str().or(outcome["outcome"].as_str()).unwrap().to_owned()
        };
        let edit = |path: &str| said(&asked("edit", path, all));
        assert_eq!(edit("tests/a.spec.ts"), "allow_once");
        assert_eq!(edit("tests/new/b.spec.ts"), "allow_once");
        assert_eq!(edit(folder.join("tests/a.spec.ts").to_str().unwrap()), "allow_once");
        assert_eq!(edit("../secret"), "reject_once");
        assert_eq!(edit("tests/new/../../../secret"), "reject_once");
        assert_eq!(edit(root.join("secret").to_str().unwrap()), "reject_once");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, folder.join("out")).unwrap();
            std::os::unix::fs::symlink(root.join("nothing"), folder.join("gone")).unwrap();
            assert_eq!(edit("out/secret"), "reject_once");
            assert_eq!(edit("gone"), "reject_once");
        }
        // One that does not say what it does is held to where it does it.
        assert_eq!(said(&asked("", "../secret", all)), "reject_once");
        assert_eq!(said(&asked("read", "../secret", all)), "allow_once");
        assert_eq!(said(&asked("switch_mode", "a", all)), "reject_once");
        assert_eq!(said(&asked("edit", "a", &["allow_always", "reject_once"])), "reject_once");
        assert_eq!(said(&asked("edit", "a", &["allow_always"])), "cancelled");
        let mut diff = asked("edit", "a", all);
        diff["toolCall"]["content"] = json!([{ "type": "diff", "path": "../secret", "newText": "" }]);
        assert_eq!(said(&diff), "reject_once");
        fs::remove_dir_all(root).unwrap();
    }
}
