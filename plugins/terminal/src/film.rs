//! Videos of terminals. What programs print is kept with its time, and only drawn when someone wants the video.

use std::{collections::HashMap, fmt::Write as _, fs, io, path::Path, time::Duration};

use gif::{DisposalMethod, Encoder, Frame, Repeat};
use serde_json::json;
use tokio::time::Instant;

use crate::{picture::Painter, screen::Screen};

/// The least time between two pictures.
const PAUSE: Duration = Duration::from_millis(100);
/// Long videos get fewer pictures in a second, so that they do not take forever to write.
const MOST_PICTURES: u32 = 300;
/// How long the last picture shows.
const REST: Duration = Duration::from_secs(3);
/// A program that prints without an end would fill the memory.
const MOST: usize = 32 << 20;
const LETTERS: f32 = 16.0;

enum Event {
    Printed(Vec<u8>),
    Resized(usize, usize),
}

/// What a terminal showed since `began`.
pub struct Film {
    began: Instant,
    events: Vec<(Duration, Event)>,
    size: usize,
}

impl Film {
    pub fn new() -> Self {
        Self { began: Instant::now(), events: Vec::new(), size: 0 }
    }

    /// Another program starts, on an empty screen.
    pub fn start(&mut self, columns: usize, rows: usize) {
        self.resize(columns, rows);
        self.print(b"\x1bc");
    }

    pub fn resize(&mut self, columns: usize, rows: usize) {
        self.events.push((self.began.elapsed(), Event::Resized(columns, rows)));
    }

    pub fn print(&mut self, bytes: &[u8]) {
        if self.size < MOST {
            self.size += bytes.len();
            self.events.push((self.began.elapsed(), Event::Printed(bytes.to_vec())));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// The largest screen there was.
    fn bounds(&self) -> (usize, usize) {
        self.events.iter().fold((2, 2), |(most_columns, most_rows), (_, event)| match event {
            Event::Resized(columns, rows) => (most_columns.max(*columns), most_rows.max(*rows)),
            Event::Printed(_) => (most_columns, most_rows),
        })
    }

    /// As an animated GIF, which everything that shows pictures can play.
    pub fn save_gif(&self, path: &Path) -> io::Result<()> {
        let (columns, rows) = self.bounds();
        let mut painter = Painter::new(LETTERS);
        let (width, height) = painter.measure(columns, rows);
        let side = |side: usize| u16::try_from(side).map_err(io::Error::other);
        let mut encoder = Encoder::new(io::BufWriter::new(fs::File::create(path)?), side(width)?, side(height)?, &[])
            .map_err(io::Error::other)?;
        encoder.set_repeat(Repeat::Infinite).map_err(io::Error::other)?;

        let mut screen = Screen::new(columns, rows);
        let begin = self.events.first().map_or(Duration::ZERO, |(at, _)| *at);
        let end = self.events.last().map_or(begin, |(at, _)| *at);
        let pause = PAUSE.max((end - begin) / MOST_PICTURES);
        let mut shown: Option<(Duration, Frame<'static>, Vec<u8>)> = None;
        let mut events = self.events.iter().peekable();
        while let Some((at, event)) = events.next() {
            match event {
                Event::Printed(bytes) => screen.feed(bytes),
                Event::Resized(columns, rows) => screen.resize(*columns, *rows),
            }
            // Only what stays for a moment is worth a picture.
            let is_brief = |next: Duration| {
                let is_soon = next < *at + pause && (screen.modes.is_drawing || !is_due(&shown, next - begin, pause));
                is_soon || hundredths(next) == hundredths(*at)
            };
            if events.peek().is_some_and(|(next, _)| is_brief(*next)) {
                continue;
            }
            let image = painter.paint(&screen, columns, rows);
            let Some((first, last)) = changed_lines(shown.as_ref().map(|(_, _, pixels)| pixels), &image.pixels, width) else {
                continue;
            };
            let part = first * width * 3..last * width * 3;
            let before = shown.as_ref().map(|(_, _, pixels)| &pixels[part.clone()]);
            let mut frame = frame(side(width)?, side(last - first)?, &image.pixels[part], before);
            frame.top = side(first)?;
            frame.dispose = DisposalMethod::Keep;
            let at = *at - begin;
            if let Some((since, before, _)) = shown.replace((at, frame, image.pixels)) {
                write(&mut encoder, before, since, at)?;
            }
        }
        if let Some((since, last, _)) = shown {
            write(&mut encoder, last, since, since + REST)?;
        }
        Ok(())
    }

    /// As asciinema records it.
    pub fn save_cast(&self, path: &Path) -> io::Result<()> {
        let (columns, rows) = self.bounds();
        let mut out = format!("{}\n", json!({ "version": 2, "width": columns, "height": rows }));
        // Characters may be cut in two between events.
        let mut left: Vec<u8> = Vec::new();
        for (at, event) in &self.events {
            let (kind, data) = match event {
                Event::Resized(columns, rows) => ("r", format!("{columns}x{rows}")),
                Event::Printed(bytes) => {
                    left.extend(bytes);
                    let whole = match std::str::from_utf8(&left) {
                        Err(error) if error.error_len().is_none() => error.valid_up_to(),
                        _ => left.len(),
                    };
                    ("o", String::from_utf8_lossy(&left.drain(..whole).collect::<Vec<_>>()).into_owned())
                }
            };
            let _ = writeln!(out, "{}", json!([at.as_secs_f64(), kind, data]));
        }
        fs::write(path, out)
    }
}

/// Whether the picture that is shown was there long enough by `now`.
fn is_due(shown: &Option<(Duration, Frame<'static>, Vec<u8>)>, now: Duration, pause: Duration) -> bool {
    shown.as_ref().is_none_or(|(since, ..)| now >= *since + pause)
}

/// The first line of pixels that is new, and the one after the last.
fn changed_lines(before: Option<&Vec<u8>>, now: &[u8], width: usize) -> Option<(usize, usize)> {
    let lines = now.chunks_exact(width * 3);
    let Some(before) = before else { return Some((0, lines.len())) };
    let mut changed =
        before.chunks_exact(width * 3).zip(lines).enumerate().filter(|(_, (before, now))| before != now).map(|(at, _)| at);
    let first = changed.next()?;
    Some((first, changed.next_back().unwrap_or(first) + 1))
}

/// What changed since `before`, with a palette of its own. Terminals rarely show more colours than fit in one.
fn frame(width: u16, height: u16, pixels: &[u8], before: Option<&[u8]>) -> Frame<'static> {
    /// What is as it was stays, which is a lot less to write.
    const SAME: u8 = 0;
    let mut palette = vec![0; 3];
    let mut known = HashMap::new();
    let mut indices = Vec::with_capacity(pixels.len() / 3);
    let mut last = None;
    let before = before.map(|before| before.as_chunks::<3>().0);
    for (at, color) in pixels.as_chunks::<3>().0.iter().enumerate() {
        if before.is_some_and(|before| before[at] == *color) {
            indices.push(SAME);
            continue;
        }
        // Most pixels are like the one before.
        let index = match last {
            Some((before, index)) if before == color => index,
            _ => match known.get(color) {
                Some(index) => *index,
                None => {
                    let Ok(index) = u8::try_from(known.len() + 1) else {
                        return Frame::from_rgb_speed(width, height, pixels, 30);
                    };
                    palette.extend(color);
                    known.insert(color, index);
                    index
                }
            },
        };
        last = Some((color, index));
        indices.push(index);
    }
    Frame::from_palette_pixels(width, height, indices, palette, Some(SAME))
}

/// How a GIF counts time.
fn hundredths(time: Duration) -> u128 {
    time.as_millis() / 10
}

/// Shows `frame` from `since` to `until`.
fn write<W: io::Write>(encoder: &mut Encoder<W>, mut frame: Frame<'static>, since: Duration, until: Duration) -> io::Result<()> {
    frame.delay = u16::try_from(hundredths(until) - hundredths(since)).unwrap_or(u16::MAX);
    encoder.write_frame(&frame).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(events: Vec<(u64, Event)>) -> Film {
        let events = events.into_iter().map(|(at, event)| (Duration::from_millis(at), event)).collect();
        Film { began: Instant::now(), events, size: 0 }
    }

    fn printed(at: u64, text: &str) -> (u64, Event) {
        (at, Event::Printed(text.as_bytes().to_vec()))
    }

    fn delays(film: &Film, name: &str) -> Vec<u16> {
        let path = std::env::temp_dir().join(format!("everytest-{}-{name}.gif", std::process::id()));
        film.save_gif(&path).unwrap();
        let mut decoder = gif::DecodeOptions::new().read_info(fs::File::open(&path).unwrap()).unwrap();
        let mut delays = Vec::new();
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            delays.push(frame.delay);
        }
        fs::remove_file(path).unwrap();
        delays
    }

    #[test]
    fn shows_every_picture_for_as_long_as_it_was_there() {
        let size = (0, Event::Resized(20, 4));
        let film = film(vec![size, printed(0, "one"), printed(500, "\r\ntwo"), printed(1500, "\x1b[0m"), printed(2000, "!")]);
        assert_eq!(delays(&film, "slow"), [50, 150, 300], "what changes nothing gets no picture");
    }

    #[test]
    fn leaves_out_what_nobody_could_see() {
        let mut events = vec![(5000, Event::Resized(20, 4))];
        events.extend((0..100).map(|at| printed(5000 + at * 10, &format!("\r{at}"))));
        let delays = delays(&film(events), "fast");
        assert!((8..=13).contains(&delays.len()), "{delays:?}");
        assert_eq!(delays.iter().map(|delay| u64::from(*delay)).sum::<u64>(), 99 + 300);
    }

    #[test]
    fn a_cast_has_whole_characters() {
        let path = std::env::temp_dir().join(format!("everytest-{}.cast", std::process::id()));
        let cut = |bytes: &[u8]| Event::Printed(bytes.to_vec());
        film(vec![(0, Event::Resized(20, 4)), (5, cut(&[b'a', 0xE2, 0x9C])), (10, cut(&[0x93]))]).save_cast(&path).unwrap();
        let cast = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        let lines: Vec<_> = cast.lines().skip(1).collect();
        assert_eq!(lines, [r#"[0.0,"r","20x4"]"#, r#"[0.005,"o","a"]"#, "[0.01,\"o\",\"\u{2713}\"]"]);
    }
}
