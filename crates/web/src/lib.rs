//! What plugins that drive browsers have in common.

pub mod keys;
pub mod params;
pub mod picture;
pub mod socket;

use everytest_plugin_sdk::phases;

/// Finds elements, waits for them and checks them, inside of every document.
pub const INJECTED: &str = include_str!("injected.js");
/// The world of the scripts that are ours.
pub const WORLD: &str = "everytest";
/// What pages call to reach the test.
pub const BINDING: &str = "__everytest_call";
/// Takes the service workers away. Pages are told that all went well, as Playwright does.
pub const NO_SERVICE_WORKERS: &str = "if (self.ServiceWorkerContainer) ServiceWorkerContainer.prototype.register = async () => {
  console.warn('Service Worker registration blocked by EveryTest');
};";

/// What the time of an action goes on if nothing more exact is known.
pub fn whole(action: &str) -> &'static str {
    match action {
        "goto" | "reload" | "wait_for_load" | "traverse" => phases::LOAD,
        "click" | "hover" | "drag" | "mouse_move" | "mouse_down" | "mouse_up" | "wheel" | "key_down" | "key_up" | "fill"
        | "insert_text" | "press" | "focus" | "blur" | "select_text" | "scroll_into_view" | "select" | "dispatch_event"
        | "set_files" | "tap" | "tap_at" => phases::INPUT,
        "evaluate" => phases::HANDLE,
        "wait_for_function" => phases::CONDITION,
        "rest" => phases::SLEEP,
        "screenshot" | "pdf" | "trace" | "film" | "save_film" => phases::EVIDENCE,
        "new_page" | "begin_page" => phases::START,
        "close_page" => phases::CLOSE,
        _ => phases::ENGINE,
    }
}
