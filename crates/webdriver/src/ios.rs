//! What is particular to iPhones: their tree, and its names as Appium's XCUITest driver has them.

use std::{collections::HashSet, time::Duration};

use serde_json::{Map, Value, json};
use tokio::time::{Instant, sleep};

use crate::{
    android::Seen,
    failure::{Failure, Kind, Result},
    pointers::Gesture,
    predicate,
    session::{Session, text},
    tree::{Area, Node, Tree},
    xpath,
};

/// An app that has not changed for this long has come to rest.
const QUIET_FOR: u64 = 100;
/// How long a field may take until it has the focus, or is empty.
const REACTS_WITHIN: Duration = Duration::from_secs(5);

/// The names of `XCUIElement.ElementType`, in its order.
const TYPES: &[&str] = &[
    "Any",
    "Other",
    "Application",
    "Group",
    "Window",
    "Sheet",
    "Drawer",
    "Alert",
    "Dialog",
    "Button",
    "RadioButton",
    "RadioGroup",
    "CheckBox",
    "DisclosureTriangle",
    "PopUpButton",
    "ComboBox",
    "MenuButton",
    "ToolbarButton",
    "Popover",
    "Keyboard",
    "Key",
    "NavigationBar",
    "TabBar",
    "TabGroup",
    "Toolbar",
    "StatusBar",
    "Table",
    "TableRow",
    "TableColumn",
    "Outline",
    "OutlineRow",
    "Browser",
    "CollectionView",
    "Slider",
    "PageIndicator",
    "ProgressIndicator",
    "ActivityIndicator",
    "SegmentedControl",
    "Picker",
    "PickerWheel",
    "Switch",
    "Toggle",
    "Link",
    "Image",
    "Icon",
    "SearchField",
    "ScrollView",
    "ScrollBar",
    "StaticText",
    "TextField",
    "SecureTextField",
    "DatePicker",
    "TextView",
    "Menu",
    "MenuItem",
    "MenuBar",
    "MenuBarItem",
    "Map",
    "WebView",
    "IncrementArrow",
    "DecrementArrow",
    "Timeline",
    "RatingIndicator",
    "ValueIndicator",
    "SplitGroup",
    "Splitter",
    "RelevanceIndicator",
    "ColorWell",
    "HelpTag",
    "Matte",
    "DockItem",
    "Ruler",
    "RulerMarker",
    "Grid",
    "LevelIndicator",
    "Cell",
    "LayoutArea",
    "LayoutItem",
    "Handle",
    "Stepper",
    "Tab",
    "TouchBar",
    "StatusItem",
];

/// What the source calls the traits, by their bits. It begins with the highest.
const TRAITS: &[(u64, &str)] = &[
    (1 << 0, "Button"),
    (1 << 1, "Link"),
    (1 << 2, "Image"),
    (SELECTED, "Selected"),
    (1 << 4, "PlaysSound"),
    (1 << 5, "KeyboardKey"),
    (1 << 6, "StaticText"),
    (1 << 7, "SummaryElement"),
    (DISABLED, "NotEnabled"),
    (1 << 9, "UpdatesFrequently"),
    (1 << 10, "SearchField"),
    (1 << 11, "StartsMediaSession"),
    (1 << 12, "Adjustable"),
    (1 << 13, "AllowsDirectInteraction"),
    (1 << 14, "CausesPageTurn"),
    (1 << 16, "Header"),
    (1 << 53, "ToggleButton"),
];

const SELECTED: u64 = 1 << 3;
const DISABLED: u64 = 1 << 8;

/// What is known of an element, but not a part of the source.
const ONLY_ASKED: &[&str] = &["selected", "focused"];

const FIELDS: &[&str] = &["TextField", "SecureTextField", "SearchField", "TextView"];

/// What shows only the part of its content that fits into it.
const CLIPS: &[&str] = &["Window", "Table", "CollectionView", "ScrollView", "WebView"];

fn kind(node: &Node) -> &str {
    node.name.strip_prefix("XCUIElementType").unwrap_or_default()
}

fn add(told: &Value, place: (Option<usize>, usize), path: &str, clip: Area, nodes: &mut Vec<Node>) {
    let (parent, position) = place;
    let index = nodes.len();
    let said = |name: &str| told[name].as_str().filter(|text| !text.is_empty());
    let truth = |is: bool| is.to_string();
    let kind = told["type"].as_u64().and_then(|kind| TYPES.get(kind as usize)).copied().unwrap_or("Any");
    let traits = told["traits"].as_u64().unwrap_or_default();
    let area = Area::read(&told["box"]);
    let shown = area.within(&clip);
    let name = said("id").or(said("label"));
    let value = match kind {
        "StaticText" => said("value").or(said("label")),
        "Button" => said("value").or((traits & SELECTED != 0).then_some("1")),
        _ if FIELDS.contains(&kind) => said("value").or(said("hint")),
        _ => said("value"),
    };
    let class = format!("XCUIElementType{kind}");
    let path = format!("{path}/{position}");
    let mut attributes = vec![("type", class.clone())];
    // UIKit gives these an empty label, and all others none.
    let label = said("label").or(matches!(kind, "TextField" | "SecureTextField").then_some(""));
    let texts = [("value", value), ("name", name), ("label", label), ("placeholderValue", said("hint"))];
    attributes.extend(texts.into_iter().filter_map(|(name, text)| Some((name, text?.to_owned()))));
    // The smallest area of whole points that has all of it.
    let whole = |start: f64, end: f64| ((end.ceil() - start.floor()) as i64).to_string();
    let named = TRAITS.iter().rev().filter(|(bit, _)| traits & bit != 0).map(|(_, name)| *name);
    attributes.extend([
        ("enabled", truth(traits & DISABLED == 0)),
        ("visible", truth(!shown.is_empty())),
        ("x", (area.left.floor() as i64).to_string()),
        ("y", (area.top.floor() as i64).to_string()),
        ("width", whole(area.left, area.right)),
        ("height", whole(area.top, area.bottom)),
        ("index", position.to_string()),
        ("traits", named.collect::<Vec<_>>().join(", ")),
        ("selected", truth(traits & SELECTED != 0)),
        ("focused", truth(told["focus"] == true)),
    ]);
    nodes.push(Node {
        parent,
        name: class,
        attributes,
        // The system has no name for an element that stays. Another text in the same place is another element.
        key: format!("{path} {kind} {} {}", said("id").unwrap_or_default(), said("label").unwrap_or_default()),
        area,
        ..Node::default()
    });
    let clip = if CLIPS.contains(&kind) { shown } else { clip };
    for (position, child) in told["children"].as_array().into_iter().flatten().enumerate() {
        add(child, (Some(index), position), &path, clip, nodes);
    }
    nodes[index].end = nodes.len();
}

pub fn seen(told: &Value) -> Seen {
    let root = &told["root"];
    let display = Area::read(&root["box"]);
    let mut nodes = Vec::new();
    add(root, (None, 0), &format!("{}:", told["pid"]), display, &mut nodes);
    Seen {
        changes: told["changes"].as_u64().unwrap_or_default(),
        is_quiet: false,
        is_shown: nodes.iter().map(|node| node.is("visible")).collect(),
        whole: Tree { nodes },
        display,
        rotation: u64::from(display.right > display.bottom),
        all_windows: true,
        with_hidden: true,
        only_important: false,
    }
}

/// The tree as XPath and the source have it.
fn told(seen: &Seen) -> Tree {
    let mut told = seen.whole.clone();
    told.nodes.iter_mut().for_each(|node| node.attributes.retain(|(name, _)| !ONLY_ASKED.contains(name)));
    told
}

pub fn source(seen: &Seen, bundle: Option<&str>) -> String {
    let mut told = told(seen);
    let app = &mut told.nodes[0];
    let process = app.key.split_once(':').map(|(process, _)| process.to_owned());
    app.attributes.extend(process.map(|process| ("processId", process)));
    app.attributes.extend(bundle.map(|bundle| ("bundleId", bundle.to_owned())));
    told.source_in("AppiumAUT")
}

/// What of an element a finger can touch.
pub fn visible(seen: &Seen, node: usize) -> Area {
    let nodes = &seen.whole.nodes;
    let around = seen.whole.around(node).filter(|outer| *outer == 0 || CLIPS.contains(&kind(&nodes[*outer])));
    let area = around.fold(nodes[node].area, |area, outer| area.within(&nodes[outer].area));
    if area.is_empty() { nodes[node].area } else { area }
}

fn within(node: &Node, from: usize) -> Node {
    Node { parent: node.parent.and_then(|parent| parent.checked_sub(from)), end: node.end - from, ..node.clone() }
}

/// The elements that a locator leads to.
pub fn find(seen: &Seen, using: &str, value: &str, around: Option<usize>) -> Result<Vec<usize>> {
    let nodes = &seen.whole.nodes;
    // By its name, its class or a predicate, an element is also found in itself.
    let range = || around.map_or(0..nodes.len(), |outer| outer..nodes[outer].end);
    Ok(match using {
        "id" | "name" | "accessibility id" => range().filter(|node| nodes[*node].get("name") == Some(value)).collect(),
        "class name" => range().filter(|node| nodes[*node].name == value).collect(),
        "xpath" => {
            // For a path, an element is a document of its own.
            let from = around.unwrap_or(0);
            let told = Tree { nodes: told(seen).nodes[from..nodes[from].end].iter().map(|node| within(node, from)).collect() };
            xpath::find(&told, value, None, false)?.into_iter().map(|node| node + from).collect()
        }
        "-ios predicate string" => {
            let predicate = predicate::read(value, known)?;
            range().filter(|node| predicate.fits(&nodes[*node])).collect()
        }
        "-ios class chain" => predicate::follow(&seen.whole, value, around.unwrap_or(0), known)?,
        other => return Err(Failure::selector(format!("the locator strategy `{other}` is not supported for iOS"))),
    })
}

/// Whether a locator looks at what only the system itself knows.
pub fn asks_about(using: &str, value: &str) -> bool {
    let value = value.to_lowercase();
    !["id", "name", "accessibility id", "class name"].contains(&using)
        && (value.contains("visible") || value.contains("accessible"))
}

/// What the source calls an attribute that also has other names.
pub fn known(name: &str) -> Option<&'static str> {
    const SAME: &[&str] = &[
        "type",
        "value",
        "name",
        "label",
        "enabled",
        "visible",
        "x",
        "y",
        "width",
        "height",
        "index",
        "selected",
        "focused",
        "accessible",
        "traits",
    ];
    Some(match name {
        "wdType" | "className" => "type",
        "wdValue" => "value",
        "wdName" => "name",
        "wdLabel" => "label",
        "wdEnabled" | "isEnabled" => "enabled",
        "wdVisible" | "isVisible" => "visible",
        "wdSelected" | "isSelected" => "selected",
        "wdIndex" => "index",
        "wdAccessible" | "isAccessible" => "accessible",
        "wdTraits" => "traits",
        "placeholderValue" | "wdPlaceholderValue" => "placeholderValue",
        other => SAME.iter().copied().find(|known| *known == other)?,
    })
}

pub fn attribute(seen: &Seen, node: usize, name: &str) -> Result<Value> {
    let known = known(name)
        .ok_or_else(|| Failure::new(Kind::UnknownCommand, format!("the attribute `{name}` is not known for iOS yet")))?;
    let value = seen.whole.nodes[node].get(known);
    // As a number these two are a no and a yes for Appium.
    Ok(match (known, value) {
        ("index", Some("0")) => "false".into(),
        ("index", Some("1")) => "true".into(),
        ("accessible", None) => return Err(Failure::new(Kind::UnknownCommand, "this iOS does not tell what is accessible")),
        _ => value.into(),
    })
}

/// Where to tap an element of which `area` can be seen, and for how many milliseconds.
pub fn tap(seen: &Seen, node: usize, area: Area) -> ((f64, f64), f64) {
    /// The widest that iOS draws a switch.
    const SWITCH: f64 = 64.0;
    let nodes = &seen.whole.nodes;
    let is_switch = |node: &Node| matches!(kind(node), "Switch" | "Toggle");
    if !is_switch(&nodes[node]) {
        return (area.middle(), 0.0);
    }
    // One that is given more room stays at the beginning of it, and feels nothing beside itself.
    let is_alone = !nodes[node + 1..nodes[node].end].iter().any(is_switch);
    let right = if is_alone { area.right.min(area.left + SWITCH) } else { area.right };
    // And a quick finger may not turn it.
    (Area { right, ..area }.middle(), 300.0)
}

/// The place and the size of an element in whole points, as its attributes have them.
pub fn rect(node: &Node, sides: &[&str]) -> Value {
    let side = |name: &str| node.get(name).and_then(|side| side.parse::<i64>().ok()).unwrap_or_default();
    sides.iter().map(|name| ((*name).to_owned(), side(name).into())).collect::<Map<_, _>>().into()
}

/// What an element says: its value, or else its label.
pub fn words(node: &Node) -> &str {
    node.get("value").or(node.get("label")).unwrap_or_default()
}

/// What someone wrote into a field, and not what it says while it is empty.
fn written(node: &Node) -> &str {
    node.get("value").filter(|value| node.get("placeholderValue") != Some(value)).unwrap_or_default()
}

pub fn setting(name: &str) -> Result<()> {
    if name == "waitForIdleTimeout" {
        return Ok(());
    }
    Err(Failure::argument(format!("the setting `{name}` is not supported for iOS yet")))
}

/// What the keyboard types for a key that WebDriver has no text for.
fn special(character: char) -> Result<Option<&'static str>> {
    Ok(Some(match character {
        '\u{e000}' => return Ok(None),
        '\n' | '\u{e006}' | '\u{e007}' => "\r",
        '\u{e003}' => "\u{8}",
        '\u{e004}' => "\t",
        '\u{e00d}' => " ",
        other => {
            return Err(Failure::new(Kind::UnsupportedOperation, format!("there is no key for U+{:04X} yet", u32::from(other))));
        }
    }))
}

fn unknown(name: &str) -> Failure {
    Failure::new(Kind::UnknownCommand, format!("`{name}` is not supported by EveryTest for iOS yet"))
}

/// Capabilities that only say how Appium sets itself up, or are for others.
const NOT_NEEDED: &[&str] = &[
    "automationName",
    "derivedDataPath",
    "isHeadless",
    "mjpegServerPort",
    "platformVersion",
    "showIOSLog",
    "showXcodeLog",
    "simulatorStartupTimeout",
    "skipLogCapture",
    "updatedWDABundleId",
    "useNewWDA",
    "usePrebuiltWDA",
    "wdaConnectionTimeout",
    "wdaLaunchTimeout",
    "wdaLocalPort",
    "wdaStartupRetries",
    "wdaStartupRetryInterval",
    "xcodeOrgId",
    "xcodeSigningId",
];

/// Those that do something here.
const KNOWN: &[&str] =
    &["app", "autoLaunch", "bundleId", "deviceName", "newCommandTimeout", "noReset", "platformName", "settings", "udid"];

/// What the plugin opens a session with.
pub fn options(wanted: &Map<String, Value>, devices: usize) -> Result<Value> {
    let refuse = |why: String| Err(Failure::new(Kind::SessionNotCreated, why));
    let named = |name: &str| wanted.get(name).and_then(Value::as_str);
    if let Some(name) = named("automationName")
        && !name.eq_ignore_ascii_case("xcuitest")
    {
        return refuse(format!("the automationName `{name}` is not supported for iOS; XCUITest is"));
    }
    let missing: HashSet<_> = wanted
        .iter()
        // False is what they are without being told.
        .filter(|(_, value)| **value != Value::Bool(false))
        .map(|(name, _)| name.split_once('[').map_or(&**name, |(start, _)| start))
        .filter(|name| !KNOWN.contains(name) && !NOT_NEEDED.contains(name))
        .collect();
    if !missing.is_empty() {
        let mut missing: Vec<_> = missing.into_iter().collect();
        missing.sort_unstable();
        return refuse(format!("these capabilities are not supported for iOS yet: {}", missing.join(", ")));
    }
    let mut options = json!({
        "devices": devices,
        "keepData": wanted.get("noReset") == Some(&Value::Bool(true)),
        "waits": wanted.get("autoLaunch") == Some(&Value::Bool(false)),
    });
    for (theirs, ours) in [("app", "app"), ("udid", "udid"), ("deviceName", "device")] {
        // A simulator that is named by its id needs no other name.
        if let Some(value) =
            named(theirs).filter(|value| *value != "auto" && !(theirs == "deviceName" && named("udid").is_some()))
        {
            options[ours] = value.into();
        }
    }
    if let Some(bundle) = named("bundleId").filter(|_| named("app").is_none()) {
        options["bundleId"] = bundle.into();
    }
    // `start_what_is_there` does it.
    if options.get("bundleId").is_some() || options["keepData"] == true {
        options["waits"] = true.into();
    }
    Ok(options)
}

impl Session {
    /// An app that no file is given for loses what it stored and starts anew, unless `noReset` is set.
    async fn start_what_is_there(&mut self, wanted: &Map<String, Value>) -> Result<()> {
        let is_kept = wanted.get("noReset") == Some(&Value::Bool(true));
        let Some(bundle) = self.package.clone().filter(|_| is_kept || !wanted.contains_key("app")) else {
            return Ok(());
        };
        if !is_kept {
            // What belongs to iOS cannot be installed anew.
            let how = if bundle.starts_with("com.apple.") { "stop" } else { "clearData" };
            self.act(how, bundle.clone().into()).await?;
        }
        if wanted.get("autoLaunch") != Some(&Value::Bool(false)) {
            self.act("launch", json!({ "package": bundle, "stop": !is_kept })).await?;
        }
        Ok(())
    }

    pub async fn begin_on_iphone(&mut self, wanted: &Map<String, Value>) -> Result<()> {
        if wanted.get("noReset") == Some(&Value::Bool(true)) {
            self.act("letStay", Value::Null).await?;
        }
        let about = self.act("about", Value::Null).await?;
        self.package = about["bundle"].as_str().map(ToOwned::to_owned);
        self.start_what_is_there(wanted).await?;
        for (name, value) in wanted {
            if let Some(name) = name.strip_prefix("settings[").and_then(|name| name.strip_suffix(']')) {
                self.set(&json!({ name: value }))?;
            }
        }
        if let Some(settings) = wanted.get("settings") {
            self.set(settings)?;
        }
        let told = wanted.iter().filter(|(name, _)| *name != "platformName");
        let mut told: Map<_, _> = told.map(|(name, value)| (format!("appium:{name}"), value.clone())).collect();
        let more = json!({
            "platformName": "iOS",
            "appium:automationName": "XCUITest",
            "appium:platformVersion": about["version"],
            "appium:deviceName": about["model"],
            "appium:udid": about["udid"],
            "appium:bundleId": self.package,
        });
        told.extend(more.as_object().cloned().unwrap_or_default());
        self.capabilities = told.into();
        Ok(())
    }

    /// Asks the system itself what it calls visible and accessible. A row out of sight, for one, is said to be at the top
    /// of its table.
    pub async fn ask_about(&mut self, seen: &mut Seen, nodes: &[usize]) -> Result<()> {
        // A key begins with the number of the process, and the way from the app to the element.
        let way = |key: &str| {
            let way = key.split(' ').next().unwrap_or_default().split('/').skip(2);
            way.filter_map(|position| position.parse::<usize>().ok()).collect::<Vec<_>>()
        };
        let ways: Vec<_> = nodes.iter().map(|node| way(&seen.whole.nodes[*node].key)).collect();
        let told = self.ask(json!({ "do": "tell", "of": ways })).await?;
        for (node, said) in nodes.iter().zip(told.as_array().into_iter().flatten()) {
            let attributes = &mut seen.whole.nodes[*node].attributes;
            let Some(place) = attributes.iter().position(|(name, _)| *name == "visible") else { continue };
            if let Some(is) = said["visible"].as_bool() {
                attributes[place].1 = is.to_string();
            }
            if let Some(is) = said["accessible"].as_bool() {
                attributes.insert(place + 1, ("accessible", is.to_string()));
            }
        }
        Ok(())
    }

    pub async fn source_of_iphone(&mut self) -> Result<String> {
        let mut seen = self.settled().await?;
        let all: Vec<_> = (0..seen.whole.nodes.len()).collect();
        self.ask_about(&mut seen, &all).await?;
        Ok(source(&seen, self.package.as_deref()))
    }

    /// What is there once the app has come to rest.
    pub async fn settled_iphone(&mut self, patience: u64) -> Result<Seen> {
        let end = Instant::now() + Duration::from_millis(patience);
        loop {
            let mut now = self.look().await?;
            let is_over = Instant::now() >= end;
            if !is_over {
                let changes = self.ask(json!({ "do": "wait", "since": now.changes, "limit": QUIET_FOR })).await?;
                now.is_quiet = changes.as_u64() == Some(now.changes);
            }
            if now.is_quiet || is_over {
                return Ok(now);
            }
        }
    }

    pub async fn play_on_iphone(&mut self, gesture: &Gesture) -> Result<bool> {
        for path in gesture.paths()? {
            self.ask(json!({ "do": "touch", "path": path, "held": 0 })).await?;
        }
        self.did();
        Ok(true)
    }

    pub async fn type_on_iphone(&mut self, text: &str) -> Result<()> {
        let is_special = |character: char| ('\u{e000}'..='\u{e05d}').contains(&character) || character == '\n';
        let mut keys = String::new();
        for character in text.chars() {
            if is_special(character) {
                keys.push_str(special(character)?.unwrap_or_default());
            } else {
                keys.push(character);
            }
        }
        if !keys.is_empty() {
            self.ask(json!({ "do": "type", "text": keys })).await?;
        }
        self.did();
        Ok(())
    }

    /// Types behind what is in a field.
    pub async fn write_on_iphone(&mut self, id: &str, text: &str) -> Result<()> {
        let (seen, node) = self.element(id).await?;
        if FIELDS.contains(&kind(&seen.whole.nodes[node])) {
            self.focus(id).await?;
        } else {
            // It may be a part of a field, or no field at all, which Appium does not mind.
            self.tap(id).await?;
        }
        self.type_on_iphone(text).await
    }

    pub async fn clear_on_iphone(&mut self, id: &str) -> Result<()> {
        /// So many taps select a whole paragraph.
        const SELECTS_ALL: u32 = 4;
        let mut is_first = true;
        let end = Instant::now() + REACTS_WITHIN;
        loop {
            let (seen, node) = self.element(id).await?;
            if written(&seen.whole.nodes[node]).is_empty() {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(Failure::new(Kind::InvalidElementState, "the field keeps what is in it"));
            }
            self.focus(id).await?;
            // The cursor may be anywhere, so all is selected first: with the finger, as keys with Command hide the keyboard.
            if is_first && kind(&seen.whole.nodes[node]) != "TextView" {
                let (seen, node) = self.reach(id).await?;
                let at = visible(&seen, node).middle();
                self.play_on_iphone(&Gesture::tap(at, SELECTS_ALL, 0.0)).await?;
            } else {
                self.ask(json!({ "do": "key", "key": "a", "modifiers": 1 << 4 })).await?;
            }
            is_first = false;
            self.type_on_iphone("\u{e003}").await?;
        }
    }

    async fn focus(&mut self, id: &str) -> Result<()> {
        let (seen, node) = self.element(id).await?;
        if seen.whole.nodes[node].is("focused") {
            return Ok(());
        }
        self.tap(id).await?;
        let end = Instant::now() + REACTS_WITHIN;
        loop {
            let (seen, node) = self.element(id).await?;
            if seen.whole.nodes[node].is("focused") {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(Failure::new(Kind::InvalidElementState, "the element does not take the keyboard"));
            }
            sleep(Duration::from_millis(20)).await;
        }
    }

    pub async fn execute_on_iphone(&mut self, name: &str, arguments: &Value) -> Result<Value> {
        let bundle = || text(arguments, "bundleId");
        let only = |known: &[&str]| {
            let other =
                arguments.as_object().into_iter().flatten().find(|(name, value)| !known.contains(&&***name) && !value.is_null());
            other.map_or(Ok(()), |(other, _)| Err(Failure::argument(format!("`mobile: {name}` does not support {other} yet"))))
        };
        match name {
            "activateApp" => {
                only(&["bundleId"])?;
                self.act("launch", json!({ "package": bundle()?, "stop": false })).await?;
                self.did();
                Ok(Value::Null)
            }
            "terminateApp" => {
                // How long to wait for it changes nothing about what is done.
                only(&["bundleId", "timeout"])?;
                let was_there = self.act("isRunning", bundle()?.into()).await?;
                if was_there == true {
                    self.act("stop", bundle()?.into()).await?;
                    self.did();
                    if self.act("isRunning", bundle()?.into()).await? == true {
                        return Err(Failure::unknown(format!("{} does not end", bundle()?)));
                    }
                }
                Ok(was_there)
            }
            other => Err(unknown(&format!("mobile: {other}"))),
        }
    }

    pub async fn answer_on_iphone(&mut self, method: &str, path: &[&str], body: &Value) -> Result<Value> {
        match (method, path) {
            ("POST", ["keys"]) => {
                let keys = body["value"].as_array().map(|parts| parts.iter().filter_map(Value::as_str).collect::<String>());
                self.type_on_iphone(&keys.unwrap_or_default()).await.map(|()| Value::Null)
            }
            ("POST", ["appium", "device", device @ ("activate_app" | "terminate_app")]) => {
                let name = if *device == "activate_app" { "activateApp" } else { "terminateApp" };
                let bundle = body["bundleId"].as_str().or(body["appId"].as_str());
                self.execute_on_iphone(name, &json!({ "bundleId": bundle })).await
            }
            _ => Err(unknown(&format!("{method} /{}", path.join("/")))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shop() -> Seen {
        let button = |label: &str, top: u32| json!({ "type": 9, "traits": 1, "label": label, "box": [10, top, 110, top + 40] });
        seen(&json!({ "pid": 7, "changes": 3, "root": {
            "type": 2, "label": "Shop", "box": [0, 0, 390, 844], "children": [{
                "type": 4, "box": [0, 0, 390, 844], "children": [
                    { "type": 49, "id": "item", "hint": "What to buy", "value": "What to buy", "box": [10, 60, 300, 100], "focus": true },
                    { "type": 40, "id": "urgent", "label": "Urgent", "value": "1", "box": [10, 110, 300, 150] },
                    { "type": 9, "traits": 1 << 8 | 1, "id": "add", "label": "Add", "box": [10, 160, 110, 200] },
                    { "type": 26, "box": [0, 200, 390, 400], "children": [
                        { "type": 75, "box": [0, 200, 390, 300], "children": [{ "type": 48, "label": "Milk & <eggs>", "box": [10, 210, 200, 240] }] },
                        button("Delete", 350), button("Delete", 380), button("Delete", 500),
                    ] },
                ],
            }],
        } }))
    }

    fn names(seen: &Seen, using: &str, value: &str) -> Vec<usize> {
        find(seen, using, value, None).unwrap()
    }

    #[test]
    fn finds_by_every_strategy() {
        let shop = shop();
        for using in ["id", "name", "accessibility id"] {
            assert_eq!(names(&shop, using, "add"), [4]);
            // What has an identifier is not called by its label.
            assert!(names(&shop, using, "Add").is_empty());
        }
        assert_eq!(names(&shop, "class name", "XCUIElementTypeButton"), [4, 8, 9, 10]);
        assert_eq!(names(&shop, "xpath", "//XCUIElementTypeTable//XCUIElementTypeButton[@visible='true'][2]"), [9]);
        assert_eq!(
            names(&shop, "-ios predicate string", "type == 'XCUIElementTypeButton' AND label CONTAINS[c] 'del' AND visible == 1"),
            [8, 9]
        );
        assert_eq!(names(&shop, "-ios class chain", "**/XCUIElementTypeTable/XCUIElementTypeButton[-1]"), [10]);
        assert_eq!(names(&shop, "-ios class chain", "**/XCUIElementTypeCell[$label BEGINSWITH 'Milk'$]"), [6]);
        assert_eq!(find(&shop, "class name", "XCUIElementTypeButton", Some(5)).unwrap(), [8, 9, 10]);
        assert_eq!(find(&shop, "xpath", "//XCUIElementTypeButton", Some(5)).unwrap(), [8, 9, 10]);
        assert_eq!(find(&shop, "accessibility id", "add", Some(4)).unwrap(), [4]);
        assert_eq!(find(&shop, "class name", "XCUIElementTypeButton", Some(4)).unwrap(), [4]);
        assert!(find(&shop, "-android uiautomator", "new UiSelector()", None).is_err());
    }

    #[test]
    fn tells_what_an_element_says() {
        let shop = shop();
        let attribute = |node, name| attribute(&shop, node, name).unwrap();
        assert_eq!(attribute(2, "value"), "What to buy");
        assert_eq!(written(&shop.whole.nodes[2]), "");
        assert_eq!(attribute(3, "value"), "1");
        assert_eq!(attribute(4, "enabled"), "false");
        assert_eq!(attribute(4, "value"), Value::Null);
        assert_eq!(words(&shop.whole.nodes[4]), "Add");
        assert_eq!(attribute(10, "visible"), "false");
        assert!(super::attribute(&shop, 4, "accessible").is_err());
        assert_eq!(attribute(0, "index"), "false");
        assert_eq!(attribute(4, "traits"), "NotEnabled, Button");
    }

    #[test]
    fn taps_a_wide_switch_where_it_is_drawn() {
        let shop = shop();
        assert_eq!(tap(&shop, 3, visible(&shop, 3)), ((42.0, 130.0), 300.0));
        assert_eq!(tap(&shop, 4, visible(&shop, 4)), ((60.0, 180.0), 0.0));
    }

    #[test]
    fn tells_places_in_whole_points() {
        let seen = seen(&json!({ "pid": 7, "root": { "type": 2, "box": [16, 213.33, 386, 243.33] } }));
        let whole = rect(&seen.whole.nodes[0], &["x", "y", "width", "height"]);
        assert_eq!(whole, json!({ "x": 16, "y": 213, "width": 370, "height": 31 }));
    }

    #[test]
    fn touches_only_what_can_be_seen() {
        let shop = shop();
        let area = visible(&shop, 9);
        assert_eq!((area.top, area.bottom), (380.0, 400.0));
        assert_eq!(shop.whole.nodes[9].area.bottom, 420.0);
    }

    #[test]
    fn writes_the_source_without_what_it_does_not_tell() {
        let source = source(&shop(), Some("org.everytest.shop"));
        assert!(source.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<AppiumAUT>\n  <XCUIElementTypeApplication "));
        assert!(source.contains("bundleId=\"org.everytest.shop\""));
        assert!(
            source.contains("<XCUIElementTypeStaticText type=\"XCUIElementTypeStaticText\" value=\"Milk &amp; &lt;eggs&gt;\"")
        );
        assert!(source.contains("placeholderValue=\"What to buy\""));
        assert!(!source.contains("focused"));
    }

    #[test]
    fn names_what_it_does_not_support() {
        let wanted = json!({ "platformName": "iOS", "automationName": "XCUITest", "autoAcceptAlerts": true, "language": "de", "fullReset": false });
        let failure = options(wanted.as_object().unwrap(), 1).unwrap_err();
        assert!(failure.message.ends_with(": autoAcceptAlerts, language"), "{}", failure.message);
        let wanted = json!({ "platformName": "iOS", "app": "Shop.app", "deviceName": "iPhone 16", "noReset": true });
        let options = options(wanted.as_object().unwrap(), 2).unwrap();
        assert_eq!(options, json!({ "devices": 2, "keepData": true, "waits": true, "app": "Shop.app", "device": "iPhone 16" }));
    }
}
