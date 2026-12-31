//! The files a machine is made of. They come from those who publish them, are checked against what they published, and stay
//! in the cache.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

const NO_DOWNLOADS: &str = "EVERYTEST_NO_DOWNLOADS";

pub struct Published {
    pub name: &'static str,
    address: &'static str,
    hash: &'static str,
}

pub const FIRECRACKER: Published = Published {
    name: "Firecracker 1.19.0",
    address: "https://github.com/firecracker-microvm/firecracker/releases/download/v1.19.0/firecracker-v1.19.0-x86_64.tgz",
    hash: "400ed33374acad0ab938d0462bfcc4b86a972ea0ae36c8caaab2cf9dc9df5d4a",
};
pub const KERNEL: Published = Published {
    name: "Ubuntu's kernel 6.8.0-155",
    address: "https://cloud-images.ubuntu.com/releases/noble/release-20261213/unpacked/ubuntu-24.04-server-cloudimg-amd64-vmlinuz-generic",
    hash: "83c9ad01c3198d234cdf451e416bb10f969c369b04855be1b5bcf9133b0c13cd",
};
/// Of the very same version as the kernel, which loads no others.
pub const MODULES: Published = Published {
    name: "its modules",
    address: "https://launchpad.net/ubuntu/+archive/primary/+files/linux-modules-6.8.0-155-generic_6.8.0-155.155_amd64.deb",
    hash: "724188657b98fa17f6d7119d19bacdc51128865e01434a7578255f8a92d0fee8",
};
pub const SYSTEM: Published = Published {
    name: "Ubuntu 24.04.5",
    address: "https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.5-base-amd64.tar.gz",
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
        let file = folder.join(self.address.rsplit('/').next().unwrap_or_default());
        if let Ok(content) = fs::read(&file)
            && hash(&content) == self.hash
        {
            return Ok(content);
        }
        let by_hand = format!("To do it by hand, download {} to {}", self.address, file.display());
        if env::var_os(NO_DOWNLOADS).is_some_and(|value| !value.is_empty()) {
            return Err(format!("{} is needed, and {NO_DOWNLOADS} forbids to download it. {by_hand}", self.name));
        }
        say(format!("Downloading {}", self.name));
        let content =
            download(self.address).await.map_err(|error| format!("cannot download {}: {error}. {by_hand}", self.name))?;
        if hash(&content) != self.hash {
            return Err(format!("what {} answers is not {}, so it is not used", self.address, self.name));
        }
        write_whole(&file, &content).map_err(|error| format!("cannot write {}: {error}", file.display()))?;
        Ok(content)
    }
}

async fn download(address: &str) -> reqwest::Result<Vec<u8>> {
    Ok(reqwest::get(address).await?.error_for_status()?.bytes().await?.to_vec())
}

/// Others see all of it or nothing.
pub fn write_whole(file: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let draft = file.with_extension(format!("{}.part", std::process::id()));
    fs::write(&draft, content).and_then(|()| fs::rename(&draft, file)).inspect_err(|_| drop(fs::remove_file(&draft)))
}
