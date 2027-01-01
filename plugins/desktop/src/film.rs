//! Videos of an app: pictures of its window, taken again and again, as VP8 in a WebM file.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_webm::{Part, file};
use vp8_encoder::{Encoder, EncoderConfig};

/// The least time between two pictures.
const PAUSE: Duration = Duration::from_millis(100);
/// How long apps may take to draw what a test did last.
const DRAWS_WITHIN: Duration = Duration::from_millis(100);
/// How long the last picture shows at least.
const REST: Duration = Duration::from_secs(1);
const BITS_A_SECOND: u32 = 4_000_000;
/// Each picture makes the one before sharper, until nothing is left to add.
const SHARPENS: u32 = 5;

pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// From the top left, four bytes each, blue first.
    pub colors: Vec<u8>,
}

/// Takes a picture of the app.
pub type Camera = Box<dyn FnMut() -> Result<Picture> + Send>;

/// What films. It goes on when the app starts again.
#[derive(Default)]
pub struct Films {
    stage: Arc<Mutex<Stage>>,
    /// Dropped when the film ends.
    going: Mutex<Option<mpsc::Sender<()>>>,
}

#[derive(Default)]
struct Stage {
    camera: Option<Camera>,
    filmed: Option<Filmed>,
}

impl Stage {
    fn take(&mut self) {
        if let (Some(camera), Some(filmed)) = (&mut self.camera, &mut self.filmed) {
            let taken = camera().and_then(|picture| filmed.add(picture));
            filmed.missed = taken.err().or(filmed.missed.take());
        }
    }
}

impl Films {
    /// Films this app from now on.
    pub fn point_at(&self, camera: Camera) {
        self.stage.lock().unwrap().camera = Some(camera);
    }

    /// Takes a last picture of the app, which is about to stop.
    pub async fn leave(&self) -> Result<()> {
        if self.going.lock().unwrap().is_some() {
            tokio::time::sleep(DRAWS_WITHIN).await;
        }
        self.on_stage(|stage| {
            stage.take();
            stage.camera = None;
        })
        .await
    }

    pub fn begin(&self) {
        self.stage.lock().unwrap().filmed = Some(Filmed::new());
        let stage = Arc::clone(&self.stage);
        let (going, ended) = mpsc::channel();
        *self.going.lock().unwrap() = Some(going);
        thread::spawn(move || {
            let mut pause = Duration::ZERO;
            while ended.recv_timeout(pause) == Err(mpsc::RecvTimeoutError::Timeout) {
                let began = Instant::now();
                stage.lock().unwrap().take();
                // The app needs the computer more than its film does.
                pause = PAUSE.max(began.elapsed() * 3);
            }
        });
    }

    /// Writes what was filmed to `to`, with how the app looks now, or forgets it.
    pub async fn end(&self, to: Option<PathBuf>) -> Result<()> {
        let going = self.going.lock().unwrap().take();
        if going.is_some() && to.is_some() {
            tokio::time::sleep(DRAWS_WITHIN).await;
        }
        drop(going);
        self.on_stage(move |stage| {
            if to.is_some() {
                stage.take();
            }
            match (stage.filmed.take(), to) {
                (Some(filmed), Some(to)) => fs::write(to, filmed.end()?).map_err(PluginError::internal),
                _ => Ok(()),
            }
        })
        .await?
    }

    async fn on_stage<T: Send + 'static>(&self, act: impl FnOnce(&mut Stage) -> T + Send + 'static) -> Result<T> {
        let stage = Arc::clone(&self.stage);
        let acted = tokio::task::spawn_blocking(move || act(&mut stage.lock().unwrap())).await;
        acted.map_err(|_| PluginError::internal("the film broke off"))
    }
}

struct Filmed {
    began: Instant,
    encoder: Option<(Encoder, Picture)>,
    /// How often the last picture was encoded.
    times: u32,
    parts: Vec<Part>,
    /// The largest picture.
    size: (usize, usize),
    /// Why there was no picture.
    missed: Option<PluginError>,
}

impl Filmed {
    fn new() -> Self {
        Self { began: Instant::now(), encoder: None, times: 0, parts: Vec::new(), size: (0, 0), missed: None }
    }

    fn add(&mut self, picture: Picture) -> Result<()> {
        let encoder = match self.encoder.take() {
            Some((encoder, last)) if (last.width, last.height) == (picture.width, picture.height) => {
                self.times = if last.colors == picture.colors { self.times } else { 0 };
                encoder
            }
            // A window of another size begins anew, which a video may.
            _ => {
                self.times = 0;
                self.size = (self.size.0.max(picture.width), self.size.1.max(picture.height));
                let size = |side| u32::try_from(side).unwrap_or_default();
                let config = EncoderConfig::new(size(picture.width), size(picture.height), 10, BITS_A_SECOND);
                Encoder::new(config).map_err(PluginError::internal)?
            }
        };
        self.encoder = Some((encoder, picture));
        if self.times < SHARPENS { self.encode() } else { Ok(()) }
    }

    /// Encodes the last picture once more.
    fn encode(&mut self) -> Result<()> {
        let Some((encoder, picture)) = &mut self.encoder else { return Ok(()) };
        let colors = to_yuv(picture);
        let (width, height) = (encoder.config().width, encoder.config().height);
        let yuv = vp8_encoder::Picture::from_i420(&colors, width, height);
        let yuv = yuv.ok_or_else(|| PluginError::internal("the picture has another size"))?;
        // Without a part, this one comes again: too much changed at once.
        if let Some(part) = encoder.encode(&yuv, false).map_err(PluginError::internal)? {
            let at = if self.parts.is_empty() { Duration::ZERO } else { self.began.elapsed() };
            self.parts.push(Part { at: millis(at), is_key: part.keyframe, data: part.data });
            self.times += 1;
        }
        Ok(())
    }

    fn end(mut self) -> Result<Vec<u8>> {
        // Players stop at the last picture, so it comes again when the video ends.
        self.encode()?;
        let Some(last) = self.parts.last().map(|part| part.at) else {
            return Err(self.missed.unwrap_or_else(|| PluginError::invalid("the app was not there to be filmed")));
        };
        let length = last + millis(REST);
        Ok(file(self.size.0 as u64, self.size.1 as u64, &self.parts, length))
    }
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// The colors as video has them: how bright each dot is, then the blue and the red of every four.
fn to_yuv(Picture { width, height, colors }: &Picture) -> Vec<u8> {
    let (colors, _) = colors.as_chunks::<4>();
    let mix = |color: [i32; 3], [blue, green, red]: [i32; 3], base: i32| {
        let sum = color[0] * blue + color[1] * green + color[2] * red;
        u8::try_from(((sum + 128) >> 8) + base).unwrap_or(u8::MAX)
    };
    let mut yuv = Vec::with_capacity(width * height * 3 / 2 + width + height);
    yuv.extend(colors.iter().map(|&[blue, green, red, _]| mix([blue, green, red].map(i32::from), [25, 129, 66], 16)));
    for parts in [[112, -74, -38], [-18, -94, 112]] {
        for top in (0..*height).step_by(2) {
            for left in (0..*width).step_by(2) {
                let (right, bottom) = ((left + 1).min(width - 1), (top + 1).min(height - 1));
                let dots = [(left, top), (right, top), (left, bottom), (right, bottom)].map(|(x, y)| colors[y * width + x]);
                let middle = [0, 1, 2].map(|color| dots.iter().map(|dot| i32::from(dot[color])).sum::<i32>() / 4);
                yuv.push(mix(middle, parts, 128));
            }
        }
    }
    yuv
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(width: usize, height: usize, color: [u8; 4]) -> Picture {
        Picture { width, height, colors: color.repeat(width * height) }
    }

    #[test]
    fn mixes_colors_as_video_has_them() {
        let yuv = |color| to_yuv(&plain(3, 3, color));
        assert_eq!(yuv([255, 255, 255, 0]), [[235; 9].as_slice(), &[128; 8]].concat());
        assert_eq!(yuv([0, 0, 0, 0]), [[16; 9].as_slice(), &[128; 8]].concat());
        assert_eq!(yuv([0, 0, 255, 0]), [[82; 9].as_slice(), &[90; 4], &[240; 4]].concat());
    }

    #[test]
    fn keeps_what_changes() {
        let mut filmed = Filmed::new();
        let mut add = |picture| {
            filmed.add(picture).unwrap();
            filmed.parts.len()
        };
        let still = (0..20).map(|_| add(plain(40, 30, [9, 9, 9, 0]))).last();
        assert_eq!(still, Some(SHARPENS as usize), "nothing changes any more");
        assert_eq!(add(plain(40, 30, [200, 9, 9, 0])), SHARPENS as usize + 1);
        assert_eq!(add(plain(60, 20, [200, 9, 9, 0])), SHARPENS as usize + 2);
        let keys: Vec<_> = filmed.parts.iter().map(|part| part.is_key).collect();
        assert_eq!(keys, [true, false, false, false, false, false, true], "another size begins anew");
        assert_eq!(filmed.size, (60, 30));
        assert!(filmed.end().unwrap().starts_with(&[0x1A, 0x45, 0xDF, 0xA3]));
    }

    #[test]
    fn says_why_there_is_no_picture() {
        assert_eq!(Filmed::new().end().unwrap_err().message, "the app was not there to be filmed");
        let missed = Some(PluginError::invalid("the app has no window"));
        assert_eq!(Filmed { missed, ..Filmed::new() }.end().unwrap_err().message, "the app has no window");
    }

    #[tokio::test]
    async fn films_the_app_that_is_there() {
        let path = std::env::temp_dir().join(format!("everytest-film-{}.webm", std::process::id()));
        let films = Films::default();
        films.end(Some(path.clone())).await.unwrap();
        assert!(!path.exists(), "nothing was filmed");
        films.point_at(Box::new(|| Ok(plain(40, 30, [9, 9, 9, 0]))));
        films.begin();
        tokio::time::sleep(Duration::from_millis(300)).await;
        films.leave().await.unwrap();
        films.end(Some(path.clone())).await.unwrap();
        assert!(fs::metadata(&path).unwrap().len() > 100);
        fs::remove_file(path).unwrap();
    }

    /// A camera that counts its pictures, each of which looks different.
    fn counting() -> (Camera, Arc<Mutex<u8>>) {
        let count = Arc::new(Mutex::new(0));
        let counted = Arc::clone(&count);
        let camera = move || {
            let mut count = counted.lock().unwrap();
            *count += 1;
            Ok(plain(40, 30, [*count, 9, 9, 0]))
        };
        (Box::new(camera), count)
    }

    #[tokio::test]
    async fn takes_a_last_picture_before_the_app_stops_and_when_the_film_ends() {
        let films = Films::default();
        // Without `begin`, no picture is taken in between.
        films.stage.lock().unwrap().filmed = Some(Filmed::new());
        let (camera, count) = counting();
        films.point_at(camera);
        films.leave().await.unwrap();
        assert_eq!(*count.lock().unwrap(), 1);
        let (camera, count) = counting();
        films.point_at(camera);
        let path = std::env::temp_dir().join(format!("everytest-last-{}.webm", std::process::id()));
        films.end(Some(path.clone())).await.unwrap();
        assert_eq!(*count.lock().unwrap(), 1);
        fs::remove_file(path).unwrap();
        films.stage.lock().unwrap().filmed = Some(Filmed::new());
        films.end(None).await.unwrap();
        assert_eq!(*count.lock().unwrap(), 1, "nobody wants this film");
    }
}
