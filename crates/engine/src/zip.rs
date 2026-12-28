//! Archives, as other tools write and read them.

use std::io::{Read, Write};

use flate2::{Compression, Crc, read::DeflateDecoder, write::DeflateEncoder};

const FILE: u32 = 0x0403_4b50;
const ENTRY: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
/// 1980-01-01, the first day the format knows.
const DAY: u16 = 0x21;
const DEFLATED: u16 = 8;
const UTF8: u16 = 0x800;

#[derive(Default)]
pub struct Archive {
    content: Vec<u8>,
    /// The list of the files, which comes last.
    index: Vec<u8>,
    count: u16,
}

fn put(out: &mut Vec<u8>, numbers: &[u16]) {
    out.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
}

fn put_long(out: &mut Vec<u8>, numbers: &[u32]) {
    out.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
}

/// Archives of 4 GB and more need another format.
fn length(size: usize) -> u32 {
    u32::try_from(size).unwrap_or(u32::MAX)
}

impl Archive {
    pub fn add(&mut self, name: &str, content: &[u8]) {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
        let packed = encoder.write_all(content).and_then(|()| encoder.finish()).unwrap_or_default();
        let mut crc = Crc::new();
        crc.update(content);
        let place = length(self.content.len());
        let sizes = [crc.sum(), length(packed.len()), length(content.len())];
        let name_length = u16::try_from(name.len()).unwrap_or(u16::MAX);

        put_long(&mut self.content, &[FILE]);
        put(&mut self.content, &[20, UTF8, DEFLATED, 0, DAY]);
        put_long(&mut self.content, &sizes);
        put(&mut self.content, &[name_length, 0]);
        self.content.extend(name.as_bytes());
        self.content.extend(packed);

        put_long(&mut self.index, &[ENTRY]);
        put(&mut self.index, &[20, 20, UTF8, DEFLATED, 0, DAY]);
        put_long(&mut self.index, &sizes);
        put(&mut self.index, &[name_length, 0, 0, 0, 0]);
        put_long(&mut self.index, &[0, place]);
        self.index.extend(name.as_bytes());
        self.count += 1;
    }

    pub fn finish(mut self) -> Vec<u8> {
        let place = length(self.content.len());
        self.content.extend(&self.index);
        put_long(&mut self.content, &[END]);
        put(&mut self.content, &[0, 0, self.count, self.count]);
        put_long(&mut self.content, &[length(self.index.len()), place]);
        put(&mut self.content, &[0]);
        self.content
    }
}

/// The files of an archive, or nothing if it is none.
pub fn read(archive: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let short = |at: usize| Some(usize::from(u16::from_le_bytes(archive.get(at..at + 2)?.try_into().ok()?)));
    let long = |at: usize| usize::try_from(u32::from_le_bytes(archive.get(at..at + 4)?.try_into().ok()?)).ok();
    let end = (0..=archive.len().checked_sub(22)?).rev().find(|at| archive[*at..].starts_with(&END.to_le_bytes()))?;
    let mut at = long(end + 16)?;
    let mut files = Vec::new();
    for _ in 0..short(end + 10)? {
        if long(at)? != ENTRY as usize {
            return None;
        }
        let (kind, packed, name, extra) = (short(at + 10)?, long(at + 20)?, short(at + 28)?, short(at + 30)? + short(at + 32)?);
        let place = long(at + 42)?;
        let title = String::from_utf8_lossy(archive.get(at + 46..at + 46 + name)?).into_owned();
        let start = place + 30 + short(place + 26)? + short(place + 28)?;
        let packed = archive.get(start..start + packed)?;
        let mut content = Vec::new();
        if kind == usize::from(DEFLATED) {
            DeflateDecoder::new(packed).read_to_end(&mut content).ok()?;
        } else {
            content.extend(packed);
        }
        files.push((title, content));
        at += 46 + name + extra;
    }
    Some(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_wrote() {
        let mut archive = Archive::default();
        archive.add("a.txt", b"one");
        archive.add("deep/b.bin", &[7; 1000]);
        let written = archive.finish();
        assert!(written.len() < 500);
        let files = read(&written).unwrap();
        assert_eq!(files, [("a.txt".to_owned(), b"one".to_vec()), ("deep/b.bin".to_owned(), vec![7; 1000])]);
        assert_eq!(read(b"nothing of the kind, but long enough"), None);
    }
}
