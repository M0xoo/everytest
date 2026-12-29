//! Pictures of a page or of one of its elements.

use everytest_plugin_sdk::{Json, PluginError, Result, to_json};
use everytest_web::{
    params::Point,
    picture::{Area, Extent, Format, Picture},
};
use serde_json::{json, value::RawValue};
use tokio::time::Instant;

use crate::page::Page;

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
        let viewport = *self.viewport.lock().unwrap();
        let window = viewport.map_or(extent.window, |size| (f64::from(size.width), f64::from(size.height)));
        let all = |(width, height)| Area { from: Point::default(), width, height };
        let is_in_sight = |area: &Area| {
            let (right, bottom) = (area.from.x + area.width, area.from.y + area.height);
            area.from.x >= 0.0 && area.from.y >= 0.0 && right <= window.0 && bottom <= window.1
        };
        let (area, origin) = if let Some(area) = of_element.map(Area::enclosed).filter(is_in_sight) {
            // The browser takes a document to end where its root does, which may be before what it shows.
            (area, "viewport")
        } else if let Some(area) = of_element {
            let from = Point { x: area.from.x + extent.seen.x, y: area.from.y + extent.seen.y };
            (Area { from, ..area }.enclosed(), "document")
        } else if picture.full_page {
            (picture.clip.unwrap_or(all(extent.page)).within(extent.page)?, "document")
        } else {
            (picture.clip.unwrap_or(all(window)).within(window)?, "viewport")
        };
        for target in &picture.mask {
            let color = picture.mask_color.as_deref().unwrap_or("#FF00FF");
            let argument = |target: &RawValue| {
                to_json(&json!({ "target": target, "color": color })).unwrap_or_else(|_| RawValue::NULL.to_owned())
            };
            self.inject_at::<(), _>(target, "mask", argument, deadline).await?;
        }
        if picture.omit_background && picture.r#type != Format::Jpeg {
            return Err(PluginError::unsupported("omitBackground"));
        }
        if picture.css_scale && *self.dots.lock().unwrap() != 1.0 {
            return Err(PluginError::unsupported("scale: 'css'"));
        }
        let format = match picture.r#type {
            Format::Png => json!({ "type": "image/png" }),
            Format::Jpeg => json!({ "type": "image/jpeg", "quality": f64::from(picture.quality.unwrap_or(80)) / 100.0 }),
            Format::Webp => json!({ "type": "image/webp", "quality": f64::from(picture.quality.unwrap_or(100)) / 100.0 }),
        };
        let clip = json!({ "type": "box", "x": area.from.x, "y": area.from.y, "width": area.width, "height": area.height });
        self.send("browsingContext.captureScreenshot", json!({ "origin": origin, "format": format, "clip": clip })).await
    }
}
