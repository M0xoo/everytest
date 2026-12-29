//! What plugins that drive browsers have in common.

pub mod keys;
pub mod params;
pub mod picture;
pub mod socket;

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
