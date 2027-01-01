//! Pictures of what a terminal shows, drawn here: there is no window that could be photographed.

use std::{collections::HashMap, fs::File, path::Path, sync::LazyLock};

use memmap2::Mmap;
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source, StrikeWith, image::Content},
    zeno::{Angle, Format, Transform},
};

use crate::screen::{Cell, Color, Screen, Style};

const REGULAR: &[u8] = include_bytes!("../fonts/DejaVuSansMono.ttf");
const BOLD: &[u8] = include_bytes!("../fonts/DejaVuSansMono-Bold.ttf");

/// Fonts of the system for what ours lacks: emoji, and the scripts of East Asia.
const OTHERS: &[&str] = &[
    "/System/Library/Fonts/Apple Color Emoji.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/System/Library/Fonts/Apple Symbols.ttf",
    "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
    "/usr/share/fonts/noto/NotoColorEmoji.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
    r"C:\Windows\Fonts\seguiemj.ttf",
    r"C:\Windows\Fonts\msyh.ttc",
    r"C:\Windows\Fonts\msgothic.ttc",
    r"C:\Windows\Fonts\seguisym.ttf",
];

type Rgb = [u8; 3];

const FOREGROUND: Rgb = [0xD6, 0xDA, 0xE0];
const BACKGROUND: Rgb = [0x14, 0x16, 0x1A];
const PALETTE: [Rgb; 16] = [
    [0x2A, 0x2E, 0x36],
    [0xE0, 0x5A, 0x5A],
    [0x5F, 0xB8, 0x6B],
    [0xD9, 0xA8, 0x4A],
    [0x5C, 0x9C, 0xE6],
    [0xBE, 0x7C, 0xD8],
    [0x4F, 0xB5, 0xBE],
    [0xC4, 0xC9, 0xD1],
    [0x6B, 0x73, 0x80],
    [0xF2, 0x7C, 0x7C],
    [0x82, 0xD4, 0x8D],
    [0xF0, 0xC6, 0x74],
    [0x82, 0xB8, 0xF5],
    [0xD6, 0x9C, 0xEC],
    [0x74, 0xD1, 0xD9],
    [0xF4, 0xF6, 0xF8],
];

/// Shades between a letter and what is behind it. More would not fit in the colours of a GIF.
const SHADES: u32 = 8;

static SYSTEM: LazyLock<Vec<Mmap>> = LazyLock::new(|| {
    let open = |path: &&str| {
        let file = File::open(Path::new(path)).ok()?;
        // SAFETY: fonts of the system are replaced, not written to, so what is mapped does not change.
        unsafe { Mmap::map(&file) }.ok()
    };
    OTHERS.iter().filter_map(open).collect()
});

pub struct Image {
    pub width: usize,
    pub height: usize,
    /// Three bytes for each pixel.
    pub pixels: Vec<u8>,
}

impl Image {
    fn filled(width: usize, height: usize, color: Rgb) -> Self {
        Self { width, height, pixels: color.repeat(width * height) }
    }

    fn fill(&mut self, (left, top): (usize, usize), (width, height): (usize, usize), color: Rgb) {
        for row in top..(top + height).min(self.height) {
            let end = (left + width).min(self.width);
            for pixel in self.pixels[(row * self.width + left) * 3..(row * self.width + end) * 3].as_chunks_mut::<3>().0 {
                *pixel = color;
            }
        }
    }

    fn blend(&mut self, x: isize, y: isize, color: Rgb, alpha: u32) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else { return };
        if x >= self.width || y >= self.height {
            return;
        }
        let at = (y * self.width + x) * 3;
        for (under, over) in self.pixels[at..at + 3].iter_mut().zip(color) {
            *under = mix(*under, over, alpha);
        }
    }

    pub fn png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut out = Vec::new();
        #[expect(clippy::cast_possible_truncation, reason = "a terminal has thousands of columns at most")]
        let mut encoder = png::Encoder::new(&mut out, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&self.pixels)?;
        Ok(out)
    }
}

/// `alpha` of 255 parts of `over`.
#[expect(clippy::cast_possible_truncation, reason = "it is between two bytes")]
fn mix(under: u8, over: u8, alpha: u32) -> u8 {
    ((u32::from(under) * (255 - alpha) + u32::from(over) * alpha + 127) / 255) as u8
}

/// A character, drawn.
struct Glyph {
    /// From the left of its cell, and from the top.
    left: isize,
    top: isize,
    width: usize,
    height: usize,
    /// How much of each pixel it covers, or its own colours with that.
    data: Vec<u8>,
    is_colored: bool,
}

/// Draws screens in one size of letters.
pub struct Painter {
    size: f32,
    /// Of a cell.
    pub width: usize,
    pub height: usize,
    baseline: isize,
    context: ScaleContext,
    glyphs: HashMap<(char, bool, bool), Option<Glyph>>,
}

fn font(data: &[u8]) -> Option<FontRef<'_>> {
    FontRef::from_index(data, 0)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "these are pixels of one screen"
)]
impl Painter {
    /// The letters are about `size` pixels high: a cell is a whole number of pixels wide, so that lines and blocks join.
    pub fn new(size: f32) -> Self {
        let regular = font(REGULAR).expect("our own font can be read");
        let width = regular.glyph_metrics(&[]).scale(size).advance_width(regular.charmap().map('0'));
        let size = size * width.round() / width;
        let metrics = regular.metrics(&[]).scale(size);
        Self {
            size,
            width: width.round() as usize,
            height: (metrics.ascent + metrics.descent).round() as usize,
            baseline: metrics.ascent.round() as isize,
            context: ScaleContext::new(),
            glyphs: HashMap::new(),
        }
    }

    /// The space around the cells.
    pub fn margin(&self) -> usize {
        self.width
    }

    /// How large a picture is with this many columns and rows.
    pub fn measure(&self, columns: usize, rows: usize) -> (usize, usize) {
        (columns * self.width + 2 * self.margin(), rows * self.height + 2 * self.margin())
    }

    /// The whole screen, with nothing where it is smaller than `columns` and `rows`.
    pub fn paint(&mut self, screen: &Screen, columns: usize, rows: usize) -> Image {
        let (width, height) = self.measure(columns, rows);
        let mut image = Image::filled(width, height, BACKGROUND);
        let cursor = screen.modes.cursor_visible.then(|| screen.cursor());
        for (row, line) in screen.rows().iter().enumerate().take(rows) {
            let top = self.margin() + row * self.height;
            for (column, cell) in line.cells.iter().enumerate().take(columns) {
                let has_cursor = cursor == Some((row, column));
                let (_, behind) = colors(cell.style, has_cursor);
                image.fill((self.margin() + column * self.width, top), (self.width, self.height), behind);
            }
            // Wide ones reach into the cell after them, so letters come after all that is behind them.
            for (column, cell) in line.cells.iter().enumerate().take(columns) {
                self.write(&mut image, cell, self.margin() + column * self.width, top, cursor == Some((row, column)));
            }
        }
        image
    }

    fn write(&mut self, image: &mut Image, cell: &Cell, left: usize, top: usize, has_cursor: bool) {
        let (color, _) = colors(cell.style, has_cursor);
        let line = (self.height / 16).max(1);
        if cell.style.underline {
            image.fill((left, top + self.baseline as usize + line), (self.width, line), color);
        }
        if cell.style.strikethrough {
            image.fill((left, top + self.baseline as usize * 2 / 3), (self.width, line), color);
        }
        if cell.style.hidden {
            return;
        }
        let mut text = String::new();
        cell.push_to(&mut text);
        for character in text.chars().filter(|character| !character.is_whitespace()) {
            let key = (character, cell.style.bold, cell.style.italic);
            if !self.glyphs.contains_key(&key) {
                let drawn = self.draw(character, cell.style.bold, cell.style.italic);
                self.glyphs.insert(key, drawn);
            }
            let Some(glyph) = &self.glyphs[&key] else { continue };
            for y in 0..glyph.height {
                for x in 0..glyph.width {
                    let at = y * glyph.width + x;
                    let (color, alpha) = if glyph.is_colored {
                        let pixel = &glyph.data[at * 4..at * 4 + 4];
                        ([pixel[0], pixel[1], pixel[2]], u32::from(pixel[3]))
                    } else {
                        (color, u32::from(glyph.data[at]))
                    };
                    let alpha = (alpha * SHADES + 127) / 255 * 255 / SHADES;
                    if alpha > 0 {
                        image.blend(left as isize + glyph.left + x as isize, top as isize + glyph.top + y as isize, color, alpha);
                    }
                }
            }
        }
    }

    fn draw(&mut self, character: char, bold: bool, italic: bool) -> Option<Glyph> {
        let ours = [if bold { BOLD } else { REGULAR }, REGULAR];
        let mut fonts = ours.into_iter().chain(SYSTEM.iter().map(|data| &**data));
        let (font, id) = fonts.find_map(|data| {
            let font = font(data)?;
            let id = font.charmap().map(character);
            (id != 0).then_some((font, id))
        })?;
        let mut scaler = self.context.builder(font).size(self.size).hint(true).build();
        let sources = [Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline];
        let slant = italic.then(|| Transform::skew(Angle::from_degrees(12.0), Angle::from_degrees(0.0)));
        let image = Render::new(&sources).format(Format::Alpha).transform(slant).render(&mut scaler, id)?;
        let (width, height) = (image.placement.width as usize, image.placement.height as usize);
        if image.content != Content::Color {
            let (left, top) = (image.placement.left as isize, self.baseline - image.placement.top as isize);
            return Some(Glyph { left, top, width, height, data: image.data, is_colored: false });
        }
        // Pictures of emoji only come in a few sizes, and fill two cells.
        let scale = (2.0 * self.width as f32 / width as f32).min(self.height as f32 / height as f32);
        let (wide, high) = ((width as f32 * scale) as usize, (height as f32 * scale) as usize);
        let mut data = Vec::with_capacity(wide * high * 4);
        for y in 0..high {
            for x in 0..wide {
                data.extend(average(&image.data, (width, height), (x, y), scale));
            }
        }
        let (left, top) = ((2 * self.width - wide) / 2, (self.height - high) / 2);
        Some(Glyph { left: left as isize, top: top as isize, width: wide, height: high, data, is_colored: true })
    }
}

/// The colour of all pixels that become the one at `x` and `y`.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "these are pixels")]
fn average(data: &[u8], (width, height): (usize, usize), (x, y): (usize, usize), scale: f32) -> [u8; 4] {
    let range = |at: usize, most: usize| {
        let from = ((at as f32 / scale) as usize).min(most - 1);
        from..(((at + 1) as f32 / scale) as usize).clamp(from + 1, most)
    };
    let (mut sums, mut count) = ([0u32; 4], 0);
    for row in range(y, height) {
        for column in range(x, width) {
            let pixel = &data[(row * width + column) * 4..][..4];
            let alpha = u32::from(pixel[3]);
            for (sum, part) in sums.iter_mut().zip(&pixel[..3]) {
                *sum += u32::from(*part) * alpha;
            }
            sums[3] += alpha;
            count += 1;
        }
    }
    let alpha = sums[3].max(1);
    [(sums[0] / alpha) as u8, (sums[1] / alpha) as u8, (sums[2] / alpha) as u8, (sums[3] / count) as u8]
}

/// The colour of a letter, and of what is behind it.
fn colors(style: Style, has_cursor: bool) -> (Rgb, Rgb) {
    let (mut color, mut behind) = (rgb(style.color, FOREGROUND), rgb(style.background, BACKGROUND));
    if style.inverse != has_cursor {
        std::mem::swap(&mut color, &mut behind);
    }
    if style.dim {
        color = [0, 1, 2].map(|part| mix(behind[part], color[part], 140));
    }
    (color, behind)
}

fn rgb(color: Color, default: Rgb) -> Rgb {
    match color {
        Color::Default => default,
        Color::Rgb(red, green, blue) => [red, green, blue],
        Color::Palette(index @ 0..16) => PALETTE[usize::from(index)],
        // A cube of 6 steps for each part, and then greys.
        Color::Palette(index @ 16..232) => {
            let index = index - 16;
            [index / 36, index / 6 % 6, index % 6].map(|step| if step == 0 { 0 } else { 55 + step * 40 })
        }
        Color::Palette(index) => [8 + (index - 232) * 10; 3],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn painted(text: &str) -> (Painter, Image) {
        let mut screen = Screen::new(10, 2);
        screen.feed(b"\x1b[?25l");
        screen.feed(text.as_bytes());
        let mut painter = Painter::new(16.0);
        let image = painter.paint(&screen, 10, 2);
        (painter, image)
    }

    fn has(image: &Image, color: Rgb) -> bool {
        image.pixels.as_chunks::<3>().0.contains(&color)
    }

    #[test]
    fn letters_and_what_is_behind_them_have_their_colours() {
        let (painter, image) = painted("\x1b[31;44mM\x1b[0m");
        assert_eq!((image.width, image.height), painter.measure(10, 2));
        assert!(has(&image, PALETTE[1]) && has(&image, PALETTE[4]) && !has(&image, FOREGROUND));
        assert!(!has(&painted("\x1b[8;31mM").1, PALETTE[1]), "hidden");
        assert!(has(&painted("\x1b[7mM").1, FOREGROUND), "inverse");
    }

    #[test]
    fn lines_and_blocks_join() {
        let (painter, image) = painted("\u{2588}\u{2588}\u{2500}\u{2500}");
        let margin = painter.margin();
        let pixel = |x: usize, y: usize| &image.pixels[(y * image.width + x) * 3..][..3];
        for x in margin..margin + 2 * painter.width {
            assert_eq!(pixel(x, margin + painter.height / 2), FOREGROUND, "{x}");
        }
        let line = (margin..margin + painter.height).find(|y| pixel(margin + 2 * painter.width + 1, *y) != BACKGROUND).unwrap();
        for x in margin + 2 * painter.width..margin + 4 * painter.width {
            assert_ne!(pixel(x, line), BACKGROUND, "{x}");
        }
    }

    #[test]
    fn palettes_are_those_of_xterm() {
        assert_eq!(rgb(Color::Palette(196), FOREGROUND), [255, 0, 0]);
        assert_eq!(rgb(Color::Palette(244), FOREGROUND), [128, 128, 128]);
    }
}
