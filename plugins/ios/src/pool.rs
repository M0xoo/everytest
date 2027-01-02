//! The simulators, and which of them are in use.

use std::{
    collections::HashSet,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use everytest_app_sdk::Lock;
use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    sync::{Mutex, Notify},
    time::sleep,
};

use crate::{
    device::{self, Device},
    phone::Phone,
    simctl::{self, Model},
};

const RESTS_AFTER: Duration = Duration::from_secs(60);

/// Which simulator a test asks for.
pub struct Wanted<'a> {
    pub udid: Option<&'a str>,
    /// Like `iPhone 18 Pro`.
    pub model: Option<&'a str>,
    /// How many simulators there may be before no more are started.
    pub at_most: usize,
}

#[derive(Default)]
pub struct Pool {
    state: Mutex<State>,
    returned: Notify,
}

#[derive(Default)]
struct State {
    known: Vec<Arc<Device>>,
    in_use: HashSet<String>,
    starting: usize,
}

impl Pool {
    /// A simulator nobody else uses until it is given back.
    pub async fn take(&self, wanted: &Wanted<'_>) -> Result<Arc<Device>> {
        loop {
            let returned = self.returned.notified();
            if let Some(device) = self.find(wanted).await? {
                return Ok(device);
            }
            returned.await;
        }
    }

    pub async fn give_back(self: &Arc<Self>, device: &Arc<Device>) {
        self.free(device).await;
        if device.phone.is_some() {
            let uses = device.uses.fetch_add(1, Ordering::Relaxed) + 1;
            let (pool, device) = (Arc::clone(self), Arc::clone(device));
            tokio::spawn(async move {
                sleep(RESTS_AFTER).await;
                pool.rest(&device, uses).await;
            });
        }
    }

    async fn free(&self, device: &Device) {
        self.state.lock().await.in_use.remove(&device.udid);
        self.returned.notify_waiters();
    }

    /// Leaves a phone as it was, unless it was used again. The session may wait much longer for the next run.
    async fn rest(&self, device: &Device, uses: u64) {
        let mut state = self.state.lock().await;
        if device.uses.load(Ordering::Relaxed) != uses || !state.in_use.insert(device.udid.clone()) {
            return;
        }
        drop(state);
        device.stop().await;
        self.free(device).await;
    }

    /// The simulator, or nothing if one has to be given back first.
    async fn find(&self, wanted: &Wanted<'_>) -> Result<Option<Arc<Device>>> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        let fits = |device: &&Arc<Device>| match (wanted.udid, wanted.model) {
            (Some(udid), _) => device.is_called(udid),
            (None, _) if !device.is_ours => false,
            (None, model) => model.is_none_or(|model| device.model == model),
        };
        let fitting: Vec<_> = state.known.iter().filter(fits).collect();
        if let Some(device) = fitting.iter().find(|device| !state.in_use.contains(&device.udid)) {
            state.in_use.insert(device.udid.clone());
            return Ok(Some(Arc::clone(device)));
        }
        let most = if wanted.udid.is_some() { 1 } else { wanted.at_most.max(1) };
        if fitting.len() + state.starting >= most {
            return Ok(None);
        }
        state.starting += 1;
        // Others give theirs back in the meantime.
        drop(guard);
        let started = match wanted.udid {
            Some(udid) => theirs(udid).await,
            None => ours(wanted.model).await,
        };
        let mut state = self.state.lock().await;
        state.starting -= 1;
        self.returned.notify_waiters();
        let device = Arc::new(started?);
        state.known.push(Arc::clone(&device));
        state.in_use.insert(device.udid.clone());
        Ok(Some(device))
    }

    /// Shuts the simulators down that were started here.
    pub async fn stop(&self) {
        for device in self.state.lock().await.known.drain(..) {
            device.stop().await;
        }
        device::forget();
    }
}

/// A simulator or a phone that the user has and named.
async fn theirs(udid: &str) -> Result<Device> {
    let known = simctl::simulators().await?;
    let Some(named) = known.into_iter().find(|simulator| simulator.udid == udid) else {
        let phone = Phone::find(udid).await?;
        let nothing =
            || format!("there is no simulator or phone {udid}; see `xcrun simctl list` and `xcrun devicectl list devices`");
        return phone.map(Device::real).ok_or_else(|| PluginError::invalid(nothing()));
    };
    let was_running = named.state == "Booted";
    Device::start(named.udid, named.name, None, !was_running).await
}

/// One that is only there for tests, made when there is none. Those of the user are left alone.
async fn ours(model: Option<&str>) -> Result<Device> {
    let (runtime, model) = choose(model).await?;
    let known = simctl::simulators().await?;
    for number in 1.. {
        let name = format!("EveryTest {number} ({})", model.name);
        // Another run may use it.
        let Some(lock) = Lock::take("simulators", &name)? else { continue };
        let existing =
            known.iter().find(|simulator| simulator.name == name && simulator.device_type_identifier == model.identifier);
        let udid = match existing {
            Some(simulator) => simulator.udid.clone(),
            None => {
                let made = simctl::run(&["create", &name, &model.identifier, &runtime]).await?;
                String::from_utf8_lossy(&made).trim().to_owned()
            }
        };
        return Device::start(udid, model.name, Some(lock), true).await;
    }
    Err(PluginError::internal("too many simulators are in use"))
}

/// The newest iOS that has the model, or the usual iPhone of the newest iOS.
async fn choose(model: Option<&str>) -> Result<(String, Model)> {
    let mut runtimes = simctl::runtimes().await?;
    // Some are only there for a single model.
    runtimes.sort_by_key(|runtime| std::cmp::Reverse(runtime.supported_device_types.len()));
    let fits = |known: &&Model| model.map_or(known.product_family == "iPhone", |model| known.name == model);
    let found = runtimes.iter().find_map(|runtime| Some((runtime, runtime.supported_device_types.iter().find(fits)?)));
    if let Some((runtime, model)) = found {
        return Ok((runtime.identifier.clone(), model.clone()));
    }
    let known: Vec<_> = runtimes.iter().flat_map(|runtime| &runtime.supported_device_types).map(|known| &*known.name).collect();
    Err(PluginError::invalid(match model {
        Some(model) if !known.is_empty() => format!("there is no simulator for \"{model}\"; there is {}", known.join(", ")),
        _ => "Xcode has no iOS to simulate; get one with `xcodebuild -downloadPlatform iOS`".into(),
    }))
}
