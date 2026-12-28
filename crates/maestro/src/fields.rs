//! What each command can be told, so that a typo shows before anything runs.

const SELECTOR: &[&str] = &[
    "above",
    "below",
    "checked",
    "childOf",
    "containsChild",
    "containsDescendants",
    "css",
    "enabled",
    "focused",
    "height",
    "id",
    "index",
    "label",
    "leftOf",
    "optional",
    "point",
    "rightOf",
    "selected",
    "text",
    "tolerance",
    "traits",
    "width",
];

const TAP: &[&str] = &["delay", "repeat", "retryTapIfNoChange", "waitToSettleTimeoutMs", "waitUntilVisible"];

/// The fields that have a selector in them.
const SELECTING: &[&str] =
    &["above", "below", "childOf", "containsChild", "containsDescendants", "cropOn", "element", "from", "leftOf", "rightOf"];

/// The values of `pressKey`, in lower case.
pub const KEYS: &[&str] = &[
    "back",
    "backspace",
    "enter",
    "escape",
    "home",
    "lock",
    "power",
    "remote button a",
    "remote button b",
    "remote dpad center",
    "remote dpad down",
    "remote dpad left",
    "remote dpad right",
    "remote dpad up",
    "remote media fast forward",
    "remote media next",
    "remote media play pause",
    "remote media previous",
    "remote media rewind",
    "remote media stop",
    "remote menu",
    "remote system navigation down",
    "remote system navigation up",
    "tab",
    "tv input",
    "tv input hdmi 1",
    "tv input hdmi 2",
    "tv input hdmi 3",
    "volume down",
    "volume up",
];

pub const ORIENTATIONS: &[&str] = &["landscapeleft", "landscaperight", "portrait", "upsidedown"];

/// The fields of a command that is not about an element.
fn own(command: &str) -> Option<&'static [&'static str]> {
    Some(match command {
        "addMedia" => &["files"],
        "assertScreenshot" => &["path", "thresholdPercentage", "cropOn"],
        "assertTrue" => &["condition"],
        "assertWithAI" => &["assertion"],
        "clearState" | "killApp" | "stopApp" => &["appId"],
        "eraseText" => &["charactersToErase"],
        "evalScript" => &["script"],
        "extendedWaitUntil" => &["visible", "notVisible", "timeout"],
        "extractTextWithAI" => &["query", "outputVariable"],
        "inputRandomNumber" | "inputRandomText" => &["length"],
        "inputText" | "setClipboard" => &["text"],
        "launchApp" => &["appId", "url", "clearState", "clearKeychain", "stopApp", "permissions", "arguments"],
        "openLink" => &["link", "browser", "autoVerify"],
        "pressKey" => &["key"],
        "repeat" => &["times", "while", "commands"],
        "retry" => &["maxRetries", "file", "commands", "env"],
        "runFlow" => &["file", "when", "env", "commands"],
        "runScript" => &["file", "env", "when"],
        "scrollUntilVisible" => {
            &["direction", "element", "timeout", "speed", "visibilityPercentage", "centerElement", "waitToSettleTimeoutMs"]
        }
        "setAirplaneMode" | "setDarkMode" => &["value"],
        "setLocation" => &["latitude", "longitude"],
        "setOrientation" => &["orientation"],
        "setPermissions" => &["appId", "url", "permissions"],
        "startRecording" => &["path"],
        "swipe" => &["direction", "start", "end", "from", "duration", "waitToSettleTimeoutMs"],
        "takeScreenshot" => &["path", "cropOn"],
        "travel" => &["points", "speed"],
        "waitForAnimationToEnd" => &["timeout"],
        "tapOn" | "doubleTapOn" | "longPressOn" | "assertVisible" | "assertNotVisible" | "copyTextFrom" => return None,
        _ => &[],
    })
}

pub fn has(command: &str, field: &str) -> bool {
    match own(command) {
        Some(fields) => fields.contains(&field) || matches!(field, "label" | "optional"),
        None => is_of_selector(field),
    }
}

/// Maestro reads selectors the same way everywhere, so that any of them can have what is only for taps.
pub fn is_of_selector(field: &str) -> bool {
    SELECTOR.contains(&field) || TAP.contains(&field)
}

pub fn is_selecting(field: &str) -> bool {
    SELECTING.contains(&field)
}
