//! Makes what a machine starts from out of the files that Ubuntu publishes: its kernel, and an archive that the kernel unpacks
//! into memory. Needs no rights and no tools of this computer.

use std::io::{self, Read, Write};

use flate2::read::GzDecoder;
use tar::{Archive, EntryType};

const FOLDER: u32 = 0o040000;
const FILE: u32 = 0o100000;
const LINK: u32 = 0o120000;

/// Takes the kernel out of a compressed one for x86: its header says where that is and how long.
pub fn unpack_kernel(packed: &[u8]) -> io::Result<Vec<u8>> {
    let wrong = |what: &str| io::Error::new(io::ErrorKind::InvalidData, format!("the kernel {what}"));
    let number = |at: usize| packed.get(at..at + 4).map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()) as usize);
    if packed.get(0x202..0x206) != Some(b"HdrS") {
        return Err(wrong("has no header"));
    }
    let (Some(offset), Some(length)) = (number(0x248), number(0x24C)) else { return Err(wrong("ends too early")) };
    let start = (packed[0x1F1] as usize + 1) * 512 + offset;
    // The last 4 bytes are the size of what was compressed.
    let payload = packed.get(start..start + length.saturating_sub(4)).ok_or_else(|| wrong("ends too early"))?;
    let kernel = unpack_zstd(payload)?;
    if kernel.starts_with(b"\x7fELF") { Ok(kernel) } else { Err(wrong("is not a program")) }
}

pub fn unpack_zstd(packed: &[u8]) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(packed).map_err(io::Error::other)?;
    decoder.read_to_end(&mut content)?;
    Ok(content)
}

/// The archive with the files of a package of Debian's kind. That of the modules is not compressed, as they are.
pub fn package_data(package: &[u8]) -> io::Result<&[u8]> {
    let wrong = || io::Error::new(io::ErrorKind::InvalidData, "not a package");
    let mut rest = package.strip_prefix(b"!<arch>\n").ok_or_else(wrong)?;
    while rest.len() >= 60 {
        let (header, after) = rest.split_at(60);
        let size: usize =
            std::str::from_utf8(&header[48..58]).ok().and_then(|size| size.trim().parse().ok()).ok_or_else(wrong)?;
        let content = after.get(..size).ok_or_else(wrong)?;
        if header.starts_with(b"data.tar ") {
            return Ok(content);
        }
        rest = after.get(size + size % 2..).unwrap_or_default();
    }
    Err(wrong())
}

/// Writes the archive that a kernel unpacks as its first files.
pub struct Files<W> {
    out: W,
    count: u32,
    written: usize,
}

struct About {
    mode: u32,
    owner: (u32, u32),
    links: u32,
    device: (u32, u32),
}

impl<W: Write> Files<W> {
    pub fn new(out: W) -> Self {
        Self { out, count: 0, written: 0 }
    }

    /// Adds all of a packed folder, with its owners and rights.
    pub fn add_folder(&mut self, packed: &[u8]) -> io::Result<()> {
        let mut archive = Archive::new(GzDecoder::new(packed));
        for entry in archive.entries()? {
            let mut entry = entry?;
            let path = entry.path_bytes().into_owned();
            let path = String::from_utf8_lossy(&path).trim_start_matches("./").trim_end_matches('/').to_owned();
            if path.is_empty() {
                continue;
            }
            let (kind, header) = (entry.header().entry_type(), entry.header());
            let mode = header.mode()? & 0o7777;
            let owner = (header.uid()? as u32, header.gid()? as u32);
            let target = entry.link_name_bytes().map(|target| target.into_owned()).unwrap_or_default();
            let about = |kind| About { mode: kind | mode, owner, links: 1, device: (0, 0) };
            match kind {
                EntryType::Directory => self.add(&path, &About { links: 2, ..about(FOLDER) }, &[])?,
                EntryType::Symlink => self.add(&path, &about(LINK), &target)?,
                // The same file under a second name: a link does what programs need of it.
                EntryType::Link => {
                    let target = format!("/{}", String::from_utf8_lossy(&target).trim_start_matches("./"));
                    self.add(&path, &About { mode: LINK | 0o777, ..about(LINK) }, target.as_bytes())?;
                }
                EntryType::Regular | EntryType::Continuous => {
                    let mut content = Vec::new();
                    entry.read_to_end(&mut content)?;
                    self.add(&path, &about(FILE), &content)?;
                }
                // Devices are the kernel's to make.
                _ => {}
            }
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub fn add_program(&mut self, path: &str, content: &[u8]) -> io::Result<()> {
        self.add(path, &About { mode: FILE | 0o755, owner: (0, 0), links: 1, device: (0, 0) }, content)
    }

    /// The first program cannot do without `console` and `null`, and the kernel makes no devices before it runs.
    #[cfg(target_os = "linux")]
    pub fn add_devices(&mut self) -> io::Result<()> {
        const DEVICE: u32 = 0o020000;
        for (path, device) in [("dev/console", (5, 1)), ("dev/null", (1, 3))] {
            self.add(path, &About { mode: DEVICE | 0o666, owner: (0, 0), links: 1, device }, &[])?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.count = 0;
        self.add("TRAILER!!!", &About { mode: 0, owner: (0, 0), links: 1, device: (0, 0) }, &[])?;
        Ok(self.out)
    }

    fn add(&mut self, path: &str, about: &About, content: &[u8]) -> io::Result<()> {
        self.count += 1;
        let size = u32::try_from(content.len()).map_err(|_| io::Error::other(format!("{path} is too large")))?;
        let ((user, group), (major, minor)) = (about.owner, about.device);
        let fields = [self.count, about.mode, user, group, about.links, 0, size, 0, 0, major, minor, path.len() as u32 + 1, 0];
        let mut header = "070701".to_owned();
        header.extend(fields.iter().map(|field| format!("{field:08X}")));
        self.put(header.as_bytes())?;
        self.put(path.as_bytes())?;
        self.put(&[0])?;
        self.align()?;
        self.put(content)?;
        self.align()
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.written += bytes.len();
        self.out.write_all(bytes)
    }

    fn align(&mut self) -> io::Result<()> {
        self.put(&[0; 3][..self.written.next_multiple_of(4) - self.written])
    }
}

#[cfg(test)]
mod tests {
    use flate2::{Compression, write::GzEncoder};

    use super::*;

    #[test]
    fn writes_what_a_kernel_unpacks() {
        let mut folder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o4755);
        header.set_uid(3);
        header.set_gid(4);
        header.set_size(5);
        folder.append_data(&mut header, "bin/su", b"hello".as_slice()).unwrap();
        let packed = folder.into_inner().unwrap().finish().unwrap();
        let mut files = Files::new(Vec::new());
        files.add_folder(&packed).unwrap();
        let written = files.finish().unwrap();
        let text = String::from_utf8_lossy(&written);
        assert!(text.starts_with("07070100000001000089ED0000000300000004000000010000000000000005"), "{text}");
        assert_eq!(&written[110..124], b"bin/su\0\0\0\0hell");
        assert!(text.contains("TRAILER!!!") && written.len() % 4 == 0);
    }

    #[test]
    fn refuses_what_is_no_kernel() {
        assert!(unpack_kernel(b"nothing").is_err());
        let mut short = vec![0; 0x250];
        short[0x202..0x206].copy_from_slice(b"HdrS");
        short[0x248..0x24C].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(unpack_kernel(&short).is_err());
    }

    #[test]
    fn finds_the_data_of_a_package() {
        let part = |name: &str, content: &str| {
            let size = content.len();
            let padding = if size.is_multiple_of(2) { "" } else { "\n" };
            format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{size:<10}`\n{content}{padding}", 0, 0, 0, 100_644)
        };
        let package =
            ["!<arch>\n", &part("debian-binary", "2.0"), &part("control.tar", "about"), &part("data.tar", "files")].concat();
        assert_eq!(package_data(package.as_bytes()).unwrap(), b"files");
        assert!(package_data(&package.as_bytes()[..package.len() - 20]).is_err());
        assert!(package_data(b"!<arch>\n").is_err() && package_data(b"zip").is_err());
    }
}
