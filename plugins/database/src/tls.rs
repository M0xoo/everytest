//! Encrypted connections, with the meaning that `sslmode` has for Postgres' own programs.

use std::{
    borrow::Cow,
    sync::{Arc, LazyLock},
};

use rustls::{
    ClientConfig, ConfigBuilder, DigitallySignedStruct, SignatureScheme, WantsVerifier,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use rustls_platform_verifier::BuilderVerifierExt;
use tokio_postgres_rustls::MakeRustlsConnect;
use url::Url;

/// Encrypts, but takes every certificate: `sslmode` asks for more only with `verify-ca` and `verify-full`.
#[derive(Debug)]
struct Anyone(Arc<CryptoProvider>);

impl ServerCertVerifier for Anyone {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, certificate, signature, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, certificate, signature, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

static ENCRYPTED: LazyLock<ClientConfig> = LazyLock::new(|| {
    let anyone = Arc::new(Anyone(Arc::new(aws_lc_rs::default_provider())));
    builder().dangerous().with_custom_certificate_verifier(anyone).with_no_client_auth()
});

static VERIFIED: LazyLock<Result<ClientConfig, rustls::Error>> =
    LazyLock::new(|| Ok(builder().with_platform_verifier()?.with_no_client_auth()));

fn builder() -> ConfigBuilder<ClientConfig, WantsVerifier> {
    let builder = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()));
    builder.with_safe_default_protocol_versions().expect("the provider supports the versions it comes with")
}

/// What encrypts a connection to `address`, and that address as the client understands it.
pub fn choose(address: &Url) -> (Url, MakeRustlsConnect) {
    let is_verified = |(name, value): &(Cow<str>, Cow<str>)| name == "sslmode" && matches!(&**value, "verify-ca" | "verify-full");
    let Some(verified) = VERIFIED.as_ref().ok().filter(|_| address.query_pairs().any(|pair| is_verified(&pair))) else {
        return (address.clone(), MakeRustlsConnect::new(ENCRYPTED.clone()));
    };
    let mut known = address.clone();
    let others = address.query_pairs().filter(|(name, _)| name != "sslmode");
    known.query_pairs_mut().clear().extend_pairs(others).append_pair("sslmode", "require");
    (known, MakeRustlsConnect::new(verified.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verified_connection_is_never_an_open_one() {
        let (known, _) = choose(&"postgres://db.example/shop?sslmode=verify-full&options=x".parse().unwrap());
        assert_eq!(known.query(), Some("options=x&sslmode=require"));
    }
}
