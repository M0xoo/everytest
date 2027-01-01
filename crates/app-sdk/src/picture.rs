//! Parts of pictures of the screen, and how much two of them are alike.

use std::io::Cursor;

use everytest_plugin_sdk::{PluginError, Result};

use crate::screen::Area;

type Pixel = [u8; 4];

/// Colours that are closer than this are the same, as a part of the way from black to white.
const NEARLY: f64 = 0.1;

pub struct Picture {
    pub width: usize,
    pub height: usize,
    pixels: Vec<Pixel>,
}

impl Picture {
    pub fn read(png: &[u8]) -> Result<Self> {
        let invalid = |error: png::DecodingError| PluginError::invalid(format!("this is no PNG: {error}"));
        let mut decoder = png::Decoder::new(Cursor::new(png));
        decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = decoder.read_info().map_err(invalid)?;
        let size = reader.output_buffer_size().ok_or_else(|| PluginError::invalid("this picture is too large"))?;
        let mut data = vec![0; size];
        let info = reader.next_frame(&mut data).map_err(invalid)?;
        data.truncate(info.buffer_size());
        let pixels = match info.color_type {
            png::ColorType::GrayscaleAlpha => {
                data.as_chunks::<2>().0.iter().map(|[gray, alpha]| [*gray, *gray, *gray, *alpha]).collect()
            }
            _ => data.as_chunks::<4>().0.to_vec(),
        };
        Ok(Self { width: info.width as usize, height: info.height as usize, pixels })
    }

    pub fn write(&self) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        #[expect(clippy::cast_possible_truncation, reason = "sizes come from pictures")]
        let mut encoder = png::Encoder::new(&mut data, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let written = encoder.write_header().and_then(|mut writer| writer.write_image_data(self.pixels.as_flattened()));
        written.map_err(PluginError::internal)?;
        Ok(data)
    }

    /// What an area of the screen shows, where `whole` is the screen in the same measure.
    pub fn part(&self, area: &Area, whole: &Area) -> Result<Self> {
        let scale = self.height as f64 / (whole.bottom - whole.top);
        let dots = |length: f64, most: usize| ((length * scale).max(0.0) as usize).min(most);
        let (left, top) = (dots(area.left, self.width), dots(area.top, self.height));
        let width = dots(area.right - area.left, self.width - left);
        let height = dots(area.bottom - area.top, self.height - top);
        if width == 0 || height == 0 {
            return Err(PluginError::invalid("there is nothing of it on the screen to take a picture of"));
        }
        let rows = self.pixels.chunks(self.width).skip(top).take(height);
        Ok(Self { width, height, pixels: rows.flat_map(|row| &row[left..left + width]).copied().collect() })
    }

    /// How many percent of the pixels are the same. Both have to have the same size.
    pub fn likeness(&self, other: &Self) -> f64 {
        let limit = (NEARLY * 255.0).powi(2) * 3.0;
        let is_other = |(one, other): &(&Pixel, &Pixel)| {
            let apart = (0..3).map(|color| (f64::from(one[color]) - f64::from(other[color])).powi(2));
            apart.sum::<f64>() > limit
        };
        let others = self.pixels.iter().zip(&other.pixels).filter(is_other).count();
        100.0 - others as f64 / self.pixels.len() as f64 * 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, grays: &[u8]) -> Picture {
        let pixels: Vec<_> = grays.iter().map(|gray| [*gray, *gray, *gray, 255]).collect();
        Picture { width, height: pixels.len() / width, pixels }
    }

    #[test]
    fn takes_a_part_in_the_measure_of_the_screen() {
        let all = Picture::read(&picture(4, &(0..16).collect::<Vec<_>>()).write().unwrap()).unwrap();
        let whole = Area { left: 0.0, top: 0.0, right: 2.0, bottom: 2.0 };
        let part = all.part(&Area { left: 1.0, top: 0.5, right: 2.0, bottom: 1.5 }, &whole).unwrap();
        assert_eq!((part.width, part.height), (2, 2));
        assert_eq!(part.pixels.iter().map(|pixel| pixel[0]).collect::<Vec<_>>(), [6, 7, 10, 11]);
        let beyond = all.part(&Area { left: 1.0, top: 1.0, right: 9.0, bottom: 9.0 }, &whole).unwrap();
        assert_eq!((beyond.width, beyond.height), (2, 2));
        assert!(all.part(&Area::default(), &whole).is_err());
    }

    #[test]
    fn tells_how_much_is_alike() {
        let before = picture(2, &[0, 0, 0, 0]);
        assert_eq!(before.likeness(&picture(2, &[0, 25, 0, 0])), 100.0);
        assert_eq!(before.likeness(&picture(2, &[0, 26, 0, 0])), 75.0);
    }
}
