//! The container that browsers and video players expect encoded pictures in.

/// One encoded picture.
pub struct Part {
    /// Milliseconds after the video begins.
    pub at: u64,
    pub is_key: bool,
    pub data: Vec<u8>,
}

/// How far apart parts of a cluster may be, which counts them with 16 bits.
const CLUSTER: u64 = 30_000;

/// An element: its id, the length of its content, and that.
fn element(id: &[u8], content: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend((content.len() as u64 | 1 << 56).to_be_bytes());
    out.extend(content);
    out
}

fn number(id: &[u8], value: u64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let used = bytes.iter().position(|byte| *byte != 0).unwrap_or(7);
    element(id, &bytes[used..])
}

fn text(id: &[u8], value: &str) -> Vec<u8> {
    element(id, value.as_bytes())
}

/// `parts` as a file that lasts `length` milliseconds.
pub fn file(width: u64, height: u64, parts: &[Part], length: u64) -> Vec<u8> {
    let head = [
        number(&[0x42, 0x86], 1),
        number(&[0x42, 0xF7], 1),
        number(&[0x42, 0xF2], 4),
        number(&[0x42, 0xF3], 8),
        text(&[0x42, 0x82], "webm"),
        number(&[0x42, 0x87], 2),
        number(&[0x42, 0x85], 2),
    ];
    #[expect(clippy::cast_precision_loss, reason = "no video is that long")]
    let duration = element(&[0x44, 0x89], &(length as f64).to_be_bytes());
    let info = [
        // Times are in milliseconds.
        number(&[0x2A, 0xD7, 0xB1], 1_000_000),
        duration,
        text(&[0x4D, 0x80], "EveryTest"),
        text(&[0x57, 0x41], "EveryTest"),
    ];
    let size = [number(&[0xB0], width), number(&[0xBA], height)];
    let track = [
        number(&[0xD7], 1),
        number(&[0x73, 0xC5], 1),
        number(&[0x83], 1),
        number(&[0x9C], 0),
        text(&[0x86], "V_VP8"),
        element(&[0xE0], &size.concat()),
    ];
    let tracks = element(&[0xAE], &track.concat());

    let mut segment = element(&[0x15, 0x49, 0xA9, 0x66], &info.concat());
    segment.extend(element(&[0x16, 0x54, 0xAE, 0x6B], &tracks));
    let mut rest = parts;
    while let Some(first) = rest.first() {
        let count = rest.iter().take_while(|part| part.at - first.at < CLUSTER).count();
        let mut cluster = number(&[0xE7], first.at);
        for (index, part) in rest[..count].iter().enumerate() {
            let after = u16::try_from(part.at - first.at).unwrap_or(u16::MAX);
            let mut block = vec![0x81];
            block.extend(after.to_be_bytes());
            block.push(0);
            block.extend(&part.data);
            // Players that jump to a moment look for the picture that lasts until then.
            let next = rest.get(index + 1).map_or(length, |next| next.at);
            let mut group = element(&[0xA1], &block);
            group.extend(number(&[0x9B], next.saturating_sub(part.at).max(1)));
            if !part.is_key {
                // One that builds on another says so; which one does not matter to anybody.
                group.extend(element(&[0xFB], &(-1_i64).to_be_bytes()));
            }
            cluster.extend(element(&[0xA0], &group));
        }
        segment.extend(element(&[0x1F, 0x43, 0xB6, 0x75], &cluster));
        rest = &rest[count..];
    }
    let mut file = element(&[0x1A, 0x45, 0xDF, 0xA3], &head.concat());
    file.extend(element(&[0x18, 0x53, 0x80, 0x67], &segment));
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begins_like_a_video() {
        let parts = [0, 40, 40_000].map(|at| Part { at, is_key: at == 0, data: vec![1, 2, 3] });
        let file = file(320, 200, &parts, 41_000);
        assert!(file.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]));
        let count = |id: &[u8]| file.windows(id.len()).filter(|here| *here == id).count();
        assert_eq!(count(&[0x1F, 0x43, 0xB6, 0x75]), 2);
        let lasts = |duration| count(&number(&[0x9B], duration));
        assert_eq!([lasts(40), lasts(39_960), lasts(1000)], [1, 1, 1]);
        assert_eq!(number(&[0xE7], 0x1234), [0xE7, 1, 0, 0, 0, 0, 0, 0, 2, 0x12, 0x34]);
    }
}
