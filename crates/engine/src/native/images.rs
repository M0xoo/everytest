//! Compares pictures the way Playwright does (it uses `pixelmatch`), so that its stored ones stay valid.

use std::io::Cursor;

type Pixel = [u8; 4];

#[derive(Clone, PartialEq)]
pub struct Image {
    width: usize,
    height: usize,
    pixels: Vec<Pixel>,
}

/// How much two pictures may differ.
pub struct Tolerance {
    /// How far apart two colours have to be to count, from 0 to 1.
    pub threshold: f64,
    pub pixels: Option<f64>,
    /// A share of all pixels, from 0 to 1.
    pub ratio: Option<f64>,
}

pub struct Difference {
    pub message: String,
    /// A PNG that shows where they differ.
    pub picture: Vec<u8>,
}

impl Image {
    pub fn read(png: &[u8]) -> Result<Self, String> {
        let mut decoder = png::Decoder::new(Cursor::new(png));
        decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
        let mut data = vec![0; reader.output_buffer_size().ok_or("it is too large")?];
        let info = reader.next_frame(&mut data).map_err(|error| error.to_string())?;
        data.truncate(info.buffer_size());
        let pixels = match info.color_type {
            png::ColorType::GrayscaleAlpha => {
                data.as_chunks::<2>().0.iter().map(|[gray, alpha]| [*gray, *gray, *gray, *alpha]).collect()
            }
            _ => data.as_chunks::<4>().0.to_vec(),
        };
        Ok(Self { width: info.width as usize, height: info.height as usize, pixels })
    }

    fn write(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut data = Vec::new();
        #[expect(clippy::cast_possible_truncation, reason = "sizes come from pictures")]
        let mut encoder = png::Encoder::new(&mut data, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(self.pixels.as_flattened())?;
        Ok(data)
    }

    /// With clear pixels to the right and below, up to this size.
    fn padded(&self, width: usize, height: usize) -> Self {
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            let row = if y < self.height { &self.pixels[y * self.width..(y + 1) * self.width] } else { &[] };
            pixels.extend_from_slice(row);
            pixels.resize((y + 1) * width, Pixel::default());
        }
        Self { width, height, pixels }
    }

    fn at(&self, x: usize, y: usize) -> Pixel {
        self.pixels[y * self.width + x]
    }

    /// The pixels around one, and how many of the eight are missing as it lies at an edge.
    fn around(&self, x: usize, y: usize) -> (impl Iterator<Item = (usize, usize)> + use<>, bool) {
        let (right, bottom) = ((x + 1).min(self.width - 1), (y + 1).min(self.height - 1));
        let (left, top) = (x.saturating_sub(1), y.saturating_sub(1));
        let is_at_edge = x == left || x == right || y == top || y == bottom;
        let all = (left..=right).flat_map(move |x| (top..=bottom).map(move |y| (x, y)));
        (all.filter(move |place| *place != (x, y)), is_at_edge)
    }

    /// Whether more than two of the pixels around one are just like it.
    fn has_many_siblings(&self, (x, y): (usize, usize)) -> bool {
        let (around, is_at_edge) = self.around(x, y);
        let own = self.at(x, y);
        around.filter(|(x, y)| self.at(*x, *y) == own).count() + usize::from(is_at_edge) > 2
    }

    /// Whether a pixel looks like one that smooths an edge, in both pictures.
    fn is_smoothing(&self, x: usize, y: usize, other: &Self) -> bool {
        let (around, is_at_edge) = self.around(x, y);
        let own = brightness(self.at(x, y));
        let mut alike = usize::from(is_at_edge);
        let (mut darkest, mut brightest) = ((0.0, (0, 0)), (0.0, (0, 0)));
        for place in around {
            let delta = own - brightness(self.at(place.0, place.1));
            if delta == 0.0 {
                alike += 1;
                if alike > 2 {
                    return false;
                }
            } else if delta < darkest.0 {
                darkest = (delta, place);
            } else if delta > brightest.0 {
                brightest = (delta, place);
            }
        }
        if darkest.0 == 0.0 || brightest.0 == 0.0 {
            return false;
        }
        [darkest.1, brightest.1].into_iter().any(|place| self.has_many_siblings(place) && other.has_many_siblings(place))
    }
}

/// On a white ground.
fn blended([red, green, blue, alpha]: Pixel) -> [f64; 3] {
    [red, green, blue].map(|color| 255.0 + (f64::from(color) - 255.0) * f64::from(alpha) / 255.0)
}

fn mixed([red, green, blue]: [f64; 3], [of_red, of_green, of_blue]: [f64; 3]) -> f64 {
    red * of_red + green * of_green + blue * of_blue
}

const BRIGHTNESS: [f64; 3] = [0.298_895_31, 0.586_622_47, 0.114_482_23];

fn brightness(pixel: Pixel) -> f64 {
    mixed(blended(pixel), BRIGHTNESS)
}

/// How different two colours look, by "Measuring perceived color difference using YIQ NTSC transmission color space
/// in mobile applications" by Y. Kotsarenko and F. Ramos.
fn distance(a: Pixel, b: Pixel) -> f64 {
    if a == b {
        return 0.0;
    }
    let (a, b) = (blended(a), blended(b));
    let apart = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let y = mixed(apart, BRIGHTNESS);
    let i = mixed(apart, [0.595_977_99, -0.274_176_1, -0.321_801_89]);
    let q = mixed(apart, [0.211_470_17, -0.522_617_11, 0.311_146_94]);
    0.5053 * y * y + 0.299 * i * i + 0.1957 * q * q
}

/// Compares two PNGs. Answers nothing if they are alike enough.
#[expect(clippy::cast_precision_loss, reason = "counts of pixels")]
pub fn compare(received: &[u8], expected: &[u8], tolerance: &Tolerance) -> Result<Option<Difference>, String> {
    if received == expected {
        return Ok(None);
    }
    let read = |png, name| Image::read(png).map_err(|error| format!("Could not decode the {name} image as PNG: {error}"));
    let (mut received, mut expected) = (read(received, "received")?, read(expected, "expected")?);
    if received == expected {
        return Ok(None);
    }
    let mut message = String::new();
    if (received.width, received.height) != (expected.width, expected.height) {
        message = format!(
            "Expected an image {}px by {}px, received {}px by {}px. ",
            expected.width, expected.height, received.width, received.height
        );
        let (width, height) = (received.width.max(expected.width), received.height.max(expected.height));
        (received, expected) = (received.padded(width, height), expected.padded(width, height));
    }
    let limit = 35215.0 * tolerance.threshold * tolerance.threshold;
    let (width, height) = (expected.width, expected.height);
    let mut shown = Image { width, height, pixels: Vec::with_capacity(width * height) };
    let mut count = 0;
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for y in 0..height {
        for x in 0..width {
            let (a, b) = (expected.at(x, y), received.at(x, y));
            shown.pixels.push(if distance(a, b) <= limit {
                let alpha = f64::from(a[3]) / 255.0 * 0.1;
                #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "between 0 and 255")]
                let gray = (255.0 + (mixed([a[0], a[1], a[2]].map(f64::from), BRIGHTNESS) - 255.0) * alpha) as u8;
                [gray, gray, gray, 255]
            } else if expected.is_smoothing(x, y, &received) || received.is_smoothing(x, y, &expected) {
                [255, 255, 0, 255]
            } else {
                count += 1;
                (left, top) = (left.min(x), top.min(y));
                (right, bottom) = (right.max(x + 1), bottom.max(y + 1));
                [255, 0, 0, 255]
            });
        }
    }
    let all = (width * height) as f64;
    let share = tolerance.ratio.map(|ratio| ratio * all);
    let allowed = [tolerance.pixels, share].into_iter().flatten().reduce(f64::min).unwrap_or(0.0);
    if f64::from(count) > allowed {
        let ratio = (f64::from(count) / all * 100.0).ceil() / 100.0;
        message += &format!(
            "{count} pixels (ratio {ratio:.2} of all image pixels) are different, within {}x{} at {left},{top}.",
            right - left,
            bottom - top
        );
    }
    if message.is_empty() {
        return Ok(None);
    }
    let picture = shown.write().map_err(|error| error.to_string())?;
    Ok(Some(Difference { message: message.trim_end().to_owned(), picture }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: usize, pixels: &[Pixel]) -> Vec<u8> {
        Image { width, height: pixels.len() / width, pixels: pixels.to_vec() }.write().unwrap()
    }

    const STRICT: Tolerance = Tolerance { threshold: 0.2, pixels: None, ratio: None };
    const WHITE: Pixel = [255, 255, 255, 255];
    const BLACK: Pixel = [0, 0, 0, 255];

    #[test]
    fn counts_what_differs() {
        let mut pixels = vec![WHITE; 100];
        let before = png(10, &pixels);
        assert!(compare(&before, &before, &STRICT).unwrap().is_none());
        for at in [44, 45, 54, 55] {
            pixels[at] = BLACK;
        }
        let after = png(10, &pixels);
        let found = compare(&after, &before, &STRICT).unwrap().unwrap();
        assert_eq!(found.message, "4 pixels (ratio 0.04 of all image pixels) are different, within 2x2 at 4,4.");
        assert!(compare(&after, &before, &Tolerance { pixels: Some(4.0), ..STRICT }).unwrap().is_none());
        assert!(compare(&after, &before, &Tolerance { ratio: Some(0.03), ..STRICT }).unwrap().is_some());
    }

    #[test]
    fn lets_colours_differ_a_little() {
        let close = png(2, &[[250, 250, 250, 255], WHITE]);
        assert!(compare(&close, &png(2, &[WHITE, WHITE]), &STRICT).unwrap().is_none());
        assert!(compare(&close, &png(2, &[WHITE, WHITE]), &Tolerance { threshold: 0.0, ..STRICT }).unwrap().is_some());
    }

    #[test]
    fn tells_other_sizes() {
        let found = compare(&png(2, &[WHITE; 4]), &png(2, &[WHITE; 2]), &STRICT).unwrap().unwrap();
        assert_eq!(found.message, "Expected an image 2px by 1px, received 2px by 2px.");
    }
}
