use crate::Result;
use crate::store::{self, Query};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{Arc, LazyLock, Mutex, RwLock, Weak},
    time::{Duration, Instant},
};
use wasmtime::{
    Config, Engine, Instance, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
    UpdateDeadline,
};

pub mod branch;
pub mod cli;
pub mod compile;
pub mod cpython;
pub mod fast_req;
pub mod runtime;
pub mod udf;
pub mod vfs;

pub const DEFAULT_FUEL: u64 = 50_000_000;
pub const DEFAULT_MEMORY: usize = 33_554_432;
pub const MAX_MEMORY: usize = 268_435_456;
pub const MAX_OUTPUT: usize = 256_000;
const MODULE_CACHE_CAP: usize = 64;

pub(crate) struct Cursor<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) pos: usize,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    pub(crate) fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    pub(crate) fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    pub(crate) fn eat(&mut self, lit: &[u8]) -> bool {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    pub(crate) fn ident(&mut self) -> Option<&'a str> {
        self.skip_ws();
        let start = self.pos;
        if self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_alphabetic() || self.bytes[self.pos] == b'_')
        {
            self.pos += 1;
            while self.pos < self.bytes.len()
                && (self.bytes[self.pos].is_ascii_alphanumeric() || self.bytes[self.pos] == b'_')
            {
                self.pos += 1;
            }
            return std::str::from_utf8(&self.bytes[start..self.pos]).ok();
        }
        None
    }
}

#[derive(Clone)]
pub struct ArtifactEntry {
    pub wasm: Vec<u8>,
    pub precompiled: Option<(String, Vec<u8>)>,
}

pub type Registry = Arc<RwLock<HashMap<String, ArtifactEntry>>>;

static REGISTRIES: LazyLock<Mutex<HashMap<usize, Weak<RwLock<HashMap<String, ArtifactEntry>>>>>> =
    LazyLock::new(Default::default);
static MODULE_CACHE: LazyLock<Mutex<VecDeque<([u8; 32], Module)>>> =
    LazyLock::new(Default::default);
static TICKER: LazyLock<()> = LazyLock::new(|| {
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_millis(25));
            ENGINE.increment_epoch();
        }
    });
});
static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
    let mut cfg = Config::new();
    cfg.consume_fuel(true);
    cfg.epoch_interruption(true);
    Engine::new(&cfg).expect("wasmtime engine")
});

pub fn engine() -> &'static Engine {
    LazyLock::force(&TICKER);
    &ENGINE
}

pub fn attach_registry(db: &Connection) -> Registry {
    let registry = Arc::new(RwLock::new(HashMap::new()));
    let mut map = store::lock(&REGISTRIES);
    map.retain(|_, v| v.strong_count() > 0);
    map.insert(unsafe { db.handle() } as usize, Arc::downgrade(&registry));
    registry
}

fn registry(db: &Connection) -> Option<Registry> {
    let map = store::lock(&REGISTRIES);
    map.get(&(unsafe { db.handle() } as usize))
        .and_then(Weak::upgrade)
}

pub fn entry(registry: &Registry, name: &str) -> Option<ArtifactEntry> {
    registry
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(name)
        .cloned()
}

pub fn sync_registry(db: &Connection) -> Result<()> {
    let Some(registry) = registry(db) else {
        return Ok(());
    };
    if !db.table_exists(None, "_wasm_artifacts")? {
        return Ok(());
    }
    let rows = db.tuples::<(String, Vec<u8>, Option<String>, Option<Vec<u8>>)>(
        "SELECT name, wasm, precompiled_key, precompiled FROM _wasm_artifacts WHERE name IS NOT NULL",
        [],
    )?;
    let mut guard = registry.write().unwrap_or_else(|e| e.into_inner());
    guard.clear();
    for (name, wasm, key, bytes) in rows {
        guard.insert(
            name,
            ArtifactEntry {
                wasm,
                precompiled: key.zip(bytes),
            },
        );
    }
    Ok(())
}

pub fn lookup(db: &Connection, name: &str) -> Option<ArtifactEntry> {
    registry(db).and_then(|registry| entry(&registry, name))
}

pub fn host_precompile_key() -> String {
    format!(
        "wasmtime-51.0.1-{}-{}",
        std::env::consts::ARCH,
        std::env::consts::OS
    )
}

pub fn precompile_wasm(wasm: &[u8]) -> Option<(String, Vec<u8>)> {
    engine()
        .precompile_module(wasm)
        .ok()
        .map(|bytes| (host_precompile_key(), bytes))
}

pub fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub fn compile_wat_or_wasm(input: &[u8]) -> Result<Vec<u8>> {
    if input.starts_with(b"\0asm") {
        return Ok(input.to_vec());
    }
    let parsed = wat::parse_bytes(input).map_err(|e| format!("invalid WAT/WASM: {e}"))?;
    Ok(parsed.into_owned())
}

pub(crate) fn read_or_inline(arg: &str) -> Result<String> {
    if Path::new(arg).exists() {
        Ok(std::fs::read_to_string(arg)?)
    } else {
        Ok(arg.to_owned())
    }
}

pub fn compile_module_with_cache(
    wasm: &[u8],
    precompiled: Option<&(String, Vec<u8>)>,
) -> Result<Module> {
    let digest = sha256_bytes(wasm);
    {
        let mut cache = store::lock(&MODULE_CACHE);
        if let Some(pos) = cache.iter().position(|(k, _)| *k == digest) {
            let item = cache.remove(pos).unwrap();
            cache.push_back(item.clone());
            return Ok(item.1);
        }
    }
    let module = if let Some((key, bytes)) = precompiled
        && *key == host_precompile_key()
        && let Ok(m) = unsafe { Module::deserialize(engine(), bytes) }
    {
        m
    } else {
        Module::new(engine(), wasm).map_err(|e| format!("WASM compile failed: {e:#}"))?
    };
    let mut cache = store::lock(&MODULE_CACHE);
    if cache.len() >= MODULE_CACHE_CAP {
        cache.pop_front();
    }
    cache.push_back((digest, module.clone()));
    Ok(module)
}

struct PureState {
    limits: StoreLimits,
}

pub fn configure_deadline<T: 'static>(store: &mut Store<T>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(move |_| {
        if crate::runtime::interrupted() {
            return Err(wasmtime::Error::msg("interrupted"));
        }
        if Instant::now() >= deadline {
            return Err(wasmtime::Error::msg("WASM timeout"));
        }
        Ok(UpdateDeadline::Continue(1))
    });
}

pub(crate) fn call_json_abi<T>(
    store: &mut Store<T>,
    instance: &Instance,
    memory: Memory,
    alloc: TypedFunc<i32, i32>,
    run: TypedFunc<(i32, i32), i64>,
    input: &[u8],
) -> Result<String> {
    let trap = |e: wasmtime::Error| format!("WASM trap: {e:#}");
    let len = i32::try_from(input.len()).map_err(|_| "input too large")?;
    let in_ptr = alloc.call(&mut *store, len).map_err(trap)?;
    let offset = usize::try_from(in_ptr).map_err(|_| "invalid alloc pointer")?;
    memory
        .write(&mut *store, offset, input)
        .map_err(|_| "WASM memory write out of bounds")?;
    let packed = run.call(&mut *store, (in_ptr, len)).map_err(trap)?;
    let out_ptr = ((packed as u64) >> 32) as u32 as usize;
    let out_len = ((packed as u64) & 0xffff_ffff) as u32 as usize;
    if out_len > MAX_OUTPUT {
        return Err("WASM output exceeds 256000 bytes".into());
    }
    let mut buf = vec![0u8; out_len];
    memory
        .read(&*store, out_ptr, &mut buf)
        .map_err(|_| "WASM output slice out of bounds")?;
    if let Ok(dealloc) = instance.get_typed_func::<(i32, i32), ()>(&mut *store, "dealloc") {
        let _ = dealloc.call(&mut *store, (in_ptr, len));
        let _ = dealloc.call(&mut *store, (out_ptr as i32, out_len as i32));
    }
    Ok(String::from_utf8(buf)?)
}

pub fn run_pure_json(wasm_or_wat: &[u8], func: &str, input_json: &str) -> Result<String> {
    run_pure_json_cached(wasm_or_wat, None, func, input_json)
}

pub fn run_pure_json_cached(
    wasm_or_wat: &[u8],
    precompiled: Option<&(String, Vec<u8>)>,
    func: &str,
    input_json: &str,
) -> Result<String> {
    if input_json.len() > MAX_OUTPUT {
        return Err("WASM input exceeds 256000 bytes".into());
    }
    let wasm = compile_wat_or_wasm(wasm_or_wat)?;
    let module = compile_module_with_cache(&wasm, precompiled)?;
    let mut store = Store::new(
        engine(),
        PureState {
            limits: StoreLimitsBuilder::new()
                .memory_size(DEFAULT_MEMORY.clamp(65_536, MAX_MEMORY))
                .table_elements(1024)
                .instances(1)
                .build(),
        },
    );
    store.limiter(|s| &mut s.limits);
    store.set_fuel(DEFAULT_FUEL)?;
    configure_deadline(&mut store, Duration::from_secs(2));
    let instance = Instance::new(&mut store, &module, &[])
        .map_err(|e| format!("WASM instantiation failed: {e:#}"))?;
    let trap = |e: wasmtime::Error| format!("WASM trap: {e:#}");
    if let Ok(f) = instance.get_typed_func::<(i32, i32), i64>(&mut store, func) {
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or("WASM module missing exported memory")?;
        let alloc = instance
            .get_typed_func::<i32, i32>(&mut store, "alloc")
            .map_err(|_| "WASM module missing exported alloc(i32) -> i32")?;
        return call_json_abi(
            &mut store,
            &instance,
            memory,
            alloc,
            f,
            input_json.as_bytes(),
        );
    }
    if let Ok(f) = instance.get_typed_func::<i64, i64>(&mut store, func) {
        let arg: i64 = input_json
            .trim()
            .parse()
            .map_err(|_| "expected signed integer JSON input")?;
        return Ok(f.call(&mut store, arg).map_err(trap)?.to_string());
    }
    if let Ok(f) = instance.get_typed_func::<(i64, i64), i64>(&mut store, func) {
        let pair: Vec<i64> = deser_json::from_str(input_json)
            .map_err(|_| "expected 2-element integer JSON array")?;
        if pair.len() != 2 {
            return Err("expected 2-element integer JSON array".into());
        }
        return Ok(f
            .call(&mut store, (pair[0], pair[1]))
            .map_err(trap)?
            .to_string());
    }
    if let Ok(f) = instance.get_typed_func::<f64, f64>(&mut store, func) {
        let arg: f64 = input_json
            .trim()
            .parse()
            .map_err(|_| "expected numeric JSON input")?;
        let res = f.call(&mut store, arg).map_err(trap)?;
        if !res.is_finite() {
            return Err("WASM returned non-finite float".into());
        }
        return Ok(deser_json::to_string(&res)?);
    }
    if let Ok(f) = instance.get_typed_func::<i32, i32>(&mut store, func) {
        let arg: i32 = input_json
            .trim()
            .parse()
            .map_err(|_| "expected 32-bit integer JSON input")?;
        return Ok(f.call(&mut store, arg).map_err(trap)?.to_string());
    }
    if let Ok(f) = instance.get_typed_func::<(), i64>(&mut store, func) {
        return Ok(f.call(&mut store, ()).map_err(trap)?.to_string());
    }
    if let Ok(f) = instance.get_typed_func::<(), i32>(&mut store, func) {
        return Ok(f.call(&mut store, ()).map_err(trap)?.to_string());
    }
    Err(format!("unsupported or missing WASM export '{func}'").into())
}
