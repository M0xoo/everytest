//! The certificates that this computer trusts, for clients that only know those of the public authorities.

use std::{env, fs, io, path::PathBuf, sync::LazyLock};

use base64::prelude::{BASE64_STANDARD, Engine};
use rustls::RootCertStore;

/// A file with them, or nothing if there are none. `SSL_CERT_FILE` and `SSL_CERT_DIR` name others.
pub fn trusted() -> io::Result<Option<PathBuf>> {
    static TRUSTED: LazyLock<String> = LazyLock::new(|| {
        let mut known = RootCertStore::empty();
        // Some clients give up on all of them if they cannot read one.
        let usable = rustls_native_certs::load_native_certs().certs.into_iter().filter(|one| known.add(one.clone()).is_ok());
        usable.map(|one| pem(&one)).collect()
    });
    if TRUSTED.is_empty() {
        return Ok(None);
    }
    let folder = |name: &str| env::var_os(name).filter(|path| !path.is_empty()).map(PathBuf::from);
    let cache = folder("XDG_CACHE_HOME").or_else(|| Some(env::home_dir()?.join(".cache")));
    let cache = cache.ok_or_else(|| io::Error::other("there is no home directory"))?.join("everytest");
    let file = cache.join("certificates.pem");
    if fs::read(&file).is_ok_and(|content| content == TRUSTED.as_bytes()) {
        return Ok(Some(file));
    }
    // Others see all of it or nothing.
    fs::create_dir_all(&cache)?;
    let draft = cache.join(format!("certificates.{}.part", std::process::id()));
    fs::write(&draft, &*TRUSTED).and_then(|()| fs::rename(&draft, &file)).inspect_err(|_| drop(fs::remove_file(&draft)))?;
    Ok(Some(file))
}

fn pem(certificate: &[u8]) -> String {
    let text = BASE64_STANDARD.encode(certificate);
    let lines = text.as_bytes().chunks(64).map(|line| format!("{}\n", String::from_utf8_lossy(line)));
    format!("-----BEGIN CERTIFICATE-----\n{}-----END CERTIFICATE-----\n", lines.collect::<String>())
}
