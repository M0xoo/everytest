//! Puts the events of a request in order. What it carried on the wire is told on a line of its own, which may be late: after
//! the answer is complete, or after the request that a redirect led to, which has the same id.

use std::{collections::HashMap, mem, time::Duration};

use serde::Deserialize;
use tokio::time::Instant;

use crate::cdp::Event;

/// How long to wait for headers that were announced. They are late by milliseconds.
const PATIENCE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Order {
    exchanges: HashMap<String, Exchange>,
}

/// A request with one answer.
#[derive(Default)]
struct Exchange {
    has_begun: bool,
    has_sent: bool,
    has_received: bool,
    /// The browser said that it will tell the headers of the answer.
    is_announced: bool,
    is_cached: bool,
    /// What has to wait, and since when.
    held: Vec<Event>,
    since: Option<Instant>,
}

impl Order {
    /// Takes in an event, and gives those whose turn it is.
    pub fn hear(&mut self, event: Event) -> Vec<Event> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct About {
            request_id: String,
        }

        if !event.method.starts_with("Network.") {
            return vec![event];
        }
        let Ok(About { request_id }) = event.parse() else { return vec![event] };
        let exchange = self.exchanges.entry(request_id.clone()).or_default();
        let mut next = Vec::new();
        exchange.held.push(event);
        loop {
            let before = next.len();
            let mut is_blocked = false;
            for event in mem::take(&mut exchange.held) {
                // Only headers may overtake.
                let is_late = event.method.ends_with("ExtraInfo");
                if (is_late || !is_blocked) && exchange.accepts(&event) {
                    next.push(event);
                } else {
                    is_blocked |= !is_late;
                    exchange.held.push(event);
                }
            }
            if next.len() == before {
                break;
            }
        }
        exchange.since = (!exchange.held.is_empty()).then(|| exchange.since.unwrap_or_else(Instant::now));
        if exchange.held.is_empty() && !exchange.has_begun {
            self.exchanges.remove(&request_id);
        }
        next
    }

    /// Whether everything that happened until `then` is told. Headers alone keep nobody waiting.
    pub fn is_told(&self, then: Instant) -> bool {
        let mut behind = self.exchanges.values().filter(|exchange| exchange.since.is_some_and(|since| since <= then));
        !behind.any(|exchange| exchange.held.iter().any(|event| !event.method.ends_with("ExtraInfo")))
    }

    /// When to stop waiting, if anything waits.
    pub fn deadline(&self) -> Option<Instant> {
        self.exchanges.values().filter_map(|exchange| exchange.since).min().map(|since| since + PATIENCE)
    }

    /// Gives what has waited for too long.
    pub fn overdue(&mut self, now: Instant) -> Vec<Event> {
        let late = self.exchanges.extract_if(|_, exchange| exchange.since.is_some_and(|since| since + PATIENCE <= now));
        late.flat_map(|(_, exchange)| exchange.held).collect()
    }
}

impl Exchange {
    /// Whether it is the turn of `event`.
    fn accepts(&mut self, event: &Event) -> bool {
        #[derive(Default, Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        struct Announced {
            has_extra_info: bool,
            redirect_has_extra_info: bool,
        }

        let announced: Announced = event.parse().unwrap_or_default();
        match event.method.as_str() {
            "Network.requestWillBeSentExtraInfo" => self.has_begun && !mem::replace(&mut self.has_sent, true),
            "Network.responseReceivedExtraInfo" => self.has_begun && !mem::replace(&mut self.has_received, true),
            "Network.requestWillBeSent" => {
                self.is_announced |= announced.redirect_has_extra_info;
                let is_next = !self.is_waiting();
                if is_next {
                    let held = mem::take(&mut self.held);
                    *self = Self { has_begun: true, held, since: self.since, ..Self::default() };
                }
                is_next
            }
            "Network.requestServedFromCache" => {
                self.is_cached = true;
                true
            }
            "Network.responseReceived" => {
                self.is_announced = announced.has_extra_info && !self.is_cached;
                true
            }
            "Network.loadingFinished" | "Network.loadingFailed" => {
                let is_next = !self.is_waiting();
                self.has_begun &= !is_next;
                is_next
            }
            _ => true,
        }
    }

    fn is_waiting(&self) -> bool {
        self.is_announced && !self.has_received
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, value::to_raw_value};

    use super::*;

    fn event(name: &str, more: serde_json::Value) -> Event {
        let mut params = json!({ "requestId": "1" });
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        Event { session: String::new(), method: format!("Network.{name}"), params: Some(to_raw_value(&params).unwrap()) }
    }

    fn names(events: Vec<Event>) -> Vec<String> {
        events.into_iter().map(|event| event.method["Network.".len()..].to_owned()).collect()
    }

    #[test]
    fn a_request_is_over_once_its_headers_are_known() {
        let mut order = Order::default();
        assert_eq!(names(order.hear(event("requestWillBeSent", json!({})))), ["requestWillBeSent"]);
        assert_eq!(names(order.hear(event("responseReceived", json!({ "hasExtraInfo": true })))), ["responseReceived"]);
        assert!(order.hear(event("loadingFinished", json!({}))).is_empty());
        assert_eq!(names(order.hear(event("requestWillBeSentExtraInfo", json!({})))), ["requestWillBeSentExtraInfo"]);
        let last = order.hear(event("responseReceivedExtraInfo", json!({})));
        assert_eq!(names(last), ["responseReceivedExtraInfo", "loadingFinished"]);
        assert!(order.exchanges.is_empty());
    }

    #[test]
    fn headers_stay_with_their_own_request() {
        let mut order = Order::default();
        order.hear(event("requestWillBeSent", json!({})));
        order.hear(event("requestWillBeSentExtraInfo", json!({})));
        assert!(order.hear(event("requestWillBeSent", json!({ "redirectHasExtraInfo": true }))).is_empty());
        assert!(order.hear(event("responseReceived", json!({}))).is_empty());
        assert_eq!(
            names(order.hear(event("responseReceivedExtraInfo", json!({})))),
            ["responseReceivedExtraInfo", "requestWillBeSent", "responseReceived"]
        );
        // The next one's headers may also be early.
        order.hear(event("requestWillBeSentExtraInfo", json!({})));
        order.hear(event("responseReceivedExtraInfo", json!({})));
        assert!(order.hear(event("requestWillBeSentExtraInfo", json!({}))).is_empty());
        let next = order.hear(event("requestWillBeSent", json!({ "redirectHasExtraInfo": true })));
        assert_eq!(names(next), ["requestWillBeSent", "requestWillBeSentExtraInfo"]);
    }

    #[test]
    fn nothing_waits_for_long_or_without_a_reason() {
        let mut order = Order::default();
        order.hear(event("requestWillBeSent", json!({})));
        order.hear(event("responseReceived", json!({})));
        assert_eq!(names(order.hear(event("loadingFinished", json!({})))), ["loadingFinished"]);
        assert_eq!(order.deadline(), None);

        order.hear(event("requestWillBeSent", json!({})));
        order.hear(event("responseReceived", json!({ "hasExtraInfo": true })));
        let before = Instant::now();
        order.hear(event("loadingFinished", json!({})));
        assert!(order.is_told(before) && !order.is_told(Instant::now()));
        let deadline = order.deadline().unwrap();
        assert!(order.overdue(deadline - PATIENCE).is_empty());
        assert_eq!(names(order.overdue(deadline)), ["loadingFinished"]);
        assert!(order.is_told(Instant::now()));
        assert_eq!(order.deadline(), None);
    }
}
