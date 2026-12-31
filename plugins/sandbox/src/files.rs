//! The files a machine is made of. They come from those who publish them, are checked against what they published, and stay
//! in the cache.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use sha2::{Digest, Sha256};

const NO_DOWNLOADS: &str = "EVERYTEST_NO_DOWNLOADS";
/// How long to wait before each new round, as a server that is too busy often answers again soon.
const PAUSES: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(4), Duration::from_secs(10)];
/// How long a server may say nothing. The whole file may take longer.
const SILENCE: Duration = Duration::from_secs(30);

pub struct Published {
    pub name: &'static str,
    /// All have the same file. The others are for when the first does not answer.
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
        "https://snapshot.ubuntu.com/ubuntu/20261213T000000Z/pool/main/l/linux/linux-modules-6.8.0-155-generic_6.8.0-155.155_amd64.deb",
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
        let file = folder.join(self.addresses[0].rsplit('/').next().unwrap_or_default());
        if let Ok(content) = fs::read(&file)
            && hash(&content) == self.hash
        {
            return Ok(content);
        }
        let by_hand = format!("To do it by hand, download {} to {}", self.addresses[0], file.display());
        if env::var_os(NO_DOWNLOADS).is_some_and(|value| !value.is_empty()) {
            return Err(format!("{} is needed, and {NO_DOWNLOADS} forbids to download it. {by_hand}", self.name));
        }
        say(format!("Downloading {}", self.name));
        let content = self
            .download(&PAUSES, SILENCE, say)
            .await
            .map_err(|error| format!("cannot download {}: {error}. {by_hand}", self.name))?;
        write_whole(&file, &content).map_err(|error| format!("cannot write {}: {error}", file.display()))?;
        Ok(content)
    }

    /// Asks every address, and all of them again after each pause.
    async fn download(&self, pauses: &[Duration], silence: Duration, say: &(dyn Fn(String) + Sync)) -> Result<Vec<u8>, String> {
        let http = reqwest::Client::builder()
            .connect_timeout(silence)
            .read_timeout(silence)
            .build()
            .map_err(|error| error.to_string())?;
        let mut pauses = pauses.iter();
        loop {
            let mut errors = Vec::new();
            for address in self.addresses {
                match get(&http, address).await {
                    Ok(content) if hash(&content) == self.hash => return Ok(content),
                    Ok(_) => errors.push(format!("what {address} answers is not {}, so it is not used", self.name)),
                    Err(error) => errors.push(error.to_string()),
                }
            }
            let errors = errors.join("; ");
            let Some(pause) = pauses.next() else { return Err(errors) };
            say(format!("{} did not come ({errors}), trying again in {} s", self.name, pause.as_secs()));
            tokio::time::sleep(*pause).await;
        }
    }
}

async fn get(http: &reqwest::Client, address: &str) -> reqwest::Result<Vec<u8>> {
    Ok(http.get(address).send().await?.error_for_status()?.bytes().await?.to_vec())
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
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    use super::*;

    const HASH: &str = "fbc6c1d4c3b6db8fb54278582eb1d965ed644e97509e130346ae130da5406cb3";
    const AT_ONCE: [Duration; 2] = [Duration::ZERO; 2];

    /// A server that gives these answers, one after the other, and then none.
    fn server(answers: &'static [(&'static str, &'static str)]) -> &'static str {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/modules.deb", server.local_addr().unwrap());
        thread::spawn(move || {
            for (status, body) in answers {
                let (mut stream, _) = server.accept().unwrap();
                let _ = stream.read(&mut [0; 4096]).unwrap();
                write!(stream, "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        address.leak()
    }

    async fn download(addresses: &[&'static str]) -> Result<Vec<u8>, String> {
        Published { name: "its modules", addresses: addresses.to_vec().leak(), hash: HASH }
            .download(&AT_ONCE, Duration::from_millis(200), &|_| ())
            .await
    }

    #[tokio::test]
    async fn a_server_that_is_too_busy_is_asked_again() {
        let busy = server(&[("503 Service Unavailable", ""), ("503 Service Unavailable", ""), ("200 OK", "modules")]);
        assert_eq!(download(&[busy]).await.unwrap(), b"modules");
    }

    #[tokio::test]
    async fn another_address_is_asked_before_any_pause() {
        let busy = server(&[("503 Service Unavailable", "")]);
        assert_eq!(download(&[busy, server(&[("200 OK", "modules")])]).await.unwrap(), b"modules");
    }

    #[tokio::test]
    async fn a_server_that_says_nothing_does_not_hold_it() {
        // It takes the connection, and nobody answers.
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/modules.deb", silent.local_addr().unwrap()).leak();
        assert_eq!(download(&[address, server(&[("200 OK", "modules")])]).await.unwrap(), b"modules");
    }

    #[tokio::test]
    async fn it_says_that_it_tries_again() {
        let said = std::sync::Mutex::new(Vec::new());
        let addresses = vec![server(&[("503 Service Unavailable", ""), ("200 OK", "modules")])].leak();
        let modules = Published { name: "its modules", addresses, hash: HASH };
        modules.download(&AT_ONCE, SILENCE, &|line| said.lock().unwrap().push(line)).await.unwrap();
        let said = said.into_inner().unwrap();
        assert!(matches!(&said[..], [line] if line.contains("503") && line.ends_with("trying again in 0 s")), "{said:?}");
    }

    #[tokio::test]
    async fn what_is_not_the_published_file_is_never_used() {
        let error = download(&[server(&[("200 OK", "other"); 3])]).await.unwrap_err();
        assert!(error.ends_with("answers is not its modules, so it is not used"), "{error}");
    }
}
