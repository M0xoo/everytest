//! Pictures of a page or of one of its elements.

use everytest_plugin_sdk::{Json, PluginError, Result, to_json};
use everytest_web::{
    params::Point,
    picture::{Area, Extent, Format, Picture},
};
use serde::Deserialize;
use serde_json::{json, value::RawValue};
use tokio::time::Instant;

use crate::{
    host::Ask,
    page::Page,
    tab::{ROOT, World},
};

/// Makes another picture of one that has every dot, as the inspector only takes those.
const REDRAW: &str = "async (data, type, quality, scale) => {
    const bytes = Uint8Array.from(atob(data), (character) => character.charCodeAt(0));
    const drawn = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [drawn.width / scale, drawn.height / scale];
    canvas.getContext('2d').drawImage(drawn, 0, 0, canvas.width, canvas.height);
    const url = canvas.toDataURL(type, quality);
    if (!url.startsWith(`data:${type}`)) throw new Error(`WebKitGTK makes no pictures of the type ${type}`);
    return JSON.stringify(url.slice(url.indexOf(',') + 1));
}";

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
        #[derive(Deserialize)]
        struct Taken {
            #[serde(rename = "dataURL")]
            data_url: String,
        }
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
            (area, "Viewport")
        } else if let Some(area) = of_element {
            let from = Point { x: area.from.x + extent.seen.x, y: area.from.y + extent.seen.y };
            (Area { from, ..area }.enclosed(), "Page")
        } else if picture.full_page {
            (picture.clip.unwrap_or(all(extent.page)).within(extent.page)?, "Page")
        } else {
            (picture.clip.unwrap_or(all(window)).within(window)?, "Viewport")
        };
        for target in &picture.mask {
            let color = picture.mask_color.as_deref().unwrap_or("#FF00FF");
            let argument = |target: &RawValue| {
                to_json(&json!({ "target": target, "color": color })).unwrap_or_else(|_| RawValue::NULL.to_owned())
            };
            self.inject_at::<(), _>(target, "mask", argument, deadline).await?;
        }
        let is_clear = picture.omit_background && picture.r#type != Format::Jpeg;
        if is_clear {
            self.ask(Ask::Background { page: self.number, is_clear }).await?;
        }
        let asked = json!({
            "x": area.from.x, "y": area.from.y, "width": area.width, "height": area.height, "coordinateSystem": origin,
        });
        let taken = self.tab.inspector()?.request("Page.snapshotRect", asked).await;
        if is_clear {
            self.ask(Ask::Background { page: self.number, is_clear: false }).await?;
        }
        let Taken { data_url } = taken?;
        let data = data_url.split_once(',').unwrap_or_default().1;
        let scale = if picture.css_scale { self.dots } else { 1 };
        let (kind, quality) = match picture.r#type {
            Format::Png if scale == 1 => return to_json(&json!({ "data": data })),
            Format::Png => ("image/png", 100),
            Format::Jpeg => ("image/jpeg", picture.quality.unwrap_or(80)),
            Format::Webp => ("image/webp", picture.quality.unwrap_or(100)),
        };
        let arguments = [json!(data), json!(kind), json!(f64::from(quality) / 100.0), json!(scale)];
        let arguments = arguments.into_iter().map(|value| json!({ "value": value })).collect();
        let drawn = self.run(World::Injected, ROOT, REDRAW, arguments, deadline).await?;
        to_json(&json!({ "data": drawn }))
    }
}
