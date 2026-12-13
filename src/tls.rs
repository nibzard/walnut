use crate::Result;
use ureq::tls::{PemItem, TlsConfig, parse_pem};

pub fn agent(seconds: u64) -> Result<ureq::Agent> {
    Ok(ureq::Agent::config_builder()
        .tls_config(config()?)
        .max_redirects(0)
        .timeout_global(Some(std::time::Duration::from_secs(seconds)))
        .http_status_as_error(false)
        .build()
        .into())
}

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
