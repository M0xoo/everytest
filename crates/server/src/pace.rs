//! How often a key may read in a minute.
//!
//! It is counted in the storage, as a server may be many at once, or a new one for each request.

use everytest_protocol::{PluginError, storage::Change};
use hyper::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::{
    accounts::{Accounts, now},
    secret::hash,
    store::{changed, new},
};

const MINUTE: u64 = 60;
/// How often counting is tried while others count for the same key.
const TRIES: usize = 20;

#[derive(Default, Serialize, Deserialize)]
struct Count {
    asked: u32,
}

/// What a key still has in this minute.
pub struct Pace {
    most: u32,
    /// Missing if it has asked too often.
    left: Option<u32>,
    /// In how many seconds the next minute begins.
    pub next: u64,
}

impl Pace {
    fn new(most: u32, asked: u32, now: u64) -> Self {
        Self { most, left: most.checked_sub(asked), next: MINUTE - now % MINUTE }
    }

    pub fn is_over(&self) -> bool {
        self.left.is_none()
    }

    pub fn tell(&self, headers: &mut HeaderMap) {
        headers.insert("ratelimit-limit", self.most.into());
        headers.insert("ratelimit-remaining", self.left.unwrap_or_default().into());
        headers.insert("ratelimit-reset", self.next.into());
        if self.is_over() {
            headers.insert("retry-after", self.next.into());
        }
    }
}

impl Accounts {
    /// Counts that this key reads once more.
    pub async fn pace(&self, secret: &str) -> Result<Pace, PluginError> {
        let most = self.limits.requests;
        let now = now();
        let minute = now / MINUTE;
        let entry = format!("pace/{}/{minute}", hash(secret));
        let mut asked = 0;
        for _ in 0..TRIES {
            let found = self.store.read::<Count>(entry.clone()).await?;
            asked = found.as_ref().map_or(0, |count| count.value.asked) + 1;
            if asked > most {
                break;
            }
            let count = Count { asked };
            let expires = Some((minute + 2) * MINUTE);
            let change = match found {
                Some(found) => Change { expires, ..changed(entry.clone(), found.version, &count) },
                None => new(entry.clone(), &count, expires),
            };
            if self.store.write(vec![change]).await? {
                break;
            }
        }
        Ok(Pace::new(most, asked, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_left_until_the_next_minute() {
        let told = |asked, now| {
            let mut headers = HeaderMap::new();
            Pace::new(3, asked, now).tell(&mut headers);
            ["ratelimit-limit", "ratelimit-remaining", "ratelimit-reset", "retry-after"]
                .map(|name| headers.get(name).map_or("", |value| value.to_str().unwrap()).to_owned())
        };
        assert_eq!(told(1, 60), ["3", "2", "60", ""]);
        assert_eq!(told(3, 119), ["3", "0", "1", ""]);
        assert_eq!(told(4, 90), ["3", "0", "30", "30"]);
    }
}
