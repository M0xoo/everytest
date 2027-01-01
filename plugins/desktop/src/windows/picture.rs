//! What a window looks like, also where others are in front of it.

use std::ops::Range;

use everytest_plugin_sdk::{PluginError, Result};
use windows::Win32::{
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject,
        GetDC, GetDIBits, ReleaseDC, SelectObject,
    },
    Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
};

use super::window::Window;
use crate::film::Picture;

/// Also what is drawn by the graphics card.
const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

/// A PNG of it.
pub fn take(window: Window) -> Result<Picture> {
    let area = window.area();
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a window is some pixels wide and high")]
    let (width, height) = ((area.right - area.left) as u32, (area.bottom - area.top) as u32);
    let mut colors = vec![0; usize::try_from(u64::from(width) * u64::from(height) * 4).unwrap_or_default()];
    if !draw(window, width, height, &mut colors) {
        return Err(PluginError::invalid("the window does not draw itself"));
    }
    let seen = window.visible_area();
    let (left, top) = (seen.left - area.left, seen.top - area.top);
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it is a part of the window")]
    let (across, down) = (
        left.max(0.0) as usize..((seen.right - area.left) as usize).min(width as usize),
        top.max(0.0) as usize..((seen.bottom - area.top) as usize).min(height as usize),
    );
    let (whole, width, height) = (width as usize, across.len(), down.len());
    Ok(Picture { width, height, colors: part_of(&colors, whole, &across, &down) })
}

/// The same as a PNG.
pub fn encode(Picture { width, height, mut colors }: Picture) -> Result<Vec<u8>> {
    // Blue comes first there.
    for color in colors.as_chunks_mut::<4>().0 {
        color.swap(0, 2);
        color[3] = u8::MAX;
    }
    let size = |side| u32::try_from(side).unwrap_or_default();
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, size(width), size(height));
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(PluginError::internal)?;
    writer.write_image_data(&colors).map_err(PluginError::internal)?;
    writer.finish().map_err(PluginError::internal)?;
    Ok(file)
}

/// What is in these columns and lines.
fn part_of(colors: &[u8], width: usize, across: &Range<usize>, down: &Range<usize>) -> Vec<u8> {
    const COLOR: usize = 4;
    let lines = colors.chunks_exact(width * COLOR).take(down.end).skip(down.start);
    lines.flat_map(|line| &line[across.start * COLOR..across.end * COLOR]).copied().collect()
}

fn draw(window: Window, width: u32, height: u32, colors: &mut [u8]) -> bool {
    let (across, down) = (width.cast_signed(), height.cast_signed());
    let header = BITMAPINFOHEADER {
        biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or_default(),
        biWidth: across,
        // From the top.
        biHeight: -down,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..BITMAPINFOHEADER::default()
    };
    let mut about = BITMAPINFO { bmiHeader: header, ..BITMAPINFO::default() };
    // SAFETY: everything that is created here is given back, and `colors` has room for all lines.
    unsafe {
        let screen = GetDC(None);
        let canvas = CreateCompatibleDC(Some(screen));
        let picture = CreateCompatibleBitmap(screen, across, down);
        let before = SelectObject(canvas, picture.into());
        let is_drawn = PrintWindow(window.handle(), canvas, PW_RENDERFULLCONTENT).as_bool();
        SelectObject(canvas, before);
        let place = Some(colors.as_mut_ptr().cast());
        let lines = GetDIBits(canvas, picture, 0, height, place, &raw mut about, DIB_RGB_COLORS);
        let _ = DeleteObject(picture.into());
        let _ = DeleteDC(canvas);
        ReleaseDC(None, screen);
        is_drawn && lines == down
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_a_part_out() {
        // Three wide and two high, each color four times its number.
        let colors: Vec<_> = (1..=6).flat_map(|color| [color; 4]).collect();
        assert_eq!(part_of(&colors, 3, &(1..3), &(1..2)), [5, 5, 5, 5, 6, 6, 6, 6]);
    }
}
