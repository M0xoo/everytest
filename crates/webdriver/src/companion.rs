//! What only an app on the phone can do: `companion/` has it, and it is installed by the first command that needs it.

use std::{
    env, fs,
    path::PathBuf,
    process,
    time::{Duration, SystemTime},
};

use base64::{Engine, prelude::BASE64_STANDARD as STANDARD};
use serde_json::{Map, Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::{Instant, sleep},
};

use crate::{
    android::quoted,
    failure::{Failure, Kind, Result},
    session::{Session, text},
};

const APP: &[u8] = include_bytes!("../companion/companion.apk");
const PACKAGE: &str = "org.everytest.companion";
const COMES_WITHIN: Duration = Duration::from_secs(10);

const KEYBOARD: &str = "org.everytest.companion/.Keyboard";
const IS_SHOWN: &str = "dumpsys input_method | grep -q mInputShown=true";
const GIVES_BACK_AT_MOST: usize = 4;

/// What an app may be told that the key of the keyboard for it was pressed, by its number in Android's `EditorInfo`.
const ACTIONS: &[&str] = &["unspecified", "none", "go", "search", "send", "next", "done", "previous"];

/// The file in which the emulator reads what stands in front of its camera.
const POSTERS: &str = "emulator/resources/Toren1BD.posters";

struct Companion {
    lines: BufReader<TcpStream>,
}

impl Companion {
    async fn ask(&mut self, message: Value) -> Result<Value> {
        let gone = |error| Failure::unknown(format!("the companion on the device is gone: {error}"));
        self.lines.get_mut().write_all(format!("{message}\n").as_bytes()).await.map_err(gone)?;
        let mut line = String::new();
        self.lines.read_line(&mut line).await.map_err(gone)?;
        let mut answer: Value = serde_json::from_str(&line).map_err(|error| gone(error.into()))?;
        match answer["error"].as_str() {
            Some(error) => Err(Failure::unknown(error)),
            None => Ok(answer["ok"].take()),
        }
    }
}

/// The number of an action that the client gives by its number or its name.
fn action(given: &Value) -> Result<i64> {
    let named =
        |name: &str| ACTIONS.iter().position(|known| known.eq_ignore_ascii_case(name)).and_then(|at| i64::try_from(at).ok());
    let found = given.as_i64().or_else(|| given.as_str().and_then(|name| named(name).or_else(|| name.parse().ok())));
    found.ok_or_else(|| Failure::argument(format!("`action` has to be a number or one of {}, not {given}", ACTIONS.join(", "))))
}

/// The text that a client may also send as a number or as true or false.
fn typed(given: &Value) -> Result<String> {
    match given {
        Value::String(text) => Ok(text.clone()),
        Value::Number(number) => Ok(number.as_f64().map_or_else(|| number.to_string(), |number| number.to_string())),
        Value::Bool(is) => Ok(is.to_string()),
        _ => Err(Failure::argument("`text` has to be a text")),
    }
}

/// What the emulator is told about the image in front of its camera.
fn posters(wanted: &Value) -> String {
    let side = |of: &str, name: &str, usual: f64| wanted[of][name].as_f64().unwrap_or(usual);
    let sides = |of: &str, usual: f64| format!("{} {} {}", side(of, "x", 0.0), side(of, "y", 0.0), side(of, "z", usual));
    let size = format!("{} {}", side("size", "scaleX", 1.0), side("size", "scaleY", 1.0));
    let (position, rotation) = (sides("position", -1.5), sides("rotation", 0.0));
    format!(
        "poster wall\nsize 2 2\nposition -0.807 0.320 5.316\nrotation 0 -150 0\ndefault poster.png\n\n\
         poster table\nsize {size}\nposition {position}\nrotation {rotation}\n"
    )
}

fn posters_file() -> Option<PathBuf> {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    let named = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].into_iter().filter_map(env::var_os).map(PathBuf::from);
    let usual = ["Library/Android/sdk", "Android/Sdk", "AppData/Local/Android/Sdk"].map(|folder| home.join(folder));
    named.chain(usual).map(|sdk| sdk.join(POSTERS)).find(|file| file.is_file())
}

/// Prepares the emulator for an image in front of its camera, before one is started.
pub fn place_image(wanted: &Map<String, Value>) -> Result<()> {
    let Some(wanted) = wanted.get("injectedImageProperties") else { return Ok(()) };
    let refuse = |why: String| Failure::new(Kind::SessionNotCreated, format!("`appium:injectedImageProperties`: {why}"));
    let file = posters_file().ok_or_else(|| refuse(format!("there is no {POSTERS} in the Android SDK")))?;
    let posters = posters(wanted);
    if fs::read_to_string(&file).is_ok_and(|known| known == posters) {
        return Ok(());
    }
    fs::write(&file, posters).map_err(|error| refuse(format!("cannot write {}: {error}", file.display())))
}

impl Session {
    /// Refuses an emulator that was started before [`place_image`], and so does not know of it.
    pub async fn has_image_place(&self) -> Result<()> {
        let running = self.shell("cut -d. -f1 /proc/uptime").await?;
        let running = Duration::from_secs(running.trim().parse().unwrap_or_default());
        let written = posters_file().and_then(|file| file.metadata().ok()?.modified().ok());
        let started = SystemTime::now().checked_sub(running);
        if written.zip(started).is_some_and(|(written, started)| written > started) {
            let why = "the emulator has to be started again, once, to know where `appium:injectedImageProperties` puts the image";
            return Err(Failure::new(Kind::SessionNotCreated, why));
        }
        Ok(())
    }

    async fn install_companion(&mut self) -> Result<()> {
        if self.has_companion {
            return Ok(());
        }
        let file = env::temp_dir().join(format!("everytest-companion-{}-{}.apk", process::id(), self.phone));
        fs::write(&file, APP).map_err(|error| Failure::unknown(format!("cannot write {}: {error}", file.display())))?;
        let wanted = json!({ "app": file });
        let mut installed = self.act("install", wanted.clone()).await;
        if installed.is_err() {
            // Another build of it has another key.
            self.run(&format!("pm uninstall {PACKAGE}")).await?;
            installed = self.act("install", wanted).await;
        }
        let _ = fs::remove_file(&file);
        installed?;
        self.has_companion = true;
        Ok(())
    }

    /// The companion, which the system has just been told to start.
    async fn companion(&self, port: u16) -> Result<Companion> {
        let end = Instant::now() + COMES_WITHIN;
        loop {
            if let Ok(stream) = TcpStream::connect(("127.0.0.1", port)).await {
                let mut companion = Companion { lines: BufReader::new(stream) };
                if companion.ask(json!({ "do": "greet" })).await.is_ok() {
                    return Ok(companion);
                }
            }
            if Instant::now() >= end {
                return Err(Failure::unknown("the companion did not start on the device"));
            }
            sleep(Duration::from_millis(20)).await;
        }
    }

    async fn forward_companion(&self) -> Result<u16> {
        let port = self.act("forward", "everytest-companion".into()).await?;
        port.as_u64().and_then(|port| port.try_into().ok()).ok_or_else(|| Failure::unknown("the device gave no port"))
    }

    async fn has_keyboard(&self) -> Result<bool> {
        Ok(self.run(IS_SHOWN).await?.2 == 0)
    }

    /// Whether a keyboard comes up and stays: an app may still say that the one before it is hidden, and Android takes that for this one.
    async fn keyboard_stays(&self) -> Result<bool> {
        let stays =
            format!("for turn in $(seq 20); do {IS_SHOWN} && sleep 0.3 && {IS_SHOWN} && exit 0; sleep 0.05; done; exit 1");
        Ok(self.run(&stays).await?.2 == 0)
    }

    /// Has the companion be the keyboard for one request, and answers whether there was a field for it.
    async fn on_keyboard(&mut self, message: Value) -> Result<bool> {
        self.install_companion().await?;
        let usual = self.shell("settings get secure default_input_method").await?;
        let usual = Some(usual.trim()).filter(|usual| !matches!(*usual, "" | "null") && *usual != KEYBOARD);
        let usual = usual.map(|usual| format!("ime set {}", quoted(usual))).unwrap_or_default();
        let port = self.forward_companion().await?;
        let did = self.with_keyboard(port, &usual, message).await;
        let returned = self.shell(&format!("{}; ime disable {KEYBOARD}", if usual.is_empty() { "true" } else { &usual })).await;
        self.act("endForward", port.into()).await?;
        self.did();
        let did = did?;
        returned?;
        Ok(did == true)
    }

    async fn with_keyboard(&self, port: u16, usual: &str, message: Value) -> Result<Value> {
        let was_shown = self.has_keyboard().await?;
        self.shell(&format!("ime enable {KEYBOARD} && ime set {KEYBOARD}")).await?;
        let mut companion = self.companion(port).await?;
        if was_shown && !self.keyboard_stays().await? {
            companion.ask(json!({ "do": "show" })).await?;
            self.keyboard_stays().await?;
        }
        let did = companion.ask(message).await?;
        // What was done may well have hidden it.
        if !was_shown || usual.is_empty() || !self.has_keyboard().await? {
            return Ok(did);
        }
        for _ in 0..GIVES_BACK_AT_MOST {
            self.shell(usual).await?;
            if self.keyboard_stays().await? {
                break;
            }
            self.shell(&format!("ime set {KEYBOARD}")).await?;
            companion.ask(json!({ "do": "show" })).await?;
            self.keyboard_stays().await?;
        }
        Ok(did)
    }

    /// Types like a keyboard on the screen does: the field gets the text, and the app no keys.
    pub async fn type_on_screen(&mut self, given: &Value) -> Result<()> {
        let text = typed(given)?;
        // What has the focus may want nothing but keys.
        if !self.on_keyboard(json!({ "do": "type", "text": text })).await? {
            self.type_keys(&text).await?;
        }
        Ok(())
    }

    pub async fn perform_editor_action(&mut self, given: &Value) -> Result<()> {
        let action = action(given)?;
        if self.on_keyboard(json!({ "do": "act", "action": action })).await? {
            return Ok(());
        }
        Err(Failure::new(Kind::InvalidElementState, "no field that takes text has the focus"))
    }

    pub async fn notifications(&mut self) -> Result<Value> {
        self.install_companion().await?;
        self.shell(&format!("cmd notification allow_listener {PACKAGE}/{PACKAGE}.Notifications")).await?;
        let port = self.forward_companion().await?;
        let told = match self.companion(port).await {
            Ok(mut companion) => companion.ask(json!({ "do": "notifications" })).await,
            Err(failure) => Err(failure),
        };
        self.act("endForward", port.into()).await?;
        told
    }

    /// Puts an image in front of the camera of an emulator.
    pub async fn show_to_camera(&mut self, arguments: &Value) -> Result<()> {
        let image = STANDARD.decode(text(arguments, "payload")?).ok().filter(|image| image.starts_with(b"\x89PNG"));
        let image = image.ok_or_else(|| Failure::argument("the `payload` is no PNG image in base64"))?;
        // The emulator remembers what it has read under a name.
        let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let file = env::temp_dir().join(format!("everytest-camera-{time}.png"));
        fs::write(&file, image).map_err(|error| Failure::unknown(format!("cannot write {}: {error}", file.display())))?;
        self.forget_image();
        self.image = Some(file.clone());
        self.act("showToCamera", json!(file)).await?;
        self.did();
        Ok(())
    }

    pub fn forget_image(&mut self) {
        if let Some(file) = self.image.take() {
            let _ = fs::remove_file(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_actions_of_a_keyboard() {
        assert_eq!(action(&json!("search")).unwrap(), 3);
        assert_eq!(action(&json!("Done")).unwrap(), 6);
        assert_eq!(action(&json!(5)).unwrap(), 5);
        assert!(action(&json!("jump")).is_err());
        assert!(action(&Value::Null).is_err());
    }

    #[test]
    fn types_numbers_as_they_are_read() {
        let told: Vec<_> =
            [json!("a"), json!(1), json!(2.0), json!(2.5), json!(true)].iter().map(|given| typed(given).unwrap()).collect();
        assert_eq!(told, ["a", "1", "2", "2.5", "true"]);
        assert!(typed(&Value::Null).is_err());
    }

    #[test]
    fn places_the_image() {
        let told = posters(&json!({ "size": { "scaleX": 2 }, "position": { "y": 0.5 } }));
        assert!(told.ends_with("poster table\nsize 2 1\nposition 0 0.5 -1.5\nrotation 0 0 0\n"), "{told}");
        assert!(posters(&json!({})).ends_with("size 1 1\nposition 0 0 -1.5\nrotation 0 0 0\n"));
    }
}
