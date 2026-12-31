//! The files a machine is made of. They come from those who publish them, are checked against what they published, and stay
//! in the cache.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use sha2::{Digest, Sha256};
use tokio::time::sleep;

const NO_DOWNLOADS: &str = "EVERYTEST_NO_DOWNLOADS";
/// How long it waits before it asks all addresses again.
const PAUSES: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(10), Duration::from_secs(30)];
/// How long an address may say nothing.
const SILENCE: Duration = Duration::from_secs(30);

pub struct Published {
    pub name: &'static str,
    /// All give the same file, so that one that is off is no reason to stop.
    addresses: &'static [&'static str],
    hash: &'static str,
}

pub const FIRECRACKER: Published = Published {
    name: "Firecracker 1.19.0",
    addresses: &["https://github.com/firecracker-microvm/firecracker/releases/download/v1.19.0/firecracker-v1.19.0-x86_64.tgz"],
    hash: "400ed33374acad0ab938d0462bfcc4b86a972ea0ae36c8caaab2cf9dc9df5d4a",
};
pub const KERNEL: Published = Published {
    name: "Ubuntu's kernel 6.8.0-155",
    addresses: &[
        "https://cloud-images.ubuntu.com/releases/noble/release-20261213/unpacked/ubuntu-24.04-server-cloudimg-amd64-vmlinuz-generic",
    ],
    hash: "83c9ad01c3198d234cdf451e416bb10f969c369b04855be1b5bcf9133b0c13cd",
};
/// Of the very same version as the kernel, which loads no others.
pub const MODULES: Published = Published {
    name: "its modules",
    addresses: &[
        "https://launchpad.net/ubuntu/+archive/primary/+files/linux-modules-6.8.0-155-generic_6.8.0-155.155_amd64.deb",
        "http://security.ubuntu.com/ubuntu/pool/main/l/linux/linux-modules-6.8.0-155-generic_6.8.0-155.155_amd64.deb",
    ],
    hash: "724188657b98fa17f6d7119d19bacdc51128865e01434a7578255f8a92d0fee8",
};
pub const SYSTEM: Published = Published {
    name: "Ubuntu 24.04.5",
    addresses: &["https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.5-base-amd64.tar.gz"],
    hash: "e77b6f10c2590cef872b33ee9f635a0e3fd1f57fb074c0e52b5c7f56147a0c86",
};

/// Where machines are kept: next to all else that EveryTest keeps.
pub fn cache() -> Option<PathBuf> {
    let folder = |name: &str| env::var_os(name).filter(|path| !path.is_empty()).map(PathBuf::from);
    Some(folder("XDG_CACHE_HOME").or_else(|| Some(folder("HOME")?.join(".cache")))?.join("everytest/machines"))
}

pub fn hash(content: &[u8]) -> String {
    Sha256::digest(content).iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Published {
    /// Its content, from `folder` if it was fetched before.
    pub async fn fetch(&self, folder: &Path, say: &(dyn Fn(String) + Sync)) -> Result<Vec<u8>, String> {
        let address = self.addresses[0];
        let file = folder.join(address.rsplit('/').next().unwrap_or_default());
        if let Ok(content) = fs::read(&file)
            && hash(&content) == self.hash
        {
            return Ok(content);
        }
        let by_hand = format!("To do it by hand, download {address} to {}", file.display());
        if env::var_os(NO_DOWNLOADS).is_some_and(|value| !value.is_empty()) {
            return Err(format!("{} is needed, and {NO_DOWNLOADS} forbids to download it. {by_hand}", self.name));
        }
        say(format!("Downloading {}", self.name));
        let mut pauses = PAUSES.iter();
        let content = loop {
            let problem = match self.ask_all().await {
                Ok(content) => break content,
                Err(problem) => problem,
            };
            let Some(pause) = pauses.next() else { return Err(format!("cannot download {}: {problem}. {by_hand}", self.name)) };
            say(format!("{} did not come, so it is tried again in {} s: {problem}", self.name, pause.as_secs()));
            sleep(*pause).await;
        };
        write_whole(&file, &content).map_err(|error| format!("cannot write {}: {error}", file.display()))?;
        Ok(content)
    }

    /// What the first address answers that has the right file, or what is wrong with each.
    async fn ask_all(&self) -> Result<Vec<u8>, String> {
        let mut problems = Vec::new();
        for address in self.addresses {
            match download(address).await {
                Ok(content) if hash(&content) == self.hash => return Ok(content),
                Ok(_) => problems.push(format!("what {address} answers is another file, so it is not used")),
                Err(error) => problems.push(error.to_string()),
            }
        }
        Err(problems.join("; "))
    }
}

async fn download(address: &str) -> reqwest::Result<Vec<u8>> {
    let client = reqwest::Client::builder().connect_timeout(SILENCE).read_timeout(SILENCE).build()?;
    Ok(client.get(address).send().await?.error_for_status()?.bytes().await?.to_vec())
}

/// Others see all of it or nothing.
pub fn write_whole(file: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let draft = file.with_extension(format!("{}.part", std::process::id()));
    fs::write(&draft, content).and_then(|()| fs::rename(&draft, file)).inspect_err(|_| drop(fs::remove_file(&draft)))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    /// Gives these answers, one after the other.
    async fn serve(answers: &'static [&'static str]) -> &'static str {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/file", listener.local_addr().unwrap());
        tokio::spawn(async move {
            for answer in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                let _ = stream.read(&mut [0; 4096]).await;
                let (status, body) = answer.split_at(3);
                let answer = format!("HTTP/1.1 {status} x\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        Box::leak(address.into_boxed_str())
    }

    #[tokio::test]
    async fn goes_on_with_the_next_address_and_tries_again() {
        let folder = env::temp_dir().join(format!("everytest-files-{}", std::process::id()));
        let addresses = vec![serve(&["503", "503"]).await, serve(&["200other", "200right"]).await];
        let hash: &str = Box::leak(hash(b"right").into_boxed_str());
        let file = Published { name: "a file", addresses: Box::leak(addresses.into_boxed_slice()), hash };
        let said = Mutex::new(Vec::new());
        let content = file.fetch(&folder, &|text| said.lock().unwrap().push(text)).await.unwrap();
        assert_eq!(content, b"right");
        let said = said.into_inner().unwrap();
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[1].contains("503") && said[1].contains("another file"), "{said:?}");
        // It is there now, and nobody is asked.
        assert_eq!(file.fetch(&folder, &|text| panic!("{text}")).await.unwrap(), b"right");
        fs::remove_dir_all(folder).unwrap();
    }
}
