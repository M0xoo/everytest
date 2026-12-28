//! What a browser context gets without asking: windows that its pages open, and files they download.

use std::{
    cell::OnceCell,
    env, fs,
    path::PathBuf,
    rc::{Rc, Weak},
};

use everytest_language::Name;
use serde::Deserialize;
use serde_json::{Value as Json, json};
use tokio::sync::Notify;

use super::{
    World,
    browser::{Page, argument, parsed},
    events::page_value,
    steps::record,
    value::{Flow, Host, Local, Stop, Value},
};

/// A window as the plugin tells of it. It waits for [`welcome`].
#[derive(Deserialize)]
pub struct Opened {
    pub page: u64,
    pub opener: Option<u64>,
}

/// Sets a new window up like the other pages of its context, before it loads anything, and tells the test.
pub async fn welcome(world: Rc<World>, page: Rc<Page>, opener: Option<Rc<Page>>) {
    let context = &page.context;
    let calls = page.what_to_prepare(context);
    let begun = page.tell_plugin(&world, "begin_page", json!({ "calls": calls })).await;
    page.is_ready();
    let is_there = begun.map(|begun| parsed::<bool>(begun.as_ref()).unwrap_or_default()).unwrap_or_else(|stop| {
        context.errors.borrow_mut().push(format!("a new window could not be set up: {}", stop.message()));
        false
    });
    // One that is gone before it showed anything was only there for a download.
    if is_there {
        let value = Value::Host(Rc::clone(&page) as _);
        context.tell(&world, "page", &value);
        if let Some(opener) = opener {
            opener.tell(&world, "popup", &value);
        }
    }
}

const REFUSED: &str = "Pass { acceptDownloads: true } when you are creating your browser context.";

/// Where the browser puts what the pages of this worker download.
pub fn downloads_of(world: &World) -> PathBuf {
    env::temp_dir().join(format!("everytest-{}-{}-downloads", std::process::id(), world.line.worker))
}

pub struct Download {
    page: Weak<Page>,
    id: String,
    url: String,
    name: String,
    file: PathBuf,
    is_accepted: bool,
    /// Whether it arrived as a whole, once that is known.
    outcome: OnceCell<bool>,
    is_over: Notify,
}

impl Download {
    pub fn new(world: &World, page: &Rc<Page>, told: &Json) -> Rc<Self> {
        let text = |name: &str| told[name].as_str().unwrap_or_default().to_owned();
        Rc::new(Self {
            page: Rc::downgrade(page),
            file: downloads_of(world).join(text("id")),
            id: text("id"),
            url: text("url"),
            name: text("name"),
            is_accepted: page.context.accepts_downloads(),
            outcome: OnceCell::new(),
            is_over: Notify::new(),
        })
    }

    pub fn is(&self, id: &str) -> bool {
        self.id == id
    }

    pub fn end(&self, is_whole: bool) {
        let _ = self.outcome.set(is_whole);
        self.is_over.notify_waiters();
    }

    /// Deletes the file, which belongs to the context.
    pub fn forget(&self) {
        // There is none when the download failed.
        let _ = fs::remove_file(&self.file);
    }

    async fn is_whole(&self) -> bool {
        loop {
            let over = self.is_over.notified();
            if let Some(is_whole) = self.outcome.get() {
                return *is_whole;
            }
            over.await;
        }
    }

    async fn finished(&self, method: &str) -> Flow<&PathBuf> {
        if !self.is_accepted {
            return Err(Stop::error(format!("download.{method}: {REFUSED}")));
        }
        if self.is_whole().await { Ok(&self.file) } else { Err(Stop::error(format!("download.{method}: canceled"))) }
    }

    async fn save(&self, world: &World, to: &str) -> Flow<()> {
        let to = world.directory.join(to);
        let from = self.finished("saveAs").await?;
        let copied = to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::copy(from, &to).map(drop));
        copied.map_err(|error| Stop::error(format!("download.saveAs: cannot write {}: {error}", to.display())))
    }
}

impl Host for Download {
    fn kind(&self) -> &'static str {
        "download"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
                "url" => self.url.as_str().into(),
                "suggestedFilename" => self.name.as_str().into(),
                "page" => page_value(&self.page),
                "path" => {
                    let path = async { self.finished("path").await.map(|path| path.display().to_string()) };
                    record(&world, || "download.path()".into(), "call", path).await?.into()
                }
                "saveAs" => {
                    let to = argument(&arguments, 0).to_text();
                    record(&world, || format!("download.saveAs('{to}')"), "call", self.save(&world, &to)).await?;
                    Value::Undefined
                }
                "failure" if !self.is_accepted => REFUSED.into(),
                "failure" => {
                    if self.is_whole().await {
                        Value::Null
                    } else {
                        "canceled".into()
                    }
                }
                "cancel" => {
                    if self.outcome.get().is_none()
                        && let Some(page) = self.page.upgrade()
                    {
                        page.tell_plugin(&world, "cancel_download", json!({ "id": self.id })).await?;
                        self.is_whole().await;
                    }
                    Value::Undefined
                }
                "delete" => {
                    self.is_whole().await;
                    self.forget();
                    Value::Undefined
                }
                _ => return Err(Stop::gap(format_args!("download.{method}()"))),
            })
        })
    }
}

/// What scripts can call on a [`Download`].
pub const METHODS: &[&str] = &["cancel", "delete", "failure", "page", "path", "saveAs", "suggestedFilename", "url"];
