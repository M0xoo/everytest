//! What is particular to Android: its tree, its names for things, and what Appium's UiAutomator2 driver adds to WebDriver.

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};
use tokio::time::sleep;

use crate::{
    failure::{Failure, Kind, Result},
    pointers::{Gesture, Way, across},
    predicate,
    session::{ELEMENT, LAST, Session, text},
    tree::{Area, Node, Tree, tag},
    ui_selector::{self, Goal},
    xpath,
};

const ENTER: i64 = 66;
const BACK: i64 = 4;
const HOME: i64 = 3;

/// The screen at one moment.
pub struct Seen {
    pub changes: u64,
    /// Whether nothing had changed for a while.
    pub is_quiet: bool,
    /// All windows, the active one first, with what cannot be seen as well.
    pub whole: Tree,
    /// Whether an element and all around it can be seen.
    is_shown: Vec<bool>,
    display: Area,
    rotation: u64,
    all_windows: bool,
    with_hidden: bool,
    only_important: bool,
}

/// The attributes that are there for every element, and the letter that stands for them.
const FLAGS: &[(&str, char)] = &[
    ("checkable", 'k'),
    ("checked", 'K'),
    ("clickable", 'c'),
    ("enabled", 'e'),
    ("focusable", 'F'),
    ("focused", 'f'),
    ("long-clickable", 'l'),
    ("password", 'p'),
    ("scrollable", 'r'),
    ("selected", 's'),
];

/// The attributes that the helper tells by their names, and what else they are called.
const MORE: &[(&str, &str)] = &[
    ("a11y-focused", "accessibilityFocused"),
    ("container-title", "containerTitle"),
    ("content-invalid", "contentInvalid"),
    ("context-clickable", "contextClickable"),
    ("dismissable", "dismissable"),
    ("drawing-order", "drawingOrder"),
    ("input-type", "inputType"),
    ("is-collection", "isCollection"),
    ("is-collection-item", "isCollectionItem"),
    ("live-region", "liveRegion"),
    ("max-text-length", "maxTextLength"),
    ("multiline", "multiLine"),
    ("screen-reader-focusable", "screenReaderFocusable"),
    ("selection-end", "selectionEnd"),
    ("selection-start", "selectionStart"),
    ("text-entry-key", "textEntryKey"),
    ("text-has-clickable-span", "textHasClickableSpan"),
    ("tooltip-text", "tooltipText"),
];

fn add(told: &Value, place: (usize, usize), clip: Area, nodes: &mut Vec<Node>) {
    let (parent, position) = place;
    let index = nodes.len();
    let is = |flag: char| told["is"].as_str().is_some_and(|flags| flags.contains(flag));
    let is_told = |is: bool| if is { "true" } else { "false" }.to_owned();
    let class = told["class"].as_str().unwrap_or("android.view.View");
    let area = Area::read(&told["box"]);
    let shown = area.within(&clip);
    let mut attributes = vec![
        ("index", position.to_string()),
        ("package", told["package"].as_str().unwrap_or_default().to_owned()),
        ("class", class.to_owned()),
        ("text", told["more"]["range"].as_str().or(told["text"].as_str()).unwrap_or_default().to_owned()),
    ];
    let mut say = |name: &'static str, from: &str| {
        if let Some(value) = told[from].as_str() {
            attributes.push((name, value.to_owned()));
        }
    };
    say("content-desc", "label");
    say("resource-id", "id");
    say("hint", "hint");
    say("error", "error");
    say("pane-title", "pane");
    // What cannot be checked or have the focus never is, whatever the app says.
    let holds = |flag: char| is(flag) && (flag != 'K' || is('k')) && (flag != 'f' || is('F'));
    attributes.extend(FLAGS.iter().map(|(name, flag)| (*name, is_told(holds(*flag)))));
    attributes.push(("bounds", format!("[{},{}][{},{}]", shown.left, shown.top, shown.right, shown.bottom)));
    attributes.push(("displayed", is_told(is('v'))));
    attributes.push(("a11y-important", is_told(is('i'))));
    attributes.push(("showing-hint", is_told(is('h'))));
    attributes.push(("heading", is_told(is('H'))));
    let key = told["key"].as_str().unwrap_or_default();
    if let Some((window, _)) = key.split_once(':') {
        attributes.push(("window-id", window.to_owned()));
    }
    let more = MORE.iter().filter_map(|(name, _)| Some((*name, told["more"][*name].as_str()?.to_owned())));
    attributes.extend(more);
    nodes.push(Node {
        parent: Some(parent),
        name: tag(class),
        attributes,
        key: key.to_owned(),
        area,
        goes: (is('<'), is('>')),
        ..Node::default()
    });
    let clip = if is('r') { shown } else { clip };
    for (position, child) in told["children"].as_array().into_iter().flatten().enumerate() {
        add(child, (index, position), clip, nodes);
    }
    nodes[index].end = nodes.len();
}

impl Seen {
    pub fn new(told: &Value, settings: &Map<String, Value>) -> Self {
        let is_set = |name: &str| settings.get(name) == Some(&Value::Bool(true));
        let side = |index: usize| told["display"][index].as_f64().unwrap_or_default();
        let display = Area { left: 0.0, top: 0.0, right: side(0), bottom: side(1) };
        let rotation = told["display"][2].as_u64().unwrap_or_default();
        // The source tells the size without the bars of the system.
        let free = |index: usize| told["display"][index + 3].as_f64().unwrap_or(side(index)).to_string();
        let mut nodes = vec![Node {
            name: "hierarchy".to_owned(),
            attributes: vec![
                ("index", "0".to_owned()),
                ("class", "hierarchy".to_owned()),
                ("rotation", rotation.to_string()),
                ("width", free(0)),
                ("height", free(1)),
            ],
            area: display,
            ..Node::default()
        }];
        let mut windows: Vec<_> =
            told["windows"].as_array().into_iter().flatten().filter(|window| !window["root"].is_null()).collect();
        // The one that has the focus is the one that tests mean first.
        windows.sort_by_key(|window| window["active"] != true);
        for (index, window) in windows.into_iter().enumerate() {
            let area = Area::read(&window["root"]["box"]).within(&display);
            add(&window["root"], (0, index), area, &mut nodes);
        }
        nodes[0].end = nodes.len();
        let mut is_shown: Vec<bool> = Vec::with_capacity(nodes.len());
        for node in &nodes {
            is_shown.push(node.parent.is_none_or(|parent| is_shown[parent] && node.is("displayed")));
        }
        Self {
            changes: told["changes"].as_u64().unwrap_or_default(),
            is_quiet: told["quiet"] == true,
            whole: Tree { nodes },
            is_shown,
            display,
            rotation,
            all_windows: is_set("enableMultiWindows"),
            with_hidden: is_set("allowInvisibleElements"),
            only_important: is_set("ignoreUnimportantViews"),
        }
    }

    pub fn window(&self) -> Area {
        self.display
    }

    pub fn is_landscape(&self) -> bool {
        self.rotation % 2 == 1
    }

    /// What of an element is inside of what scrolls it and of its window.
    pub fn visible(&self, node: usize) -> Area {
        let around = self.whole.around(node).filter(|outer| self.whole.nodes[*outer].is("scrollable") || *outer == 0);
        let area = around.fold(self.whole.nodes[node].area, |area, outer| area.within(&self.whole.nodes[outer].area));
        if area.is_empty() { self.whole.nodes[node].area } else { area }
    }

    /// The tree that XPath and the page source are about: what can be seen in the active window, or in an element.
    fn told(&self, root: usize) -> Tree {
        let mut told = Tree::default();
        self.tell(root, None, &mut told);
        told
    }

    fn tell(&self, index: usize, parent: Option<usize>, told: &mut Tree) {
        let node = &self.whole.nodes[index];
        if !self.with_hidden && !self.is_shown[index] {
            return;
        }
        let is_left_out = self.only_important && parent.is_some() && !node.is("a11y-important");
        let inner = if is_left_out { parent } else { Some(told.nodes.len()) };
        if !is_left_out {
            told.nodes.push(Node { parent, ..node.clone() });
        }
        let first_window = usize::from(!self.all_windows);
        let children = self.whole.children(index).take(if index == 0 && first_window == 1 { 1 } else { usize::MAX });
        children.for_each(|child| self.tell(child, inner, told));
        if !is_left_out && let Some(inner) = inner {
            told.nodes[inner].end = told.nodes.len();
        }
    }

    pub fn source(&self) -> String {
        self.told(0).source(0)
    }

    fn matching(&self, around: Option<usize>, fits: impl Fn(&Node) -> bool) -> Vec<usize> {
        let nodes = &self.whole.nodes;
        // An element is among those that are looked for in it.
        let range = around.map_or(1..nodes.len(), |outer| outer..nodes[outer].end);
        range.filter(|index| self.is_shown[*index] && fits(&nodes[*index])).collect()
    }

    fn known_again(&self, told: &Tree, found: Vec<usize>) -> Vec<usize> {
        found
            .into_iter()
            .filter(|node| !told.nodes[*node].key.is_empty())
            .filter_map(|node| self.whole.by_key(&told.nodes[node].key))
            .collect()
    }

    /// The elements that a locator leads to.
    pub fn find(&self, using: &str, value: &str, around: Option<usize>, session: &Session) -> Result<Vec<usize>> {
        let is = |name: &'static str, wanted: String| self.matching(around, move |node| node.get(name) == Some(&*wanted));
        Ok(match using {
            "id" => {
                let is_complete =
                    value.contains(':') || session.settings.get("disableIdLocatorAutocompletion") == Some(&Value::Bool(true));
                let package = session.package.as_deref().filter(|_| !is_complete);
                is("resource-id", package.map_or_else(|| value.to_owned(), |package| format!("{package}:id/{value}")))
            }
            "accessibility id" => is("content-desc", value.to_owned()),
            "class name" => is("class", value.to_owned()),
            "xpath" => {
                let told = self.told(around.unwrap_or(0));
                let found = xpath::find(&told, value, None, session.settings.get("enforceXPath1") == Some(&Value::Bool(true)))?;
                self.known_again(&told, found)
            }
            "-android uiautomator" => {
                let told = self.told(around.unwrap_or(0));
                let mut found = Vec::new();
                for built in ui_selector::read(value)? {
                    let built = match ui_selector::scroll(&built)? {
                        Some(scroll) => match scroll.goal {
                            Goal::Seen(wanted) => wanted,
                            Goal::Moved { .. } => scroll.list.clone(),
                            Goal::Child { of, with } => {
                                let rows = ui_selector::find(&told, of, 0)?;
                                let has = |row: &usize| ui_selector::find(&told, &with, *row).map(|found| !found.is_empty());
                                for row in rows {
                                    if has(&row)? {
                                        found.push(row);
                                        break;
                                    }
                                }
                                continue;
                            }
                        },
                        None => built,
                    };
                    for node in ui_selector::find(&told, &built, 0)? {
                        if !found.contains(&node) {
                            found.push(node);
                        }
                    }
                }
                self.known_again(&told, found)
            }
            "-android predicate string" => {
                let predicate = predicate::read(value)?;
                let told = self.told(around.unwrap_or(0));
                let found = (1..told.nodes.len()).filter(|node| predicate.fits(&told.nodes[*node])).collect();
                self.known_again(&told, found)
            }
            "-android class chain" => {
                let told = self.told(0);
                let from = around.map_or(Some(0), |outer| told.by_key(&self.whole.nodes[outer].key));
                self.known_again(&told, from.map_or(Ok(Vec::new()), |from| predicate::follow(&told, value, from))?)
            }
            other => return Err(Failure::selector(format!("the locator strategy `{other}` is not supported for Android"))),
        })
    }
}

/// What someone wrote into a field, and not what it says while it is empty.
pub fn written(node: &Node) -> &str {
    if node.is("showing-hint") { "" } else { node.get("text").unwrap_or_default() }
}

/// What the source calls an attribute that also has other names.
pub fn known(name: &str) -> Option<&'static str> {
    const SAME: &[&str] = &[
        "text",
        "resource-id",
        "class",
        "package",
        "hint",
        "error",
        "bounds",
        "displayed",
        "a11y-important",
        "showing-hint",
        "heading",
        "pane-title",
        "content-desc",
        "window-id",
    ];
    Some(match name {
        "name" => "text",
        "contentDescription" => "content-desc",
        "resourceId" => "resource-id",
        "className" => "class",
        "longClickable" => "long-clickable",
        "importantForAccessibility" => "a11y-important",
        "errorText" => "error",
        "accessibilityFocused" => "a11y-focused",
        "paneTitle" => "pane-title",
        "showingHintText" => "showing-hint",
        "windowId" => "window-id",
        other => {
            let more = MORE.iter().find(|(name, alias)| *name == other || *alias == other).map(|(name, _)| *name);
            more.or_else(|| SAME.iter().copied().chain(FLAGS.iter().map(|(name, _)| *name)).find(|known| *known == other))?
        }
    })
}

pub fn attribute(seen: &Seen, node: usize, name: &str) -> Result<Value> {
    let node = &seen.whole.nodes[node];
    let known = known(name).ok_or_else(|| {
        Failure::new(Kind::UnknownCommand, format!("the attribute `{name}` is not known for elements of Android"))
    })?;
    // The source leaves these out where they say nothing. Appium says the others as a text, and tests compare with it.
    let nothing = match known {
        "is-collection" | "is-collection-item" => "false",
        _ => "null",
    };
    Ok(node.get(known).unwrap_or(nothing).into())
}

/// Whether a setting is known. Those that only say how long Appium waits for itself have nothing to change here.
pub fn setting(name: &str) -> Result<()> {
    const KNOWN: &[&str] = &[
        "actionAcknowledgmentTimeout",
        "allowInvisibleElements",
        "disableIdLocatorAutocompletion",
        "enableMultiWindows",
        "enforceXPath1",
        "ignoreUnimportantViews",
        "keyInjectionDelay",
        "scrollAcknowledgmentTimeout",
        "waitForIdleTimeout",
        "waitForSelectorTimeout",
    ];
    if KNOWN.contains(&name) {
        return Ok(());
    }
    Err(Failure::argument(format!("the setting `{name}` is not supported yet")))
}

/// The keys that WebDriver has no text for.
pub fn is_special(character: char) -> bool {
    ('\u{e000}'..='\u{e05d}').contains(&character) || character == '\n'
}

pub fn is_modifier(character: char) -> bool {
    matches!(character, '\u{e008}'..='\u{e00a}' | '\u{e03d}' | '\u{e050}'..='\u{e053}')
}

pub fn special(character: char) -> Result<Option<i64>> {
    Ok(Some(match character {
        '\u{e000}' => return Ok(None),
        '\n' | '\u{e006}' | '\u{e007}' => ENTER,
        '\u{e003}' => 67,
        '\u{e004}' => 61,
        '\u{e00c}' => 111,
        '\u{e00d}' => 62,
        '\u{e00e}' => 92,
        '\u{e00f}' => 93,
        '\u{e010}' => 123,
        '\u{e011}' => 122,
        '\u{e012}' => 21,
        '\u{e013}' => 19,
        '\u{e014}' => 22,
        '\u{e015}' => 20,
        '\u{e017}' => 112,
        other => {
            return Err(Failure::new(Kind::UnsupportedOperation, format!("there is no key for U+{:04X} yet", u32::from(other))));
        }
    }))
}

/// Refuses a parameter of a `mobile:` command that would be passed over in silence.
pub fn check(name: &str, arguments: &Value) -> Result<()> {
    const PLACE: &[&str] = &["elementId", ELEMENT, "x", "y"];
    const AREA: &[&str] = &["elementId", ELEMENT, "left", "top", "width", "height", "percent"];
    const APP: &[&str] = &["appId", "bundleId"];
    let more: (&[&str], &[&str]) = match name {
        "clickGesture" | "doubleClickGesture" => (PLACE, &[]),
        "longClickGesture" => (PLACE, &["duration"]),
        "dragGesture" => (PLACE, &["startX", "startY", "endX", "endY", "speed"]),
        "pinchOpenGesture" | "pinchCloseGesture" => (AREA, &[]),
        "swipeGesture" | "scrollGesture" | "flingGesture" => (AREA, &["direction", "speed"]),
        "activateApp" | "clearApp" | "isAppInstalled" | "queryAppState" => (APP, &[]),
        // How long to wait for it changes nothing about what is done.
        "terminateApp" | "removeApp" => (APP, &["timeout"]),
        "installApp" => (&["app", "appPath", "grantPermissions"], &["timeout"]),
        "backgroundApp" => (&["seconds"], &[]),
        "deepLink" => (&["url", "package"], &["waitForLaunch"]),
        "startActivity" => {
            (&["intent", "component", "appPackage", "appActivity"], &["stop", "wait", "action", "uri", "mimeType"])
        }
        "shell" => (&["command", "args", "includeStderr"], &["timeout"]),
        "pressKey" => (&["keycode", "metastate", "isLongPress"], &[]),
        "type" => (&["text"], &[]),
        "performEditorAction" => (&["action"], &[]),
        "injectEmulatorCameraImage" => (&["payload"], &[]),
        "setGeolocation" => (&["latitude", "longitude"], &[]),
        "setConnectivity" => (&["wifi", "data", "airplaneMode"], &[]),
        "getConnectivity" => (&["services"], &[]),
        "fingerprint" => (&["fingerprintId"], &[]),
        "replaceElementValue" => (&["elementId", ELEMENT, "text"], &[]),
        "listApps" => (&["user"], &[]),
        "scroll" => (&["strategy", "selector"], &["maxSwipes", "elementId", "direction", "fromStart"]),
        "pullFile" => (&["remotePath", "path"], &[]),
        "pushFile" => (&["remotePath", "path"], &["payload", "data"]),
        "setClipboard" => (&["content", "contentType", "label"], &[]),
        "getClipboard" => (&["contentType"], &[]),
        // Those without any, and those that are not there, which say so themselves.
        _ => return Ok(()),
    };
    // What is off is as good as not asked for, except where it turns something off.
    let is_asked = |value: &Value| !value.is_null() && (*value != Value::Bool(false) || name == "setConnectivity");
    let given = arguments.as_object().into_iter().flatten().filter(|(_, value)| is_asked(value));
    let other: Vec<_> = given.map(|(name, _)| &**name).filter(|name| !more.0.contains(name) && !more.1.contains(name)).collect();
    if other.is_empty() {
        return Ok(());
    }
    Err(Failure::argument(format!("`mobile: {name}` does not support {} yet", other.join(", "))))
}

/// Appium turns the device to the other side than Android itself.
fn turned(orientation: &str) -> String {
    let orientation = orientation.to_lowercase();
    if orientation == "landscape" { "landscape-right".to_owned() } else { orientation }
}

/// Gestures keep away from the edges of an element, where the system has its own.
fn inner(area: &Area) -> Area {
    let (width, height) = ((area.right - area.left) * 0.1, (area.bottom - area.top) * 0.1);
    Area { left: area.left + width, top: area.top + height, right: area.right - width, bottom: area.bottom - height }
}

fn only_text(arguments: &Value) -> Result<()> {
    match arguments["contentType"].as_str() {
        Some(kind) if !kind.eq_ignore_ascii_case("plaintext") => {
            Err(Failure::argument(format!("the clipboard of Android takes `plaintext` and not `{kind}`")))
        }
        _ => Ok(()),
    }
}

/// Makes one word of it for the shell on the device.
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn package_of(arguments: &Value) -> Result<&str> {
    let named = ["appId", "bundleId", "appPackage", "package"].iter().find_map(|name| arguments[*name].as_str());
    named.ok_or_else(|| Failure::argument("the `appId` of the app is missing"))
}

/// The networks in what `dumpsys connectivity` says.
fn networks(said: &str) -> Vec<Value> {
    // The numbers of Android's ConnectivityManager and TelephonyManager.
    const TYPES: [(&str, u32); 6] = [("MOBILE", 0), ("WIFI", 1), ("BLUETOOTH", 7), ("DUMMY", 8), ("ETHERNET", 9), ("VPN", 17)];
    const SUBTYPES: [(&str, u32); 12] = [
        ("GPRS", 1),
        ("EDGE", 2),
        ("UMTS", 3),
        ("HSDPA", 8),
        ("HSUPA", 9),
        ("HSPA", 10),
        ("LTE", 13),
        ("HSPA+", 15),
        ("GSM", 16),
        ("TD_SCDMA", 17),
        ("IWLAN", 18),
        ("NR", 20),
    ];
    let number = |of: &[(&str, u32)], name: &str| of.iter().find(|(known, _)| *known == name).map_or(0, |(_, number)| *number);
    let after = |text: &str, before: &str| text.split_once(before).map(|(_, rest)| rest.to_owned());
    let word = |text: &str, before: &str| Some(after(text, before)?.split_whitespace().next()?.to_owned());
    let network = |line: &str| {
        let info = after(line, " ni{")?;
        let (info, _) = info.split_once('}')?;
        let (kind, state) = info.split_once(' ')?;
        let (kind, subtype) = kind.trim_end_matches(']').split_once('[').unwrap_or((kind, ""));
        let (state, extra) = state.split_once(" extra: ").unwrap_or((state, ""));
        let state = state.split(['/', ' ']).next()?;
        let can = after(line, " nc{")?;
        let names = |before: &str, prefix: &str| {
            let names = word(&can, before).unwrap_or_default();
            // Applications are not told about this one.
            let names = names.split('&').filter(|name| !name.is_empty() && *name != "NOT_VCN_MANAGED");
            names.map(|name| format!("{prefix}{name}")).collect::<Vec<_>>().join(",")
        };
        let count = |before: &str| word(&can, before)?.trim_end_matches(|end: char| !end.is_ascii_digit()).parse::<i64>().ok();
        let is_connected = state == "CONNECTED";
        Some(json!({
            "type": number(&TYPES, kind), "typeName": kind, "subtype": number(&SUBTYPES, subtype), "subtypeName": subtype,
            "isConnected": is_connected, "detailedState": state, "state": state, "extraInfo": extra,
            "isAvailable": true, "isFailover": false, "isRoaming": !can.contains("NOT_ROAMING"),
            "capabilities": {
                "transportTypes": names("Transports: ", "TRANSPORT_"),
                "networkCapabilities": names("Capabilities: ", "NET_CAPABILITY_"),
                "linkUpstreamBandwidthKbps": count("LinkUpBandwidth>=").unwrap_or(0),
                "linkDownBandwidthKbps": count("LinkDnBandwidth>=").unwrap_or(0),
                "signalStrength": count("SignalStrength: ").unwrap_or(i32::MIN.into()),
                "SSID": null,
            },
        }))
    };
    said.lines().filter(|line| line.trim_start().starts_with("NetworkAgentInfo{")).filter_map(network).collect()
}

/// A number, also if it comes as a text.
fn number(arguments: &Value, name: &str) -> Option<f64> {
    arguments[name].as_f64().or_else(|| arguments[name].as_str()?.parse().ok())
}

fn needed(arguments: &Value, name: &str) -> Result<f64> {
    number(arguments, name).ok_or_else(|| Failure::argument(format!("`{name}` has to be a number")))
}

impl Session {
    pub async fn run(&self, command: &str) -> Result<(String, String, i64)> {
        let said = self.act("shell", command.into()).await?;
        let text = |name: &str| said[name].as_str().unwrap_or_default().to_owned();
        Ok((text("stdout"), text("stderr"), said["exitCode"].as_i64().unwrap_or_default()))
    }

    /// The output of a command that has to work.
    pub async fn shell(&self, command: &str) -> Result<String> {
        let (stdout, stderr, code) = self.run(command).await?;
        if code == 0 { Ok(stdout) } else { Err(Failure::unknown(format!("{}{}", stdout.trim(), stderr.trim()))) }
    }

    /// Starts an app the way the launcher does, or one of its activities.
    pub async fn start(&mut self, package: &str, activity: Option<&str>, more: &str) -> Result<()> {
        let component = match activity {
            Some(activity) if activity.contains('.') || activity.contains('/') => quoted(&format!("{package}/{activity}")),
            Some(activity) => quoted(&format!("{package}/.{activity}")),
            None => format!("\"$(cmd package resolve-activity --brief {} | tail -n 1)\"", quoted(package)),
        };
        let intent = "-a android.intent.action.MAIN -c android.intent.category.LAUNCHER -f 0x10200000";
        let (stdout, stderr, _) = self.run(&format!("am start -W {intent} -n {component} {more}")).await?;
        self.did();
        // On a slow device it is still on its way after the time that Android gives it.
        if stdout.contains("Status: ok") || stdout.contains("Status: timeout") {
            return Ok(());
        }
        Err(Failure::unknown(format!("the app {package} did not start: {}{}", stdout.trim(), stderr.trim())))
    }

    async fn is_installed(&self, package: &str) -> Result<bool> {
        Ok(self.run(&format!("pm path {}", quoted(package))).await?.2 == 0)
    }

    /// 0 is not installed, 1 not running, 3 in the background and 4 in front.
    async fn state_of(&self, package: &str) -> Result<u8> {
        if self.run(&format!("pidof {}", quoted(package))).await?.2 != 0 {
            return Ok(u8::from(self.is_installed(package).await?));
        }
        Ok(if self.front().await?.0 == package { 4 } else { 3 })
    }

    /// The package and the activity in front.
    async fn front(&self) -> Result<(String, String)> {
        let name = self.act("activity", Value::Null).await?;
        let (package, activity) = name.as_str().and_then(|name| name.split_once('/')).unwrap_or_default();
        Ok((package.to_owned(), activity.to_owned()))
    }

    pub async fn wait_for_activity(&self, package: &str, wanted: &str, limit: Duration) -> Result<()> {
        let end = Instant::now() + limit;
        let is_wanted = |activity: &str| {
            let full = if activity.starts_with('.') { format!("{package}{activity}") } else { activity.to_owned() };
            wanted.split(',').map(str::trim).any(|wanted| {
                let wanted = if wanted.starts_with('.') { format!("{package}{wanted}") } else { wanted.to_owned() };
                match wanted.split_once('*') {
                    Some((before, after)) => full.starts_with(before) && full.ends_with(after),
                    None => full == wanted || full.rsplit('.').next() == Some(&*wanted),
                }
            })
        };
        loop {
            let (_, activity) = self.front().await?;
            if is_wanted(&activity) {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(Failure::unknown(format!("the activity `{wanted}` did not start; `{activity}` is in front")));
            }
            sleep(Duration::from_millis(100)).await;
        }
    }

    /// Where web views can be reached that let themselves be debugged, and what clients of Appium call them.
    pub async fn web_sockets(&self) -> Result<Vec<(String, String)>> {
        const VIEW: &str = "webview_devtools_remote_";
        let listed = self.run("grep -oE '@[^ ]*_devtools_remote[^ ]*' /proc/net/unix | sort -u").await?.0;
        let mut found = Vec::new();
        for socket in listed.lines().filter_map(|line| line.trim().strip_prefix('@')) {
            let name = match socket.strip_prefix(VIEW).map(|process| process.parse::<u32>()) {
                Some(Ok(process)) => {
                    let name = self.run(&format!("ps -p {process} -o NAME=")).await?.0;
                    if name.trim().is_empty() {
                        continue;
                    }
                    format!("WEBVIEW_{}", name.trim())
                }
                _ if socket == "chrome_devtools_remote" => "CHROMIUM".to_owned(),
                _ => format!("WEBVIEW_{socket}"),
            };
            found.push((name, socket.to_owned()));
        }
        Ok(found)
    }

    pub async fn stop_app(&mut self, package: &str) -> Result<bool> {
        let is_running = self.run(&format!("pidof {}", quoted(package))).await?.2 == 0;
        self.shell(&format!("am force-stop {}", quoted(package))).await?;
        self.did();
        Ok(is_running)
    }

    pub async fn clear_app(&mut self, package: &str) -> Result<()> {
        let (stdout, stderr, _) = self.run(&format!("pm clear {}", quoted(package))).await?;
        if stdout.contains("Success") {
            return Ok(());
        }
        Err(Failure::unknown(format!("cannot clear {package}: {}{}", stdout.trim(), stderr.trim())))
    }

    pub async fn remove_app(&self, package: &str) -> Result<bool> {
        Ok(self.run(&format!("pm uninstall {}", quoted(package))).await?.0.contains("Success"))
    }

    async fn key(&mut self, code: i64, meta: i64) -> Result<()> {
        self.ask(json!({ "do": "key", "code": code, "meta": meta })).await?;
        self.did();
        Ok(())
    }

    /// Writes into a field without the keyboard, instead of what is there.
    pub async fn write(&mut self, id: &str, text: &str) -> Result<()> {
        // The app hears of both, as with Appium.
        self.enter(id, text, !text.is_empty()).await
    }

    async fn enter(&mut self, id: &str, text: &str, empties: bool) -> Result<()> {
        let (seen, node) = self.element(id).await?;
        let node = &seen.whole.nodes[node];
        // A line break only becomes part of the text; spelled out like this it stands for the key.
        let plain = text.strip_suffix("\\n");
        if empties {
            self.ask(json!({ "do": "set", "key": node.key, "text": "" })).await?;
        }
        if self.ask(json!({ "do": "set", "key": node.key, "text": plain.unwrap_or(text) })).await? == false {
            return Err(Failure::new(
                Kind::InvalidElementState,
                format!("Cannot set the element to '{text}'. Did you interact with the correct element?"),
            ));
        }
        if plain.is_some() {
            return self.key(ENTER, 0).await;
        }
        self.did();
        Ok(())
    }

    /// Scrolls for a `UiScrollable`. The search that follows finds what it is about.
    pub async fn scroll_for(&mut self, value: &str) -> Result<()> {
        for built in ui_selector::read(value)? {
            let Some(scroll) = ui_selector::scroll(&built)? else { continue };
            let at_most = scroll.at_most.unwrap_or(30);
            let (to_the_end, directions): (_, &[bool]) = match &scroll.goal {
                Goal::Moved { is_forward, to_the_end } => {
                    (if *to_the_end { at_most } else { 1 }, if *is_forward { &[true] } else { &[false] })
                }
                // From the start, as UiScrollable does.
                _ => (at_most, &[false, true]),
            };
            let wants_more = !matches!(scroll.goal, Goal::Moved { .. });
            if wants_more && !self.settled().await?.find("-android uiautomator", value, None, self)?.is_empty() {
                continue;
            }
            for is_forward in directions {
                for _ in 0..to_the_end {
                    let seen = self.settled().await?;
                    let told = seen.told(0);
                    let lists = ui_selector::find(&told, scroll.list, 0)?;
                    let Some(list) = lists.first().and_then(|list| seen.whole.by_key(&told.nodes[*list].key)) else { break };
                    let way = match (scroll.is_horizontal, *is_forward) {
                        (false, true) => "up",
                        (false, false) => "down",
                        (true, true) => "left",
                        (true, false) => "right",
                    };
                    let (has_moved, now) = self.scroll(&seen, list, way).await?;
                    if !has_moved
                        || (wants_more && *is_forward && !now.find("-android uiautomator", value, None, self)?.is_empty())
                    {
                        break;
                    }
                }
                if wants_more && !self.settled().await?.find("-android uiautomator", value, None, self)?.is_empty() {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Moves what is in a list without flinging it. Answers whether it moved and can go on, and the screen after it.
    async fn scroll(&mut self, before: &Seen, list: usize, finger: &str) -> Result<(bool, Seen)> {
        let area = before.visible(list);
        // More than half a second, as with Appium: an app may take a shorter touch for something else.
        self.play(&Gesture::slide(&[across(&inner(&area), finger, 1.0)?], 0.0, 310.0, 220.0), None).await?;
        let after = self.settled().await?;
        if let Some(list) = after.whole.by_key(&before.whole.nodes[list].key) {
            let goes = after.whole.nodes[list].goes;
            if goes != (false, false) && !(if matches!(finger, "up" | "left") { goes.1 } else { goes.0 }) {
                return Ok((false, after));
            }
        }
        // A list gives its rows other views while it stays where it is, so their keys say nothing.
        let places = |seen: &Seen| -> Vec<_> {
            let is_in = |node: &&Node| !node.area.within(&area).is_empty();
            seen.whole
                .nodes
                .iter()
                .filter(is_in)
                .map(|node| (node.get("bounds").map(ToOwned::to_owned), node.get("text").map(ToOwned::to_owned)))
                .collect()
        };
        Ok((places(before) != places(&after), after))
    }

    /// Whether what was scrolled can go on that way: the element, or what scrolls in the middle of the area.
    async fn goes_on(&mut self, node: Option<&Node>, area: &Area, direction: &str) -> Result<bool> {
        let seen = self.settled().await?;
        let (x, y) = area.middle();
        let is_there = |node: &&Node| {
            node.goes != (false, false)
                && (node.area.left..node.area.right).contains(&x)
                && (node.area.top..node.area.bottom).contains(&y)
        };
        let nodes = &seen.whole.nodes;
        let node = match node {
            Some(node) => seen.whole.by_key(&node.key).map(|node| &nodes[node]),
            None => nodes.iter().rfind(is_there),
        };
        let goes = node.map_or((false, false), |node| node.goes);
        Ok(if matches!(direction, "down" | "right") { goes.1 } else { goes.0 })
    }

    /// The area a `mobile:` gesture is about.
    async fn area_of(&mut self, arguments: &Value) -> Result<(Area, Option<Node>)> {
        if let Some(id) = arguments["elementId"].as_str().or(arguments[ELEMENT].as_str()) {
            let (seen, node) = self.reach(id).await?;
            let area = seen.visible(node);
            let node = seen.whole.nodes[node].clone();
            return Ok((area, Some(node)));
        }
        let (left, top) = (needed(arguments, "left")?, needed(arguments, "top")?);
        let (width, height) = (needed(arguments, "width")?, needed(arguments, "height")?);
        self.settled().await?;
        Ok((Area { left, top, right: left + width, bottom: top + height }, None))
    }

    async fn point_of(&mut self, arguments: &Value) -> Result<((f64, f64), Option<Node>)> {
        let (x, y) = (number(arguments, "x"), number(arguments, "y"));
        if arguments["elementId"].is_string() || arguments[ELEMENT].is_string() {
            let (area, node) = self.area_of(arguments).await?;
            let middle = area.middle();
            let point = (x.map_or(middle.0, |x| area.left + x), y.map_or(middle.1, |y| area.top + y));
            return Ok((point, node));
        }
        self.settled().await?;
        Ok(((needed(arguments, "x")?, needed(arguments, "y")?), None))
    }

    async fn density(&self) -> Result<f64> {
        let said = self.shell("wm density").await?;
        let last = said.lines().last().and_then(|line| line.rsplit(' ').next()?.parse::<f64>().ok());
        last.ok_or_else(|| Failure::unknown(format!("no density in `{said}`")))
    }

    /// Answers nothing if the element was not where it had been any more.
    async fn gesture(&mut self, name: &str, arguments: &Value, is_last: bool) -> Result<Option<Value>> {
        let direction = || text(arguments, "direction");
        let percent = |fallback: f64| number(arguments, "percent").unwrap_or(fallback).clamp(0.0, 1.0);
        // In pixels a second; without a speed it depends on how dense they are.
        let density = self.capabilities["appium:pixelRatio"].as_f64().unwrap_or(1.0);
        let takes = |(from, to): &Way, usual: f64| {
            let speed = number(arguments, "speed").filter(|speed| *speed > 0.0).unwrap_or(usual * density);
            (to.0 - from.0).hypot(to.1 - from.1) / speed * 1000.0
        };
        match name {
            "clickGesture" | "doubleClickGesture" | "longClickGesture" => {
                let (point, node) = self.point_of(arguments).await?;
                let held = if name == "longClickGesture" { number(arguments, "duration").unwrap_or(500.0) } else { 0.0 };
                let times = if name == "doubleClickGesture" { 2 } else { 1 };
                let is_done = self.play(&Gesture::tap(point, times, held), node.as_ref().filter(|_| !is_last)).await?;
                return Ok(is_done.then_some(Value::Null));
            }
            "dragGesture" => {
                let (from, node) = if arguments["elementId"].is_string() {
                    self.point_of(arguments).await?
                } else {
                    self.settled().await?;
                    ((needed(arguments, "startX")?, needed(arguments, "startY")?), None)
                };
                let to = (needed(arguments, "endX")?, needed(arguments, "endY")?);
                let gesture = Gesture::slide(&[(from, to)], 600.0, takes(&(from, to), 2500.0), 100.0);
                let is_done = self.play(&gesture, node.as_ref().filter(|_| !is_last)).await?;
                return Ok(is_done.then_some(Value::Null));
            }
            "swipeGesture" => {
                let (direction, percent) = (direction()?, percent(1.0));
                let (area, node) = self.area_of(arguments).await?;
                let way = across(&if node.is_some() { inner(&area) } else { area }, direction, percent)?;
                self.play(&Gesture::slide(&[way], 0.0, takes(&way, 5000.0), 0.0), None).await?;
            }
            "scrollGesture" | "flingGesture" => {
                // It says where to look, and the finger goes the other way.
                let direction = direction()?.to_lowercase();
                let finger = match direction.as_str() {
                    "up" => "down",
                    "down" => "up",
                    "left" => "right",
                    "right" => "left",
                    other => return Err(Failure::argument(format!("`{other}` is no direction"))),
                };
                let (area, node) = self.area_of(arguments).await?;
                let room = if node.is_some() { inner(&area) } else { area };
                if name == "flingGesture" {
                    let way = across(&room, finger, 1.0)?;
                    self.play(&Gesture::slide(&[way], 0.0, takes(&way, 7500.0), 0.0), None).await?;
                    return self.goes_on(node.as_ref(), &area, &direction).await.map(|goes| Some(goes.into()));
                }
                // More than 1 are so many pages.
                let mut left = number(arguments, "percent").unwrap_or(1.0);
                loop {
                    let way = across(&room, finger, left.clamp(0.0, 1.0))?;
                    // With Appium the finger stands still for this long before it lifts, so nothing is flung.
                    self.play(&Gesture::slide(&[way], 0.0, takes(&way, 1500.0), 285.0), None).await?;
                    left -= 1.0;
                    let goes = self.goes_on(node.as_ref(), &area, &direction).await?;
                    if left <= 0.0 || !goes {
                        return Ok(Some(goes.into()));
                    }
                }
            }
            "pinchOpenGesture" | "pinchCloseGesture" => {
                let percent = percent(1.0);
                let (area, _) = self.area_of(arguments).await?;
                let (middle, half) = (area.middle(), (area.bottom - area.top) * percent * 0.45);
                let (near, far) = (20.0_f64.min(half), half);
                let (from, to) = if name == "pinchOpenGesture" { (near, far) } else { (far, near) };
                let finger = |side: f64| ((middle.0, middle.1 + side * from), (middle.0, middle.1 + side * to));
                self.play(&Gesture::slide(&[finger(-1.0), finger(1.0)], 0.0, 300.0, 50.0), None).await?;
            }
            other => return Err(unknown(other)),
        }
        Ok(Some(Value::Null))
    }

    /// Runs what is behind `mobile: `.
    pub async fn execute(&mut self, name: &str, arguments: &Value) -> Result<Value> {
        match name {
            _ if name.ends_with("Gesture") => {
                for is_last in LAST {
                    if let Some(answer) = self.gesture(name, arguments, is_last).await? {
                        return Ok(answer);
                    }
                }
            }
            "activateApp" => {
                self.start(package_of(arguments)?, None, "").await?;
            }
            "terminateApp" => return self.stop_app(package_of(arguments)?).await.map(Value::Bool),
            "clearApp" => self.clear_app(package_of(arguments)?).await?,
            "isAppInstalled" => return self.is_installed(package_of(arguments)?).await.map(Value::Bool),
            "removeApp" => return self.remove_app(package_of(arguments)?).await.map(Value::Bool),
            "installApp" => {
                let path = arguments["appPath"].as_str().or(arguments["app"].as_str());
                let path = path.ok_or_else(|| Failure::argument("`appPath` is missing"))?;
                self.act("install", json!({ "app": path, "grants": arguments["grantPermissions"] })).await?;
            }
            "queryAppState" => return self.state_of(package_of(arguments)?).await.map(Into::into),
            "backgroundApp" => {
                let package = self.front().await?.0;
                self.key(HOME, 0).await?;
                let seconds = number(arguments, "seconds").unwrap_or(-1.0);
                if seconds > 0.0 {
                    sleep(Duration::from_secs_f64(seconds)).await;
                    self.start(&package, None, "").await?;
                }
            }
            "deepLink" => {
                let url = quoted(text(arguments, "url")?);
                let package = arguments["package"].as_str().map(|package| format!("-p {}", quoted(package))).unwrap_or_default();
                let said = self.shell(&format!("am start -W -a android.intent.action.VIEW -d {url} {package} 2>&1")).await?;
                self.did();
                if said.contains("Error") {
                    return Err(Failure::unknown(said.trim()));
                }
            }
            "startActivity" => {
                let old = || Ok::<_, Failure>(format!("{}/{}", text(arguments, "appPackage")?, text(arguments, "appActivity")?));
                let component = arguments["intent"].as_str().or(arguments["component"].as_str());
                let component = component.map_or_else(old, |component| Ok(component.to_owned()))?;
                let mut command = format!("am start -n {}", quoted(&component));
                for (name, flag) in [("stop", "-S"), ("wait", "-W")] {
                    if arguments[name] == true {
                        command += &format!(" {flag}");
                    }
                }
                for (name, flag) in [("action", "-a"), ("uri", "-d"), ("mimeType", "-t")] {
                    if let Some(value) = arguments[name].as_str() {
                        command += &format!(" {flag} {}", quoted(value));
                    }
                }
                let (stdout, stderr, code) = self.run(&command).await?;
                self.did();
                if code != 0 || stdout.contains("Error") || stderr.contains("Error") {
                    return Err(Failure::unknown(format!("{component} did not start: {}{}", stdout.trim(), stderr.trim())));
                }
            }
            "getCurrentPackage" => return Ok(self.front().await?.0.into()),
            "getCurrentActivity" => return Ok(self.front().await?.1.into()),
            "shell" if !self.allows_shell => {
                return Err(Failure::new(
                    Kind::UnsupportedOperation,
                    "`mobile: shell` is only there while no other computer can use this server",
                ));
            }
            "shell" => {
                let mut command = text(arguments, "command")?.to_owned();
                match &arguments["args"] {
                    Value::Array(parts) => parts.iter().for_each(|part| {
                        command += " ";
                        command += part.as_str().unwrap_or(&part.to_string());
                    }),
                    Value::String(part) => command += &format!(" {part}"),
                    _ => {}
                }
                let (stdout, stderr, code) = self.run(&command).await?;
                self.did();
                if arguments["includeStderr"] == true {
                    return Ok(json!({ "stdout": stdout, "stderr": stderr, "code": code }));
                }
                if code != 0 {
                    return Err(Failure::unknown(format!("`{command}` ended with {code}: {}{}", stdout.trim(), stderr.trim())));
                }
                return Ok(stdout.into());
            }
            "hideKeyboard" => {
                let is_there = self.is_keyboard_shown().await?;
                self.act("hideKeyboard", Value::Null).await?;
                self.did();
                return Ok(is_there.into());
            }
            "isKeyboardShown" => return self.is_keyboard_shown().await.map(Value::Bool),
            "pressKey" => {
                let code = needed(arguments, "keycode")? as i64;
                if arguments["isLongPress"] == true {
                    return Err(unknown("pressKey with isLongPress"));
                }
                self.key(code, number(arguments, "metastate").unwrap_or_default() as i64).await?;
            }
            "type" => {
                self.type_on_screen(&arguments["text"]).await?;
                return Ok(true.into());
            }
            "performEditorAction" => self.perform_editor_action(&arguments["action"]).await?,
            "getNotifications" => return self.notifications().await,
            "injectEmulatorCameraImage" => self.show_to_camera(arguments).await?,
            "setClipboard" => {
                only_text(arguments)?;
                let content =
                    STANDARD.decode(text(arguments, "content")?).ok().and_then(|content| String::from_utf8(content).ok());
                let content = content.ok_or_else(|| Failure::argument("the `content` is no text in base64"))?;
                let label = arguments["label"].as_str().map_or_else(|| content.chars().take(10).collect(), ToOwned::to_owned);
                self.ask(json!({ "do": "copy", "text": content, "label": label })).await?;
                self.did();
            }
            "getClipboard" => {
                only_text(arguments)?;
                let copied = self.ask(json!({ "do": "copied" })).await?;
                return Ok(STANDARD.encode(copied.as_str().unwrap_or_default()).into());
            }
            "openNotifications" => {
                self.shell("cmd statusbar expand-notifications").await?;
                self.did();
            }
            "lock" => {
                self.shell("input keyevent 223").await?;
                self.did();
            }
            "unlock" => {
                self.shell("input keyevent 224; wm dismiss-keyguard").await?;
                self.did();
            }
            "isLocked" => {
                // With the screen off it is as good as locked.
                let command = "(dumpsys window; dumpsys power) | \
                               grep -c -E 'mDreamingLockscreen=true|isStatusBarKeyguard=true|mWakefulness=(Asleep|Dozing)'";
                let said = self.run(command).await?.0;
                return Ok((said.trim() != "0").into());
            }
            "setGeolocation" => {
                let place = json!({ "latitude": needed(arguments, "latitude")?, "longitude": needed(arguments, "longitude")? });
                self.act("setLocation", place).await?;
            }
            "setConnectivity" => self.connect(arguments).await?,
            "fingerprint" => {
                self.act("fingerprint", (needed(arguments, "fingerprintId")? as u64).into()).await?;
                self.did();
            }
            "getConnectivity" => {
                let mut state = self.connectivity().await?;
                let wanted: Vec<_> = match &arguments["services"] {
                    Value::Null => return Ok(state.into()),
                    Value::Array(names) => names.iter().collect(),
                    name => vec![name],
                };
                if let Some(other) = wanted.iter().find(|name| !name.as_str().is_some_and(|name| state.contains_key(name))) {
                    return Err(Failure::argument(format!("there is no service {other}, only wifi, data and airplaneMode")));
                }
                state.retain(|name, _| wanted.iter().any(|wanted| *wanted == name));
                return Ok(state.into());
            }
            "scroll" => {
                let (using, value) = (text(arguments, "strategy")?, text(arguments, "selector")?);
                let mut seen = self.settled().await?;
                if !seen.find(using, value, None, self)?.is_empty() {
                    return Ok(Value::Null);
                }
                let list = match arguments["elementId"].as_str() {
                    Some(id) => {
                        let (now, list) = self.reach(id).await?;
                        seen = now;
                        Some(list).filter(|list| ui_selector::is_scrollable(&seen.whole.nodes[*list]))
                    }
                    None => (1..seen.whole.nodes.len()).find(|node| ui_selector::is_scrollable(&seen.whole.nodes[*node])),
                };
                let list = list.ok_or_else(|| Failure::new(Kind::NoSuchElement, "there is nothing that scrolls"))?;
                let list = &seen.whole.nodes[list];
                let is_wide = list.get("class").is_some_and(|class| class.ends_with(".HorizontalScrollView"));
                let list = list.key.clone();
                let direction = arguments["direction"].as_str().map(str::to_lowercase);
                let (finger, back) = match direction.as_deref().unwrap_or(if is_wide { "right" } else { "down" }) {
                    "down" => ("up", "down"),
                    "up" => ("down", "up"),
                    "right" => ("left", "right"),
                    "left" => ("right", "left"),
                    other => return Err(Failure::argument(format!("`{other}` is no direction to scroll in"))),
                };
                let at_most = number(arguments, "maxSwipes").unwrap_or(30.0) as usize;
                // With what UiScrollable knew, Appium still searches from the start, as that does.
                let is_old = matches!(using, "accessibility id" | "class name" | "-android uiautomator")
                    && ["elementId", "direction", "fromStart"].iter().all(|name| arguments[name].is_null());
                let ways = if is_old || arguments["fromStart"] == true { &[back, finger][..] } else { &[finger] };
                for way in ways {
                    for _ in 0..at_most {
                        if *way == finger && !seen.find(using, value, None, self)?.is_empty() {
                            return Ok(Value::Null);
                        }
                        let Some(list) = seen.whole.by_key(&list) else { break };
                        let (goes_on, now) = self.scroll(&seen, list, way).await?;
                        seen = now;
                        if !goes_on {
                            break;
                        }
                    }
                }
                if seen.find(using, value, None, self)?.is_empty()
                    && self.settled().await?.find(using, value, None, self)?.is_empty()
                {
                    return Err(Failure::new(Kind::NoSuchElement, format!("nothing like {using} `{value}` came up")));
                }
            }
            "replaceElementValue" => {
                let id = arguments["elementId"].as_str().or(arguments[ELEMENT].as_str());
                let id = id.ok_or_else(|| Failure::argument("`elementId` is missing"))?;
                self.enter(id, text(arguments, "text")?, false).await?;
            }
            // Every look at the screen reads it anew, so what is left is the wait.
            "resetAccessibilityCache" => drop(self.settled().await?),
            "listApps" => {
                let user = match &arguments["user"] {
                    Value::Null => String::new(),
                    user => format!(" --user {}", quoted(&user.as_str().map_or_else(|| user.to_string(), ToOwned::to_owned))),
                };
                let said = self.shell(&format!("pm list packages --show-versioncode{user}")).await?;
                let app = |line: &str| {
                    let (name, version) = line.trim().strip_prefix("package:")?.split_once(" versionCode:")?;
                    Some((name.to_owned(), json!({ "packageName": name, "versionCode": version.parse::<u64>().ok()? })))
                };
                return Ok(said.lines().filter_map(app).collect::<Map<_, _>>().into());
            }
            "deviceInfo" => {
                let names = [
                    "ro.product.manufacturer",
                    "ro.product.model",
                    "ro.product.brand",
                    "ro.build.version.release",
                    "ro.build.version.sdk",
                    "gsm.operator.alpha",
                    "persist.sys.locale",
                    "ro.product.locale",
                    "persist.sys.timezone",
                ];
                let ask = names.map(|name| format!("getprop {name}")).join("; ");
                let said =
                    self.shell(&format!("{ask}; settings get secure android_id; settings get global bluetooth_on")).await?;
                let lines: Vec<_> = said.lines().map(str::trim).collect();
                let line = |index: usize| lines.get(index).copied().unwrap_or_default();
                let display = self.look().await?.window();
                return Ok(json!({
                    "manufacturer": line(0), "model": line(1), "brand": line(2), "platformVersion": line(3), "apiVersion": line(4),
                    "carrierName": line(5), "locale": if line(6).is_empty() { line(7) } else { line(6) }.replace('-', "_"),
                    "timeZone": line(8), "androidId": line(9),
                    "bluetooth": { "state": if line(10) == "1" { "ON" } else { "OFF" } },
                    "realDisplaySize": format!("{}x{}", display.right, display.bottom),
                    "displayDensity": self.density().await?,
                    "networks": networks(&self.shell("dumpsys connectivity").await?),
                }));
            }
            "getDisplayDensity" => return Ok(self.density().await?.into()),
            "getDeviceTime" => return Ok(self.shell("date +%Y-%m-%dT%H:%M:%S%z").await?.trim().into()),
            "acceptAlert" => self.alert(true).await?,
            "dismissAlert" => self.alert(false).await?,
            "pullFile" => {
                let path = text(arguments, "remotePath").or_else(|_| text(arguments, "path"))?;
                self.no_app_folder(path)?;
                return Ok(self.shell(&format!("base64 {}", quoted(path))).await?.replace(['\n', '\r'], "").into());
            }
            "pushFile" => {
                let path = text(arguments, "remotePath").or_else(|_| text(arguments, "path"))?;
                let data = text(arguments, "payload").or_else(|_| text(arguments, "data"))?;
                self.no_app_folder(path)?;
                let content =
                    STANDARD.decode(data).map_err(|error| Failure::argument(format!("the file is not in base64: {error}")))?;
                let path = quoted(path);
                self.shell(&format!("mkdir -p \"$(dirname {path})\" && : > {path}")).await?;
                // The adb server takes no command of 64 KiB, and base64 makes four bytes of three.
                for part in content.chunks(45_000) {
                    self.shell(&format!("echo {} | base64 -d >> {path}", STANDARD.encode(part))).await?;
                }
            }
            other => return Err(unknown(&format!("mobile: {other}"))),
        }
        Ok(Value::Null)
    }

    fn no_app_folder(&self, path: &str) -> Result<()> {
        let is_app = path.starts_with('@');
        if is_app {
            Err(Failure::argument(format!("files inside of apps, such as `{path}`, are not supported yet")))
        } else {
            Ok(())
        }
    }

    async fn is_keyboard_shown(&self) -> Result<bool> {
        Ok(self.run("dumpsys input_method | grep -c mInputShown=true").await?.0.trim() != "0")
    }

    async fn connectivity(&self) -> Result<Map<String, Value>> {
        let said = self.shell("for name in wifi_on mobile_data airplane_mode_on; do settings get global $name; done").await?;
        // Wi-Fi is 2 when it is on in airplane mode, and 3 when that has turned it off.
        let is_on: Vec<_> = said.lines().map(|value| matches!(value.trim(), "1" | "2")).collect();
        Ok(["wifi", "data", "airplaneMode"].into_iter().map(str::to_owned).zip(is_on.into_iter().map(Value::Bool)).collect())
    }

    /// Turns on and off what is named, and waits until the device says so too.
    async fn connect(&mut self, wanted: &Value) -> Result<()> {
        let mut left = Map::new();
        // Airplane mode comes first, as it changes the others.
        for (name, command) in [("airplaneMode", "cmd connectivity airplane-mode"), ("wifi", "svc wifi"), ("data", "svc data")] {
            let on = match &wanted[name] {
                Value::Null => continue,
                value => value.as_bool().ok_or_else(|| Failure::argument(format!("`{name}` has to be true or false")))?,
            };
            self.shell(&format!("{command} {}", if on { "enable" } else { "disable" })).await?;
            left.insert(name.to_owned(), on.into());
        }
        if left.is_empty() {
            return Err(Failure::argument("one of `wifi`, `data` and `airplaneMode` is needed"));
        }
        let end = Instant::now() + Duration::from_secs(10);
        while let Some((name, on)) = {
            let state = self.connectivity().await?;
            left.iter().find(|(name, on)| state.get(*name) != Some(on))
        } {
            if Instant::now() >= end {
                return Err(Failure::unknown(format!("`{name}` did not become {on} within 10 seconds")));
            }
            sleep(Duration::from_millis(100)).await;
        }
        self.did();
        Ok(())
    }

    /// The same as one number, which is what older clients ask for.
    async fn connection(&self) -> Result<Value> {
        let state = self.connectivity().await?;
        let bit = |name: &str, bit: u8| if state[name] == true { bit } else { 0 };
        Ok(if state["airplaneMode"] == true { 1 } else { bit("wifi", 2) + bit("data", 4) }.into())
    }

    /// The buttons and the texts of the dialogs of the system.
    fn in_dialog(seen: &Seen, ends: &[&str]) -> Option<usize> {
        let is_it = |end: &str| {
            let fits = |node: &Node| node.get("resource-id").is_some_and(|id| id.ends_with(end));
            seen.matching(None, fits).first().copied()
        };
        ends.iter().find_map(|end| is_it(end))
    }

    async fn alert(&mut self, accepts: bool) -> Result<()> {
        const YES: &[&str] = &[
            ":id/permission_allow_button",
            ":id/permission_allow_foreground_only_button",
            ":id/permission_allow_one_time_button",
            "android:id/button1",
        ];
        const NO: &[&str] =
            &[":id/permission_deny_button", ":id/permission_deny_and_dont_ask_again_button", "android:id/button2"];
        let seen = self.settled().await?;
        let button = Self::in_dialog(&seen, if accepts { YES } else { NO });
        // One with a single button is dismissed with that.
        let button = button.or_else(|| Self::in_dialog(&seen, &["android:id/button1"])).ok_or_else(no_alert)?;
        self.play(&Gesture::tap(seen.visible(button).middle(), 1, 0.0), None).await?;
        Ok(())
    }

    /// The commands that Appium has beside those of WebDriver, by their old and their new paths.
    pub async fn device(&mut self, method: &str, path: &[&str], body: &Value) -> Result<Value> {
        let name = match (method, path) {
            ("POST", ["back"]) => return self.key(BACK, 0).await.map(|()| Value::Null),
            ("POST", ["url"]) => "deepLink",
            ("POST", ["keys"]) => {
                let keys = body["value"].as_array().map(|parts| parts.iter().filter_map(Value::as_str).collect::<String>());
                return self.type_keys(&keys.unwrap_or_default()).await.map(|()| Value::Null);
            }
            ("GET", ["orientation"]) => {
                return Ok(if self.look().await?.is_landscape() { "LANDSCAPE" } else { "PORTRAIT" }.into());
            }
            ("POST", ["orientation"]) => {
                let wanted = turned(text(body, "orientation")?);
                self.act("setOrientation", wanted.into()).await?;
                self.did();
                return Ok(Value::Null);
            }
            ("POST", ["alert", "accept"]) => "acceptAlert",
            ("POST", ["alert", "dismiss"]) => "dismissAlert",
            ("GET", ["alert", "text"]) => {
                let seen = self.settled().await?;
                let text = |end: &str| {
                    Self::in_dialog(&seen, &[end])
                        .and_then(|node| seen.whole.nodes[node].get("text"))
                        .filter(|text| !text.is_empty())
                };
                let parts: Vec<_> = match text(":id/permission_message") {
                    Some(message) => vec![message],
                    None => [":id/alertTitle", "android:id/message"].into_iter().filter_map(text).collect(),
                };
                if parts.is_empty() {
                    return Err(no_alert());
                }
                return Ok(parts.join("\n").into());
            }
            ("POST", ["appium", "device", device]) => match *device {
                "activate_app" => "activateApp",
                "terminate_app" => "terminateApp",
                "app_state" => "queryAppState",
                "app_installed" => "isAppInstalled",
                "install_app" => "installApp",
                "remove_app" => "removeApp",
                "press_keycode" => "pressKey",
                "hide_keyboard" => "hideKeyboard",
                "open_notifications" => "openNotifications",
                "start_activity" => "startActivity",
                "push_file" => "pushFile",
                "pull_file" => "pullFile",
                "set_clipboard" => "setClipboard",
                "get_clipboard" => "getClipboard",
                "lock" => "lock",
                "unlock" => "unlock",
                "is_locked" => "isLocked",
                "finger_print" => "fingerprint",
                other => return Err(unknown(&format!("POST /appium/device/{other}"))),
            },
            ("GET", ["appium", "device", device]) => match *device {
                "current_activity" => "getCurrentActivity",
                "current_package" => "getCurrentPackage",
                "is_keyboard_shown" => "isKeyboardShown",
                "system_time" => "getDeviceTime",
                other => return Err(unknown(&format!("GET /appium/device/{other}"))),
            },
            ("POST", ["appium", "app", "background"]) => "backgroundApp",
            ("POST", ["location"]) => {
                return self.execute("setGeolocation", &body["location"]).await;
            }
            ("POST", ["appium", "start_recording_screen"]) => return self.start_recording(&body["options"]).await,
            ("POST", ["appium", "stop_recording_screen"]) => return self.stop_recording().await,
            ("GET", ["log" | "se", ..]) if path.ends_with(&["types"]) => return Ok(json!(["logcat"])),
            ("POST", ["log"] | ["se", "log"]) => return self.logs(text(body, "type")?).await,
            ("GET", ["network_connection"]) => return self.connection().await,
            ("POST", ["network_connection"]) => {
                let kind = &body["parameters"]["type"];
                let kind = kind.as_u64().or_else(|| kind.as_str()?.parse().ok()).filter(|kind| matches!(kind, 0 | 1 | 2 | 4 | 6));
                let kind = kind.ok_or_else(|| Failure::argument("the `type` of a connection is 0, 1, 2, 4 or 6"))?;
                let wanted = json!({ "airplaneMode": kind & 1 != 0, "wifi": kind & 2 != 0, "data": kind & 4 != 0 });
                self.connect(&wanted).await?;
                return self.connection().await;
            }
            _ => return Err(unknown(&format!("{method} /{}", path.join("/")))),
        };
        self.execute(name, body).await
    }
}

fn no_alert() -> Failure {
    Failure::new(Kind::NoSuchAlert, "there is no dialog of the system")
}

fn unknown(name: &str) -> Failure {
    Failure::new(Kind::UnknownCommand, format!("`{name}` is not supported by EveryTest yet"))
}

/// Capabilities that only say how Appium sets itself up, or are for others.
const NOT_NEEDED: &[&str] = &[
    "adbExecTimeout",
    "adbPort",
    "androidInstallTimeout",
    "automationName",
    "avdLaunchTimeout",
    "avdReadyTimeout",
    "chromedriverAutodownload",
    "clearSystemFiles",
    "deviceName",
    "disableSuppressAccessibilityService",
    "disableWindowAnimation",
    "ignoreHiddenApiPolicyError",
    "mjpegServerPort",
    "name",
    "platformVersion",
    "printPageSourceOnFindFailure",
    "resetKeyboard",
    "showXcodeLog",
    "skipDeviceInitialization",
    "skipLogcatCapture",
    "skipServerInstallation",
    "skipUnlock",
    "suppressKillServer",
    "systemPort",
    "uiautomator2ServerInstallTimeout",
    "uiautomator2ServerLaunchTimeout",
    "uiautomator2ServerReadTimeout",
    "unicodeKeyboard",
    "webviewConnectTimeout",
];

/// Those that do something here.
const KNOWN: &[&str] = &[
    "app",
    "appActivity",
    "appPackage",
    "appWaitActivity",
    "appWaitDuration",
    "appWaitForLaunch",
    "appWaitPackage",
    "autoGrantPermissions",
    "autoLaunch",
    "autoWebview",
    "autoWebviewName",
    "autoWebviewTimeout",
    "avd",
    "dontStopAppOnReset",
    "forceAppLaunch",
    "fullReset",
    "injectedImageProperties",
    "newCommandTimeout",
    "noReset",
    "optionalIntentArguments",
    "orientation",
    "platformName",
    "settings",
    "shouldTerminateApp",
    "udid",
];

/// What the plugin opens a session with.
pub fn options(wanted: &Map<String, Value>, devices: usize) -> Result<Value> {
    let refuse = |why: String| Err(Failure::new(Kind::SessionNotCreated, why));
    if let Some(name) = wanted.get("automationName").and_then(Value::as_str)
        && !name.eq_ignore_ascii_case("uiautomator2")
    {
        return refuse(format!("the automationName `{name}` is not supported for Android; UiAutomator2 is"));
    }
    let missing: HashSet<_> = wanted
        .keys()
        .filter_map(|name| name.split_once('[').map_or(Some(&**name), |(start, _)| (start != "settings").then_some(start)))
        .filter(|name| !KNOWN.contains(name) && !NOT_NEEDED.contains(name))
        .collect();
    // False is what they are without being told.
    let missing: Vec<_> = missing.into_iter().filter(|name| wanted.get(*name) != Some(&Value::Bool(false))).collect();
    if !missing.is_empty() {
        return refuse(format!("not supported by EveryTest yet: the capabilities {}", missing.join(", ")));
    }
    if let Some(app) = wanted.get("app").and_then(Value::as_str) {
        if app.contains("://") {
            return refuse(format!("`appium:app` has to be a file on this computer, and not {app}"));
        }
        if !std::path::Path::new(app).is_file() {
            return refuse(format!("there is no app at {app}"));
        }
    }
    let mut options = json!({
        "devices": devices,
        "waits": true,
        "leavesRunning": true,
        "keepData": true,
        "askPermissions": wanted.get("autoGrantPermissions") != Some(&Value::Bool(true)),
    });
    for (name, option) in [("udid", "serial"), ("avd", "avd"), ("app", "app"), ("appPackage", "package")] {
        if let Some(value) = wanted.get(name) {
            options[option] = value.clone();
        }
    }
    Ok(options)
}

impl Session {
    /// Brings the app into the state that the capabilities ask for, and starts it.
    pub async fn begin(&mut self, wanted: &Map<String, Value>) -> Result<()> {
        let is = |name: &str| wanted.get(name) == Some(&Value::Bool(true));
        let named = |name: &str| wanted.get(name).and_then(Value::as_str);
        if wanted.contains_key("injectedImageProperties") {
            self.has_image_place().await?;
        }
        let about = self.act("about", Value::Null).await?;
        self.package = about["package"].as_str().map(ToOwned::to_owned);
        self.activity = named("appActivity").map(ToOwned::to_owned);
        for (name, value) in wanted {
            if let Some(name) = name.strip_prefix("settings[").and_then(|name| name.strip_suffix(']')) {
                self.set(&json!({ name: value }))?;
            }
        }
        if let Some(settings) = wanted.get("settings") {
            self.set(settings)?;
        }
        if let Some(orientation) = named("orientation") {
            self.act("setOrientation", turned(orientation).into()).await?;
        }
        if let Some(package) = self.package.clone() {
            if !self.is_installed(&package).await? {
                return Err(Failure::unknown(format!("the app {package} is not installed, and there is no `appium:app`")));
            }
            if !is("noReset") {
                self.clear_app(&package).await?;
                if is("autoGrantPermissions") {
                    let name = quoted(&package);
                    let wanted =
                        format!("dumpsys package {name} | grep -oE '[a-z][A-Za-z0-9_.]*\\.permission\\.[A-Z0-9_]+' | sort -u");
                    self.run(&format!("for permission in $({wanted}); do pm grant {name} $permission; done > /dev/null 2>&1"))
                        .await?;
                }
            }
            // What is in front already stays as it is.
            let is_there = is("noReset") && !is("forceAppLaunch") && self.front().await?.0 == package;
            if wanted.get("autoLaunch") != Some(&Value::Bool(false)) && !is_there {
                let stops = is("forceAppLaunch") || !(is("noReset") || is("dontStopAppOnReset"));
                let more = format!("{} {}", if stops { "-S" } else { "" }, named("optionalIntentArguments").unwrap_or_default());
                let activity = self.activity.clone();
                self.start(&package, activity.as_deref(), &more).await?;
                if let Some(activity) = named("appWaitActivity") {
                    let limit = wanted.get("appWaitDuration").and_then(Value::as_u64).unwrap_or(20_000);
                    let package = named("appWaitPackage").unwrap_or(&package).to_owned();
                    self.wait_for_activity(&package, activity, Duration::from_millis(limit)).await?;
                }
            }
        }
        let said = self.shell("getprop ro.build.version.release; getprop ro.build.version.sdk; getprop ro.product.model; getprop ro.product.manufacturer").await?;
        let lines: Vec<_> = said.lines().map(str::trim).collect();
        let line = |index: usize| lines.get(index).copied().unwrap_or_default();
        let display = self.look().await?.window();
        let density = self.density().await?;
        let mut told: Map<_, _> = wanted
            .iter()
            .filter(|(name, _)| *name != "platformName")
            .map(|(name, value)| (format!("appium:{name}"), value.clone()))
            .collect();
        let more = json!({
            "platformName": "Android",
            "appium:automationName": "UiAutomator2",
            "appium:platformVersion": line(0),
            "appium:deviceApiLevel": line(1).parse::<u64>().unwrap_or_default(),
            "appium:deviceModel": line(2),
            "appium:deviceManufacturer": line(3),
            "appium:deviceUDID": about["serial"],
            "appium:deviceName": about["serial"],
            "appium:deviceScreenSize": format!("{}x{}", display.right, display.bottom),
            "appium:deviceScreenDensity": density,
            "appium:pixelRatio": density / 160.0,
            "appium:appPackage": self.package,
        });
        told.extend(more.as_object().cloned().unwrap_or_default());
        self.capabilities = told.into();
        if is("autoWebview") {
            let name = named("autoWebviewName").or(self.package.as_deref()).map(|name| format!("WEBVIEW_{name}"));
            let limit = wanted.get("autoWebviewTimeout").and_then(Value::as_u64).unwrap_or(2000);
            let end = Instant::now() + Duration::from_millis(limit);
            while let Err(failure) = self.switch(name.as_deref().unwrap_or("WEBVIEW")).await {
                if Instant::now() >= end {
                    return Err(failure);
                }
                sleep(Duration::from_millis(100)).await;
            }
        }
        Ok(())
    }

    /// Leaves the device as the capabilities say.
    pub async fn end(&mut self) -> Result<()> {
        let is = |name: &str| self.capabilities[format!("appium:{name}")] == true;
        if let Some(package) = self.package.clone() {
            let stays = (is("noReset") || is("dontStopAppOnReset")) && !is("shouldTerminateApp");
            let goes = is("fullReset");
            if !stays {
                self.stop_app(&package).await?;
            }
            if goes {
                self.remove_app(&package).await?;
            }
        }
        self.close().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(settings: Value) -> Seen {
        let node = |key: &str, class: &str, sides: [i32; 4], is: &str, more: Value, children: Value| {
            let mut told = json!({ "key": key, "class": class, "package": "app", "box": sides, "is": is, "children": children });
            told.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            told
        };
        let row = |key: &str, top: i32, text: &str, is: &str| {
            node(
                key,
                "android.widget.TextView",
                [0, top, 100, top + 50],
                is,
                json!({ "text": text, "id": "app:id/row" }),
                json!([]),
            )
        };
        let list = json!([row("r1", 100, "One", "vei"), row("r2", 180, "Two", "ve"), row("r3", 260, "Three", "e")]);
        let list = node("list", "android.widget.ListView", [0, 100, 100, 200], "veri", json!({}), list);
        let app = node("root", "android.widget.FrameLayout", [0, 0, 100, 400], "vei", json!({}), json!([list]));
        let bar = node("bar", "android.widget.FrameLayout", [0, 0, 100, 20], "vei", json!({ "label": "Clock" }), json!([]));
        let told = json!({ "changes": 7, "display": [100, 400, 0], "windows": [{ "root": bar }, { "active": true, "root": app }, { "title": "Stuck" }] });
        Seen::new(&told, settings.as_object().unwrap())
    }

    #[test]
    fn reads_the_networks() {
        let said = "Current Networks:\n  NetworkAgentInfo{network{156}  handle{1}  ni{MOBILE[HSPA] CONNECTED extra: epc.example} created=1  lp{{InterfaceName: eth0}}  nc{[ Transports: CELLULAR Capabilities: MMS&NOT_ROAMING&NOT_VCN_MANAGED LinkUpBandwidth>=14Kbps LinkDnBandwidth>=20Kbps Specifier: <X>]}}\n  NetworkAgentInfo{network{157}  handle{2}  ni{WIFI CONNECTED extra: } created=2  nc{[ Transports: WIFI Capabilities: INTERNET SignalStrength: -50]}}";
        let found = networks(said);
        assert_eq!(found.len(), 2);
        assert_eq!(
            (&found[0]["type"], &found[0]["subtype"], &found[0]["extraInfo"]),
            (&json!(0), &json!(10), &json!("epc.example"))
        );
        let can = &found[0]["capabilities"];
        assert_eq!(can["networkCapabilities"], "NET_CAPABILITY_MMS,NET_CAPABILITY_NOT_ROAMING");
        assert_eq!((&can["linkUpstreamBandwidthKbps"], &can["linkDownBandwidthKbps"]), (&json!(14), &json!(20)));
        assert_eq!((&found[1]["typeName"], &found[1]["capabilities"]["signalStrength"]), (&json!("WIFI"), &json!(-50)));
    }

    #[test]
    fn tells_what_can_be_seen_in_the_active_window() {
        let source = seen(json!({})).source();
        assert!(source.contains("text=\"One\"") && source.contains("bounds=\"[0,180][100,200]\""), "{source}");
        assert!(!source.contains("Three") && !source.contains("Clock"), "{source}");
        let source = seen(json!({ "allowInvisibleElements": true, "enableMultiWindows": true })).source();
        assert!(source.contains("Three") && source.contains("Clock"), "{source}");
        let source = seen(json!({ "ignoreUnimportantViews": true })).source();
        assert!(source.contains("One") && !source.contains("Two"), "{source}");
    }

    #[test]
    fn taps_what_of_an_element_can_be_seen() {
        let seen = seen(json!({}));
        let node = seen.whole.by_key("r2").unwrap();
        assert_eq!(seen.visible(node).middle(), (50.0, 190.0));
    }

    #[test]
    fn refuses_what_would_change_the_test() {
        let told = |capabilities: Value| options(capabilities.as_object().unwrap(), 1);
        assert_eq!(told(json!({ "udid": "emulator-5554", "systemPort": 8200 })).unwrap()["serial"], "emulator-5554");
        assert!(told(json!({ "settings[waitForIdleTimeout]": 0, "autoWebview": false })).is_ok());
        for wrong in [
            json!({ "recreateChromeDriverSessions": true }),
            json!({ "automationName": "Espresso" }),
            json!({ "app": "/nowhere.apk" }),
        ] {
            assert_eq!(told(wrong).unwrap_err().kind, Kind::SessionNotCreated);
        }
    }

    #[test]
    fn refuses_parameters_that_it_would_pass_over() {
        assert!(check("startActivity", &json!({ "intent": "a/.B", "stop": false, "user": null })).is_ok());
        assert!(check("startActivity", &json!({ "intent": "a/.B", "extras": [["s", "a", "b"]] })).is_err());
        assert!(check("setConnectivity", &json!({ "wifi": false, "bluetooth": false })).is_err());
        assert!(check("swipeGesture", &json!({ "elementId": "a", "direction": "up", "force": 500 })).is_err());
    }

    #[test]
    fn knows_the_keys_without_a_text() {
        assert_eq!(special('\u{e007}').unwrap(), Some(ENTER));
        assert!(is_special('\n') && !is_special('a') && is_modifier('\u{e009}'));
        assert!(special('\u{e031}').is_err());
    }
}
