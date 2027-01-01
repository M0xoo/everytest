//! What a picture shows, and how it is taken.

use everytest_plugin_sdk::{PluginError, Result};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::params::Point;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Area {
    #[serde(flatten)]
    pub from: Point,
    pub width: f64,
    pub height: f64,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Picture {
    /// The element to show, instead of the page.
    pub target: Option<Box<RawValue>>,
    pub r#type: Format,
    /// From 0 to 100, for formats that lose some.
    pub quality: Option<u8>,
    pub full_page: bool,
    pub clip: Option<Area>,
    pub omit_background: bool,
    /// One dot for each pixel, however many the screen has.
    pub css_scale: bool,
    pub mask: Vec<Box<RawValue>>,
    pub mask_color: Option<String>,
    #[serde(flatten)]
    pub still: Still,
}

#[derive(Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Png,
    Jpeg,
    Webp,
}

/// What must not differ from one picture to the next.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Still {
    /// How many milliseconds to let the page draw first.
    pub settle: Option<u32>,
    pub style: Option<String>,
    pub hides_caret: bool,
    pub stops_animations: bool,
}

/// Sizes of the page in pixels.
#[derive(Deserialize)]
pub struct Extent {
    /// The part that shows: where it begins, and how much it is enlarged.
    pub seen: Point,
    pub scale: f64,
    pub window: (f64, f64),
    pub page: (f64, f64),
}

impl Area {
    pub fn within(self, (width, height): (f64, f64)) -> Result<Self> {
        let left = self.from.x.clamp(0.0, width);
        let top = self.from.y.clamp(0.0, height);
        let right = (self.from.x + self.width).clamp(0.0, width);
        let bottom = (self.from.y + self.height).clamp(0.0, height);
        if right <= left || bottom <= top {
            return Err(PluginError::invalid("Clipped area is either empty or outside the resulting image"));
        }
        Ok(Self { from: Point { x: left, y: top }, width: right - left, height: bottom - top })
    }

    /// The whole pixels that hold it.
    pub fn enclosed(self) -> Self {
        let whole = |from: f64, size: f64| ((from + 1e-3).floor(), (from + size - 1e-3).ceil());
        let ((left, right), (top, bottom)) = (whole(self.from.x, self.width), whole(self.from.y, self.height));
        Self { from: Point { x: left, y: top }, width: right - left, height: bottom - top }
    }
}
