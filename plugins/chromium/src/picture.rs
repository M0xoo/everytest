//! Pictures of a page or of one of its elements.

use everytest_plugin_sdk::{Json, PluginError, Result, to_json};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};
use tokio::time::Instant;

use crate::{input::Point, page::Page};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Area {
    #[serde(flatten)]
    from: Point,
    width: f64,
    height: f64,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Picture {
    /// The element to show, instead of the page.
    target: Option<Box<RawValue>>,
    r#type: Format,
    /// From 0 to 100, for formats that lose some.
    quality: Option<u8>,
    full_page: bool,
    clip: Option<Area>,
    omit_background: bool,
    /// One dot for each pixel, however many the screen has.
    css_scale: bool,
    mask: Vec<Box<RawValue>>,
    mask_color: Option<String>,
    #[serde(flatten)]
    still: Still,
}

#[derive(Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    #[default]
    Png,
    Jpeg,
    Webp,
}

/// What must not differ from one picture to the next.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Still {
    /// How many milliseconds to let the page draw first.
    settle: Option<u32>,
    style: Option<String>,
    hides_caret: bool,
    stops_animations: bool,
}

/// Sizes of the page in pixels.
#[derive(Deserialize)]
struct Extent {
    /// The part that shows: where it begins, and how much it is enlarged.
    seen: Point,
    scale: f64,
    window: (f64, f64),
    page: (f64, f64),
}

impl Area {
    fn within(self, (width, height): (f64, f64)) -> Result<Self> {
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
    fn enclosed(self) -> Self {
        let whole = |from: f64, size: f64| ((from + 1e-3).floor(), (from + size - 1e-3).ceil());
        let ((left, right), (top, bottom)) = (whole(self.from.x, self.width), whole(self.from.y, self.height));
        Self { from: Point { x: left, y: top }, width: right - left, height: bottom - top }
    }
}

impl Page {
    pub async fn take_picture(&self, picture: &Picture, deadline: Instant) -> Result<Json> {
        let frames: Vec<String> = self.tab.state.borrow().frames.keys().cloned().collect();
        let still = to_json(&picture.still)?;
        for frame in &frames {
            // A frame that is just loading has nothing to show yet.
            self.inject_in::<()>(frame, "before_picture", &still, deadline).await?;
        }
        let taken = self.take(picture, deadline).await;
        for frame in &frames {
            let _ = self.inject_in::<()>(frame, "after_picture", RawValue::NULL, deadline).await;
        }
        taken
    }

    /// Where a part of the document in `frame` is in the window.
    pub async fn in_window(&self, area: Area, frame: &str) -> Result<Area> {
        let from = self.outwards(frame, area.from, true).await?.map_err(PluginError::timeout)?;
        Ok(Area { from, ..area })
    }

    async fn take(&self, picture: &Picture, deadline: Instant) -> Result<Json> {
        let of_element = match &picture.target {
            None => None,
            Some(target) => {
                let (area, frame) = self.inject_at::<Area, _>(target, "picture_place", RawValue::to_owned, deadline).await?;
                Some(self.in_window(area, &frame).await?)
            }
        };
        let extent: Extent = self.inject("extent", &(), deadline).await?;
        let window = self.viewport().unwrap_or(extent.window);
        let fits = |width: f64, height: f64| width <= window.0 && height <= window.1;
        let all = |(width, height)| Area { from: Point::default(), width, height };
        let (area, scale, fits) = if let Some(area) = of_element {
            let from = Point { x: area.from.x + extent.seen.x, y: area.from.y + extent.seen.y };
            (Area { from, ..area }.enclosed(), 1.0, fits(area.width, area.height))
        } else if picture.full_page {
            (picture.clip.unwrap_or(all(extent.page)).within(extent.page)?, 1.0, fits(extent.page.0, extent.page.1))
        } else {
            let part = picture.clip.unwrap_or(all(window)).within(window)?;
            let area = Area {
                from: Point { x: extent.seen.x + part.from.x, y: extent.seen.y + part.from.y },
                width: (part.width / extent.scale - 1e-3).ceil(),
                height: (part.height / extent.scale - 1e-3).ceil(),
            };
            (area, extent.scale, true)
        };
        for target in &picture.mask {
            let color = picture.mask_color.as_deref().unwrap_or("#FF00FF");
            let argument = |target: &RawValue| {
                to_json(&json!({ "target": target, "color": color })).unwrap_or_else(|_| RawValue::NULL.to_owned())
            };
            self.inject_at::<(), _>(target, "mask", argument, deadline).await?;
        }
        let (dots, is_touched) = (self.dots(), self.is_touched());
        let is_clear = picture.omit_background && picture.r#type != Format::Jpeg;
        let background = "Emulation.setDefaultBackgroundColorOverride";
        if is_clear {
            drop(self.send(background, json!({ "color": { "r": 0, "g": 0, "b": 0, "a": 0 } })));
        }
        let quality = match picture.r#type {
            Format::Png => None,
            Format::Jpeg => Some(picture.quality.unwrap_or(80)),
            Format::Webp => Some(picture.quality.unwrap_or(100)),
        };
        #[derive(Serialize)]
        struct Clip {
            #[serde(flatten)]
            area: Area,
            scale: f64,
        }
        let mut asked = json!({
            "format": picture.r#type, "captureBeyondViewport": !fits,
            "clip": Clip { area, scale: if picture.css_scale { scale / dots } else { scale } },
        });
        if let Some(quality) = quality {
            asked["quality"] = quality.into();
        }
        let taken = self.send("Page.captureScreenshot", asked).await;
        // Not before, as the picture is only drawn a while after it was asked for.
        if is_clear {
            drop(self.send(background, json!({})));
        }
        if !fits && is_touched {
            // Taking a picture of more than the window forgets this.
            drop(self.send("Emulation.setTouchEmulationEnabled", json!({ "enabled": true })));
        }
        taken
    }
}
