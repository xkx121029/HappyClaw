//! TLS material discovery.
//!
//! Python issues Let's Encrypt certificates itself (`api/routers/tls.py`, HTTP-01
//! via `acme`). The Rust host does not run an ACME client yet, but it does serve
//! HTTPS from a certificate pair on disk: `<home>/ssl/cert.pem` + `key.pem`, or
//! the `fullchain.pem` + `privkey.pem` names left by certbot. `HAPPYCLAW_TLS_CERT`
//! / `HAPPYCLAW_TLS_KEY` override the discovery for operators who keep
//! certificates elsewhere.

use std::env;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsMaterial {
    pub cert: PathBuf,
    pub key: PathBuf,
}

const CERT_NAMES: &[&str] = &["cert.pem", "fullchain.pem"];
const KEY_NAMES: &[&str] = &["key.pem", "privkey.pem"];

pub fn ssl_dir(home: &Path) -> PathBuf {
    home.join("ssl")
}

/// The certificate pair to serve with, or `None` to stay on plain HTTP.
pub fn certificate_pair(home: &Path) -> Option<TlsMaterial> {
    if let (Ok(cert), Ok(key)) = (
        env::var("HAPPYCLAW_TLS_CERT"),
        env::var("HAPPYCLAW_TLS_KEY"),
    ) {
        let cert = PathBuf::from(cert.trim());
        let key = PathBuf::from(key.trim());
        if cert.is_file() && key.is_file() {
            return Some(TlsMaterial { cert, key });
        }
    }
    let dir = ssl_dir(home);
    let cert = CERT_NAMES
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())?;
    let key = KEY_NAMES
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())?;
    Some(TlsMaterial { cert, key })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_certbot_names_and_prefers_cert_pem() {
        let home = env::temp_dir().join(format!("hc-tls-{}", hc_core::ids::new_ulid()));
        let dir = ssl_dir(&home);
        std::fs::create_dir_all(&dir).expect("dir");
        assert!(certificate_pair(&home).is_none());
        std::fs::write(dir.join("fullchain.pem"), b"cert").expect("cert");
        std::fs::write(dir.join("privkey.pem"), b"key").expect("key");
        let pair = certificate_pair(&home).expect("pair");
        assert!(pair.cert.ends_with("fullchain.pem"));
        assert!(pair.key.ends_with("privkey.pem"));
        std::fs::write(dir.join("cert.pem"), b"cert").expect("cert");
        std::fs::write(dir.join("key.pem"), b"key").expect("key");
        let pair = certificate_pair(&home).expect("pair");
        assert!(pair.cert.ends_with("cert.pem"));
        assert!(pair.key.ends_with("key.pem"));
        let _ = std::fs::remove_dir_all(&home);
    }
}
