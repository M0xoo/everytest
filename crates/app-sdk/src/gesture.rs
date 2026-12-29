//! How fingers move.

use std::time::Duration;

use everytest_plugin_sdk::{PluginError, Result};

use crate::screen::{Area, Point};

/// A finger that comes down, stays for a while, moves and is lifted.
#[derive(Debug, Clone, PartialEq)]
pub struct Finger {
    pub held: Duration,
    /// Where it is, and when since it began to move. It comes down on the first of them.
    pub path: Vec<(Point, Duration)>,
    /// The element it is meant for, as the last look counted them.
    pub on: Option<usize>,
}

impl Finger {
    pub fn tap(point: Point) -> Self {
        Self { held: Duration::ZERO, path: vec![(point, Duration::ZERO)], on: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    pub fn parse(name: &str) -> Result<Self> {
        Ok(match name {
            "up" => Self::Up,
            "down" => Self::Down,
            "left" => Self::Left,
            "right" => Self::Right,
            _ => return Err(PluginError::invalid(format!("unknown direction \"{name}\"; there is up, down, left and right"))),
        })
    }

    pub fn opposite(self) -> Self {
        match self {
            Self::Up => Self::Down,
            Self::Down => Self::Up,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// Where `element` is, seen from the middle of what scrolls.
    pub fn towards(scroller: &Area, element: &Area) -> Self {
        let (from, to) = (scroller.middle(), element.middle());
        match (to.x - from.x, to.y - from.y) {
            (x, y) if x.abs() > y.abs() => {
                if x > 0.0 {
                    Self::Right
                } else {
                    Self::Left
                }
            }
            (_, y) => {
                if y < 0.0 {
                    Self::Up
                } else {
                    Self::Down
                }
            }
        }
    }
}

const STEPS: u32 = 20;
/// Trial only: both speeds in one build.
static STEP: std::sync::LazyLock<Duration> =
    std::sync::LazyLock::new(|| Duration::from_millis(if std::env::var_os("QUICK").is_some() { 4 } else { 8 }));
/// A finger that rests before it is lifted does not fling the list away.
const REST: Duration = Duration::from_millis(60);

/// Moves a finger from one point to another.
pub fn line(from: Point, to: Point, duration: Duration) -> Finger {
    let at = |step: u32| {
        let part = f64::from(step) / f64::from(STEPS);
        (Point { x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part }, duration * step / STEPS)
    };
    Finger { held: Duration::ZERO, path: (0..=STEPS).map(at).collect(), on: None }
}

/// Moves a finger through the middle of an area, over a part of its size.
pub fn stroke(area: &Area, direction: Direction, distance: f64) -> Finger {
    let middle = area.middle();
    let half = |size: f64| size * distance / 2.0;
    let (x, y) = match direction {
        Direction::Up => (0.0, -half(area.bottom - area.top)),
        Direction::Down => (0.0, half(area.bottom - area.top)),
        Direction::Left => (-half(area.right - area.left), 0.0),
        Direction::Right => (half(area.right - area.left), 0.0),
    };
    let at = |step: u32| {
        let part = f64::from(step) / f64::from(STEPS) * 2.0 - 1.0;
        (Point { x: middle.x + x * part, y: middle.y + y * part }, *STEP * step)
    };
    let mut path: Vec<_> = (0..=STEPS).map(at).collect();
    path.push((path[path.len() - 1].0, *STEP * STEPS + REST));
    Finger { held: Duration::ZERO, path, on: None }
}
