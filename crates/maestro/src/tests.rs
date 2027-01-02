use std::path::Path;

use everytest_language::Position;

use super::*;

fn written(source: &str) -> String {
    write::flow(&yaml::read(source).unwrap(), "flow", Path::new(""), &[]).unwrap_or_else(|error| panic!("{}", error.message)).text
}

fn problem(source: &str) -> (Position, String) {
    let error = flow(source, Path::new("flow.yaml"), |_| false).err().unwrap();
    (error.at, error.message)
}

#[test]
fn takes_texts_apart() {
    let shown = |text: &str| text::expression(text);
    assert_eq!(shown("plain"), r#""plain""#);
    assert_eq!(shown("a ${x + 1} b"), "`a ${(x + 1)} b`");
    assert_eq!(shown("${ {a: 1}.a }"), "`${({a: 1}.a)}`");
    assert_eq!(shown(r"\${not}"), r#""${not}""#);
    assert_eq!(shown("${}"), "``");
    assert_eq!(shown("costs ${5"), r#""costs ${5""#);
    // The last brace before the next `$` ends it, as in Maestro.
    assert_eq!(shown("${a} {b}"), "`${(a} {b)}`");
    assert_eq!(shown("`${a}`${b;}"), r"`\`${(a)}\`${(b)}`");
}

#[test]
fn writes_commands() {
    let text = written("appId: org.app\n---\n- launchApp\n- tapOn: Save\n- tapOn: { id: a, index: 0 }\n- assertVisible: 1.0\n");
    assert!(text.contains(r#"await $flow.do("launchApp", () => (undefined));"#), "{text}");
    assert!(text.contains(r#"await $flow.do("tapOn", () => ("Save"));"#), "{text}");
    assert!(text.contains(r#"await $flow.do("tapOn", () => ({ "id": "a", "index": "0" }));"#), "{text}");
    assert!(text.contains(r#"await $flow.do("assertVisible", () => ("1.0"));"#), "{text}");
}

#[test]
fn keeps_what_an_agent_reads() {
    let text = written(
        "appId: a\n---\n- extractTextWithAI: the total\n- extractTextWithAI: { query: a name, outputVariable: my-name }\n",
    );
    assert!(text.contains(r#"() => ("the total"), ($text) => { $env0["aiOutput"] = $text; aiOutput = $text; });"#), "{text}");
    assert!(text.contains(r#", ($text) => { $env0["my-name"] = $text; });"#), "{text}");
    let source = "appId: a\n---\n- extractTextWithAI: the total\n";
    let translated = flow(source, Path::new("flow.yaml"), |_| false).unwrap_or_else(|error| panic!("{}", error.message));
    assert!(translated.globals.iter().all(|(name, _)| &**name != "aiOutput"));
}

#[test]
fn keeps_the_kinds_of_launch_arguments() {
    let text = written("appId: a\n---\n- launchApp:\n    arguments: { on: true, name: x, size: 3, quoted: '3' }\n");
    assert!(text.contains(r#""arguments": { "on": true, "name": "x", "size": 3, "quoted": "3" }"#), "{text}");
}

#[test]
fn gives_every_line_its_place() {
    let source = "appId: a\n---\n- back\n\n- evalScript: |\n    ${output.a = 1;\n    output.b = 2}\n- scroll\n";
    let out = write::flow(&yaml::read(source).unwrap(), "flow", Path::new(""), &[]).unwrap();
    let place = |part: &str| {
        let line = out.text.lines().position(|line| line.contains(part)).unwrap();
        out.origins[line].line
    };
    assert_eq!((place("\"back\""), place("output.b"), place("\"scroll\"")), (3, 5, 8));
    assert_eq!(out.text.lines().count(), out.origins.len());
}

#[test]
fn finds_variables_that_nobody_declares() {
    let source = "appId: ${APP}\nenv:\n  NAME: ${NAME || 'x'}\n---\n- inputText: ${NAME + OTHER + output.x}\n";
    let translated = flow(source, Path::new("flow.yaml"), |_| false).unwrap_or_else(|error| panic!("{}", error.message));
    assert!(translated.globals.is_empty(), "{:?}", translated.globals);
    let script = script("output.a = NAME;", Path::new("a.js"), |_| false).unwrap_or_else(|error| panic!("{}", error.message));
    assert!(script.globals.is_empty(), "{:?}", script.globals);
}

#[test]
fn says_what_is_wrong_and_where() {
    assert_eq!(
        problem("appId: a\n---\n- tapOnn: x\n"),
        (Position { line: 3, column: 3 }, "Maestro has no command `tapOnn`".into())
    );
    assert_eq!(problem("appId: a\n---\n- tapOn:\n    below:\n      txt: x\n").0, Position { line: 5, column: 7 });
    assert_eq!(problem("appId: a\n---\n- pressKey: Nothing\n").1, "unknown key `Nothing`");
    assert_eq!(
        problem("appId: a\n---\n- back\n- runFlow: nowhere.yaml\n"),
        (Position { line: 4, column: 3 }, "there is no file nowhere.yaml".into())
    );
    assert_eq!(problem("tags: [a]\n---\n- back\n").0.line, 1);
    assert_eq!(problem("appId: a\n---\n- runFlow:\n    env: { A: b }\n").0.line, 3);
    assert_eq!(problem("appId: a\n---\n- back\n- tapOn: ${a b}\n").0.line, 4);
}

#[test]
fn knows_flows_for_the_web() {
    let is_web = |config: &str| written(&format!("{config}\n---\n- back\n")).contains("$platformFor(true)");
    assert!(is_web("url: https://example.com"));
    assert!(is_web("appId: http://127.0.0.1:7357/page.html"));
    assert!(!is_web("appId: org.app"));
}

#[test]
fn finds_missing_media() {
    assert_eq!(
        problem("appId: a\n---\n- addMedia:\n    - nowhere.png\n"),
        (Position { line: 4, column: 7 }, "there is no file nowhere.png".into())
    );
    assert_eq!(problem("appId: a\n---\n- addMedia\n").1, "addMedia needs a list of files");
}
