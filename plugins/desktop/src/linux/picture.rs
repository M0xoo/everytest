//! Pictures of an app.

use everytest_app_sdk::Area;
use everytest_plugin_sdk::{PluginError, Result};

use super::display::SIZE;
use crate::seen::meet;

const COLOR: usize = 4;

/// Makes a PNG of what is in an area of the screen, whose colors come with blue first.
pub fn encode(colors: &[u8], area: &Area) -> Result<Vec<u8>> {
    let (width, height) = (usize::from(SIZE.0), usize::from(SIZE.1));
    let screen = Area { left: 0.0, top: 0.0, right: f64::from(SIZE.0), bottom: f64::from(SIZE.1) };
    let area = meet(area, &screen);
    if area.is_empty() || colors.len() < width * height * COLOR {
        return Err(PluginError::invalid("the app has no window"));
    }
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it is a part of the screen")]
    let [left, top, right, bottom] = [area.left, area.top, area.right, area.bottom].map(|side| side as usize);
    let part = part_of(colors, width, left..right, top..bottom);
    let size = |from: usize, to: usize| u32::try_from(to - from).unwrap_or_default();
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, size(left, right), size(top, bottom));
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(PluginError::internal)?;
    writer.write_image_data(&part).map_err(PluginError::internal)?;
    writer.finish().map_err(PluginError::internal)?;
    Ok(file)
}

/// What is in these columns and lines, with red first.
fn part_of(colors: &[u8], width: usize, across: std::ops::Range<usize>, down: std::ops::Range<usize>) -> Vec<u8> {
    let lines = colors.chunks_exact(width * COLOR).take(down.end).skip(down.start);
    lines
        .flat_map(|line| line[across.start * COLOR..across.end * COLOR].as_chunks::<COLOR>().0)
        .flat_map(|color| [color[2], color[1], color[0]])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_a_part_out() {
        // Three wide and two high, each color a number of its own.
        let colors: Vec<_> = (1..=6).flat_map(|color| [color, 0, color + 10, 0]).collect();
        assert_eq!(part_of(&colors, 3, 1..3, 1..2), [15, 0, 5, 16, 0, 6]);
    }
}
