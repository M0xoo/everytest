//! What fingers and keys do, as the action sequences of WebDriver say it.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::{
    failure::{Failure, Result},
    session::ELEMENT,
    tree::Area,
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Down,
    Move,
    Up,
}

/// What a finger does, and how many milliseconds after the first one came down.
#[derive(Debug, Clone, PartialEq)]
struct Event {
    finger: usize,
    kind: Kind,
    at: (f64, f64),
    when: f64,
}

/// Where a finger comes down, and where it goes.
pub type Way = ((f64, f64), (f64, f64));

/// How often a finger that moves says where it is.
const STEP: f64 = 10.0;

/// How much of a long rest a finger still slows down for.
const SLOWING: f64 = 150.0;

/// A gesture, which the helper on the device plays.
#[derive(Debug, Default, PartialEq)]
pub struct Gesture(Vec<Event>);

impl Gesture {
    fn add(&mut self, finger: usize, kind: Kind, at: (f64, f64), when: f64) {
        self.0.push(Event { finger, kind, at, when });
    }

    fn glide(&mut self, finger: usize, from: (f64, f64), to: (f64, f64), begin: f64, takes: f64) {
        let steps = (takes / STEP).ceil().max(1.0);
        for step in 1..=steps as u32 {
            let part = f64::from(step) / steps;
            let at = (from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
            self.add(finger, Kind::Move, at, begin + takes * part);
        }
    }

    /// Touches a place so many times, for a while each.
    pub fn tap(at: (f64, f64), times: u32, held: f64) -> Self {
        /// Between two of a double tap.
        const PAUSE: f64 = 60.0;
        let mut gesture = Self::default();
        for time in 0..times {
            let begin = f64::from(time) * (held + PAUSE);
            gesture.add(0, Kind::Down, at, begin);
            gesture.add(0, Kind::Up, at, begin + held);
        }
        gesture
    }

    /// Moves fingers from one place to another, all at once. One that `rests` at the end flings nothing.
    pub fn slide(fingers: &[Way], held: f64, takes: f64, rests: f64) -> Self {
        let mut gesture = Self::default();
        for (finger, (from, to)) in fingers.iter().enumerate() {
            gesture.add(finger, Kind::Down, *from, 0.0);
            if rests > SLOWING {
                gesture.slow_down(finger, *from, *to, held, takes);
            } else {
                gesture.glide(finger, *from, *to, held, takes);
            }
            // Android guesses where a finger will be, and keeps to its guess until the finger is somewhere else.
            let end = (to.0, to.1 + 0.01);
            if rests > 0.0 {
                gesture.add(finger, Kind::Move, end, held + takes + rests);
            }
            gesture.add(finger, Kind::Up, end, held + takes + rests);
        }
        gesture.sorted()
    }

    /// Like `glide`, but slower and slower at the end. Of a finger that stops at once Android guesses that it goes on, for
    /// up to 8 ms, and then takes that back: a list that was at its start is not there any more.
    fn slow_down(&mut self, finger: usize, from: (f64, f64), to: (f64, f64), begin: f64, takes: f64) {
        /// What is left of the way goes down to a third in this time.
        const SLOWS: f64 = 30.0;
        let slows = SLOWS.min(takes);
        let end = takes + SLOWING;
        let steps = (end / STEP).ceil();
        for step in 1..=steps as u32 {
            let when = end * f64::from(step) / steps;
            let left = 1.0 - when / takes;
            let left = if left > slows / takes { left } else { slows / takes * ((takes - slows - when) / slows).exp() };
            let part = if f64::from(step) < steps { 1.0 - left } else { 1.0 };
            self.add(finger, Kind::Move, (from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part), begin + when);
        }
    }

    fn sorted(mut self) -> Self {
        self.0.sort_by(|one, other| one.when.total_cmp(&other.when));
        self
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// As `[finger, 0 | 1 | 2, x, y, milliseconds]`, where 0 comes down, 1 moves and 2 is lifted.
    pub fn told(&self) -> Value {
        let event = |Event { finger, kind, at, when }: &Event| json!([finger, *kind as u8, at.0, at.1, when.round()]);
        self.0.iter().map(event).collect()
    }
}

impl Gesture {
    /// One path after the other, each from where the finger comes down to where it is lifted, as `[x, y, milliseconds]`.
    pub fn paths(&self) -> Result<Vec<Value>> {
        let mut paths: Vec<Vec<Value>> = Vec::new();
        let mut began = 0.0;
        for Event { finger, kind, at, when } in &self.0 {
            if *finger > 0 {
                return Err(Failure::new(
                    crate::failure::Kind::UnsupportedOperation,
                    "more than one finger is not supported for iOS yet",
                ));
            }
            if *kind == Kind::Down {
                began = *when;
                paths.push(Vec::new());
            }
            if let Some(path) = paths.last_mut() {
                path.push(json!([at.0, at.1, (when - began).round()]));
            }
        }
        Ok(paths.into_iter().map(|path| corners(path).into()).collect())
    }
}

/// A path without the points on the way from one to the next. iOS adds those itself, and loses some that come too fast.
fn corners(path: Vec<Value>) -> Vec<Value> {
    let side = |step: &Value, index: usize| step[index].as_f64().unwrap_or_default();
    let mut kept: Vec<Value> = Vec::new();
    let mut steps = path.into_iter().peekable();
    while let Some(step) = steps.next() {
        let is_on_the_way = kept.last().zip(steps.peek()).is_some_and(|(before, after)| {
            let part = (side(&step, 2) - side(before, 2)) / (side(after, 2) - side(before, 2));
            [0, 1].into_iter().all(|index| {
                let (from, to) = (side(before, index), side(after, index));
                (from + (to - from) * part - side(&step, index)).abs() < 0.5
            })
        });
        if !is_on_the_way {
            kept.push(step);
        }
    }
    kept
}

/// Moves over a part of an area, from its edge. `direction` is where the finger goes.
pub fn across(area: &Area, direction: &str, part: f64) -> Result<Way> {
    let (x, y) = area.middle();
    let (width, height) = ((area.right - area.left) * part, (area.bottom - area.top) * part);
    let (right, bottom) = (area.right - 1.0, area.bottom - 1.0);
    Ok(match direction.to_lowercase().as_str() {
        "up" => ((x, bottom), (x, area.bottom - height)),
        "down" => ((x, area.top), (x, (area.top + height).min(bottom))),
        "left" => ((right, y), (area.right - width, y)),
        "right" => ((area.left, y), ((area.left + width).min(right), y)),
        other => return Err(Failure::argument(format!("the direction has to be up, down, left or right, and not `{other}`"))),
    })
}

/// The elements that sequences begin at, which have to be found first.
pub fn origins(actions: &Value) -> Vec<String> {
    let steps = actions.as_array().into_iter().flatten().flat_map(|source| source["actions"].as_array().into_iter().flatten());
    steps.filter_map(|step| step["origin"][ELEMENT].as_str().map(ToOwned::to_owned)).collect()
}

/// Reads all sequences, which go on at the same time, tick by tick: the gesture, and the keys that are pressed.
pub fn read(actions: &Value, middles: &HashMap<String, (f64, f64)>) -> Result<(Gesture, String)> {
    let sources = actions.as_array().ok_or_else(|| Failure::argument("`actions` has to be a list"))?;
    let steps = |source: &Value| source["actions"].as_array().cloned().unwrap_or_default();
    let ticks = sources.iter().map(|source| steps(source).len()).max().unwrap_or_default();
    let (mut gesture, mut keys) = (Gesture::default(), String::new());
    let mut places = vec![(0.0, 0.0); sources.len()];
    let mut is_down = vec![false; sources.len()];
    let mut now = 0.0;
    for tick in 0..ticks {
        let mut takes: f64 = 0.0;
        for (finger, source) in sources.iter().enumerate() {
            let steps = steps(source);
            let Some(step) = steps.get(tick) else { continue };
            let duration = step["duration"].as_f64().unwrap_or_default().max(0.0);
            let kind = step["type"].as_str().unwrap_or_default();
            match (source["type"].as_str().unwrap_or_default(), kind) {
                (_, "pause") => takes = takes.max(duration),
                ("key", "keyDown" | "keyUp") => {
                    let key = step["value"].as_str().and_then(|value| value.chars().next());
                    let key = key.ok_or_else(|| Failure::argument("a key action needs a `value`"))?;
                    if kind == "keyDown" {
                        keys.push(key);
                    }
                }
                ("pointer", "pointerDown") if !is_down[finger] => {
                    is_down[finger] = true;
                    gesture.add(finger, Kind::Down, places[finger], now);
                }
                ("pointer", "pointerUp") if is_down[finger] => {
                    is_down[finger] = false;
                    gesture.add(finger, Kind::Up, places[finger], now);
                }
                ("pointer", "pointerDown" | "pointerUp") => {}
                ("pointer", "pointerMove") => {
                    takes = takes.max(duration);
                    let side = |name: &str| step[name].as_f64().unwrap_or_default();
                    let from = places[finger];
                    let origin = match &step["origin"] {
                        Value::Null => (0.0, 0.0),
                        Value::String(origin) if origin == "viewport" => (0.0, 0.0),
                        Value::String(origin) if origin == "pointer" => from,
                        origin => {
                            let element = origin[ELEMENT].as_str().and_then(|element| middles.get(element));
                            *element.ok_or_else(|| Failure::argument(format!("`{origin}` is no origin of a pointer")))?
                        }
                    };
                    places[finger] = (origin.0 + side("x"), origin.1 + side("y"));
                    if is_down[finger] {
                        gesture.glide(finger, from, places[finger], now, duration);
                    }
                }
                (source, kind) => {
                    return Err(Failure::new(
                        crate::failure::Kind::UnsupportedOperation,
                        format!("the action `{kind}` of the input source `{source}` is not supported yet"),
                    ));
                }
            }
        }
        now += takes;
    }
    // Everything counts from when the first finger comes down.
    let begin = gesture.0.iter().map(|event| event.when).fold(f64::INFINITY, f64::min);
    gesture.0.iter_mut().for_each(|event| event.when -= begin);
    for (finger, is_down) in is_down.into_iter().enumerate() {
        if is_down {
            return Err(Failure::new(
                crate::failure::Kind::UnsupportedOperation,
                format!("finger {finger} is not lifted at the end; keeping it down between two commands is not supported yet"),
            ));
        }
    }
    Ok((gesture.sorted(), keys))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_long_press_and_a_swipe() {
        let actions = json!([{ "type": "pointer", "id": "finger", "actions": [
            { "type": "pointerMove", "duration": 0, "origin": { ELEMENT: "a" }, "x": 5, "y": -5 },
            { "type": "pointerDown", "button": 0 },
            { "type": "pause", "duration": 500 },
            { "type": "pointerMove", "duration": 20, "origin": "pointer", "x": 0, "y": -100 },
            { "type": "pointerUp", "button": 0 },
        ] }]);
        assert_eq!(origins(&actions), ["a"]);
        let (gesture, keys) = read(&actions, &HashMap::from([("a".to_owned(), (50.0, 205.0))])).unwrap();
        let expected =
            json!([[0, 0, 55.0, 200.0, 0.0], [0, 1, 55.0, 150.0, 510.0], [0, 1, 55.0, 100.0, 520.0], [0, 2, 55.0, 100.0, 520.0]]);
        assert_eq!((gesture.told(), keys.len()), (expected, 0));
    }

    #[test]
    fn slides_over_a_part_of_an_area() {
        let area = Area { left: 0.0, top: 550.0, right: 540.0, bottom: 1070.0 };
        assert_eq!(across(&area, "up", 0.5).unwrap(), ((270.0, 1069.0), (270.0, 810.0)));
        assert_eq!(across(&area, "down", 1.0).unwrap(), ((270.0, 550.0), (270.0, 1069.0)));
        assert_eq!(across(&area, "left", 0.5).unwrap(), ((539.0, 810.0), (270.0, 810.0)));
    }

    #[test]
    fn stops_without_a_guess_beyond_the_end() {
        for takes in [131.0, 500.0] {
            let way = ((270.0, 557.0), (270.0, 1072.0));
            let moves: Vec<_> =
                Gesture::slide(&[way], 0.0, takes, 285.0).0.into_iter().filter(|event| event.kind == Kind::Move).collect();
            // A slow app only hears of some of them.
            for each in 1..5 {
                for first in 0..each {
                    let heard: Vec<_> = moves.iter().skip(first).step_by(each).collect();
                    for pair in heard.windows(2) {
                        let (time, way) = (pair[1].when - pair[0].when, pair[1].at.1 - pair[0].at.1);
                        let guess = pair[1].at.1 + way / time * (time / 2.0).min(8.0);
                        assert!(way >= 0.0 && guess < 1072.5, "{guess} at {} of {takes}, every {each}", pair[1].when);
                    }
                }
            }
        }
    }

    #[test]
    fn moves_two_fingers_at_once() {
        let finger = |y: f64| {
            json!({ "type": "pointer", "actions": [
                { "type": "pointerMove", "x": 10, "y": y }, { "type": "pointerDown" },
                { "type": "pointerMove", "duration": 10, "x": 10, "y": y * 2.0 }, { "type": "pointerUp" },
            ] })
        };
        let (gesture, _) = read(&json!([finger(100.0), finger(200.0)]), &HashMap::new()).unwrap();
        let fingers: Vec<_> = gesture.0.iter().map(|event| (event.finger, event.kind)).collect();
        use Kind::{Down, Move, Up};
        assert_eq!(fingers, [(0, Down), (1, Down), (0, Move), (1, Move), (0, Up), (1, Up)]);
    }

    #[test]
    fn tells_the_way_of_one_finger() {
        let step = |kind: &str, x: u32, takes: u32| json!({ "type": kind, "x": x, "y": 5, "duration": takes });
        let finger = json!({ "type": "pointer", "actions": [
            step("pointerMove", 10, 0), { "type": "pointerDown" }, { "type": "pause", "duration": 300 }, { "type": "pointerUp" },
            { "type": "pause", "duration": 50 }, step("pointerMove", 20, 0), { "type": "pointerDown" }, { "type": "pointerUp" },
        ] });
        let (gesture, _) = read(&json!([finger]), &HashMap::new()).unwrap();
        let paths = gesture.paths().unwrap();
        // The second touch has times of its own.
        assert_eq!(
            paths.iter().map(|path| path[0].clone()).collect::<Vec<_>>(),
            [json!([10.0, 5.0, 0.0]), json!([20.0, 5.0, 0.0])]
        );
        assert_eq!(paths[0].as_array().unwrap().last().unwrap(), &json!([10.0, 5.0, 300.0]));
        let (two, _) = read(&json!([finger, finger]), &HashMap::new()).unwrap();
        assert!(two.paths().is_err());
        let there_and_back = json!({ "type": "pointer", "actions": [
            step("pointerMove", 10, 0), { "type": "pointerDown" }, step("pointerMove", 100, 600), step("pointerMove", 10, 500),
            { "type": "pause", "duration": 200 }, { "type": "pointerUp" },
        ] });
        let (gesture, _) = read(&json!([there_and_back]), &HashMap::new()).unwrap();
        let corners = json!([[10.0, 5.0, 0.0], [100.0, 5.0, 600.0], [10.0, 5.0, 1100.0], [10.0, 5.0, 1300.0]]);
        assert_eq!(gesture.paths().unwrap(), [corners]);
    }

    #[test]
    fn refuses_what_it_cannot_do() {
        assert!(read(&json!([{ "type": "wheel", "actions": [{ "type": "scroll" }] }]), &HashMap::new()).is_err());
        assert!(read(&json!([{ "type": "pointer", "actions": [{ "type": "pointerDown" }] }]), &HashMap::new()).is_err());
    }
}
