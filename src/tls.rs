use crate::Result;
use ureq::tls::{PemItem, TlsConfig, parse_pem};

pub fn config() -> Result<TlsConfig> {
    let Some(path) = std::env::var_os("SSL_CERT_FILE").filter(|p| !p.is_empty()) else {
        return Ok(TlsConfig::default());
    };
    let pem = std::fs::read(path).map_err(|e| format!("cannot read SSL_CERT_FILE: {e}"))?;
    let mut roots = Vec::new();
    for item in parse_pem(&pem) {
        if let PemItem::Certificate(cert) = item? {
            roots.push(cert);
        }
    }
    if roots.is_empty() {
        return Err("SSL_CERT_FILE contains no certificates".into());
    }
    Ok(TlsConfig::builder().root_certs(roots.into()).build())
}
