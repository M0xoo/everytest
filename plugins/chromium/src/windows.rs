//! What happens in a session without its asking: windows that its pages open or close, and files they download.

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use everytest_plugin_sdk::{Events, to_json};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{
    Pages,
    cdp::{Cdp, Event, Newcomer, News, Service},
    page::Page,
};

pub struct Watch {
    pub cdp: Arc<Cdp>,
    pub events: Events,
    pub pages: Arc<Mutex<Pages>>,
    pub holds_windows: bool,
}

impl Watch {
    pub async fn run(self, mut news: mpsc::UnboundedReceiver<News>) {
        while let Some(news) = news.recv().await {
            match news {
                News::Window(window) => self.welcome(window),
                News::Service(service) => self.meet(service),
                News::Download(event) => drop(self.follow_download(&event)),
            }
        }
    }

    fn emit(&self, event: &str, data: &Value) {
        if let Ok(data) = to_json(data) {
            self.events.emit(event, data);
        }
    }

    /// The window waits until the engine has said how it is to be set up, if the engine wants to.
    fn welcome(&self, Newcomer { target, session, opener }: Newcomer) {
        let page = Page::waiting(&self.cdp, target, session);
        if !self.holds_windows {
            page.tab.let_go();
        }
        let mut pages = self.pages.lock().unwrap();
        let opener = pages.find(|page| page.target == opener);
        let id = pages.add(page, &self.events);
        if self.holds_windows {
            self.emit("window", &json!({ "page": id, "opener": opener }));
        }
    }

    fn meet(&self, Service { target, session, url }: Service) {
        let worker = Page::service(&self.cdp, target, session);
        let id = self.pages.lock().unwrap().add(worker, &self.events);
        self.emit("service_worker", &json!({ "page": id, "url": url }));
    }

    fn follow_download(&self, event: &Event) -> Option<()> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Begun {
            frame_id: String,
            guid: String,
            url: String,
            suggested_filename: String,
        }
        #[derive(Deserialize)]
        struct Progress {
            guid: String,
            state: String,
        }
        if event.method == "Browser.downloadWillBegin" {
            let Begun { frame_id, guid, url, suggested_filename } = event.parse().ok()?;
            // Every session hears of every download.
            let mut pages = self.pages.lock().unwrap();
            let page = pages.find(|page| page.tab.state.borrow().frames.contains_key(&frame_id))?;
            pages.downloads.insert(guid.clone());
            let data = json!({ "id": guid, "url": url, "name": suggested_filename });
            self.emit("download", &json!({ "page": page, "data": data }));
        } else {
            let Progress { guid, state } = event.parse().ok()?;
            if state != "inProgress" && self.pages.lock().unwrap().downloads.remove(&guid) {
                self.emit("download_over", &json!({ "id": guid, "completed": state == "completed" }));
            }
        }
        Some(())
    }
}

/// Has the browser keep what the pages of `context` download in `directory`, under names of its own.
pub fn keep_downloads(cdp: &Cdp, context: &str, directory: Option<&Path>) {
    let behavior = json!({
        "behavior": if directory.is_some() { "allowAndName" } else { "deny" },
        "browserContextId": context,
        "downloadPath": directory.unwrap_or(Path::new("/")),
        "eventsEnabled": true,
    });
    drop(cdp.send(None, "Browser.setDownloadBehavior", behavior));
}
