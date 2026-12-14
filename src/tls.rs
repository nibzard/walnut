use crate::Result;
use std::{collections::HashMap, ffi::OsString, sync::Mutex};
use ureq::tls::{PemItem, TlsConfig, parse_pem};

static AGENTS: Mutex<Option<HashMap<(u64, u32, Option<OsString>), ureq::Agent>>> = Mutex::new(None);
static TLS: Mutex<Option<HashMap<Option<OsString>, TlsConfig>>> = Mutex::new(None);

fn cert_key() -> Option<OsString> {
    std::env::var_os("SSL_CERT_FILE").filter(|p| !p.is_empty())
}

pub fn agent(seconds: u64) -> Result<ureq::Agent> {
    build(seconds, 0)
}

pub fn download(seconds: u64) -> Result<ureq::Agent> {
    build(seconds, 5)
}

fn build(seconds: u64, redirects: u32) -> Result<ureq::Agent> {
    let key = (seconds, redirects, cert_key());
    {
        let guard = AGENTS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(found) = guard.as_ref().and_then(|map| map.get(&key)) {
            return Ok(found.clone());
        }
    }
    let created: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(config()?)
        .max_redirects(redirects)
        .https_only(redirects > 0)
        .timeout_global(Some(std::time::Duration::from_secs(seconds)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut guard = AGENTS.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    Ok(map.entry(key).or_insert(created).clone())
}

pub fn config() -> Result<TlsConfig> {
    let key = cert_key();
    {
        let guard = TLS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(found) = guard.as_ref().and_then(|map| map.get(&key)) {
            return Ok(found.clone());
        }
    }
    let built = match &key {
        None => TlsConfig::default(),
        Some(path) => {
            let pem =
                std::fs::read(path).map_err(|e| format!("cannot read SSL_CERT_FILE: {e}"))?;
            let mut roots = Vec::new();
            for item in parse_pem(&pem) {
                if let PemItem::Certificate(cert) = item? {
                    roots.push(cert);
                }
            }
            if roots.is_empty() {
                return Err("SSL_CERT_FILE contains no certificates".into());
            }
            TlsConfig::builder().root_certs(roots.into()).build()
        }
    };
    let mut guard = TLS.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    Ok(map.entry(key).or_insert(built).clone())
}
