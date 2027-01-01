use crate::Result;
use std::{
    collections::HashMap,
    ffi::OsString,
    hash::Hash,
    sync::{LazyLock, Mutex},
};
use ureq::tls::{PemItem, TlsConfig, parse_pem};

static AGENTS: LazyLock<Mutex<HashMap<(u64, u32, Option<OsString>), ureq::Agent>>> =
    LazyLock::new(Default::default);
static TLS: LazyLock<Mutex<HashMap<Option<OsString>, TlsConfig>>> = LazyLock::new(Default::default);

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
    cached(&AGENTS, (seconds, redirects, cert_key()), |_| {
        Ok(ureq::Agent::config_builder()
            .tls_config(config()?)
            .max_redirects(redirects)
            .https_only(redirects > 0)
            .timeout_global(Some(std::time::Duration::from_secs(seconds)))
            .http_status_as_error(false)
            .build()
            .into())
    })
}

pub fn config() -> Result<TlsConfig> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    cached(&TLS, cert_key(), |key| match key {
        None => Ok(TlsConfig::default()),
        Some(path) => {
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
    })
}

fn cached<K: Eq + Hash, V: Clone>(
    cache: &LazyLock<Mutex<HashMap<K, V>>>,
    key: K,
    init: impl FnOnce(&K) -> Result<V>,
) -> Result<V> {
    if let Some(found) = crate::store::lock(cache).get(&key) {
        return Ok(found.clone());
    }
    let built = init(&key)?;
    Ok(crate::store::lock(cache)
        .entry(key)
        .or_insert(built)
        .clone())
}
