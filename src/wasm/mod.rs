use crate::Result;
use crate::store::Query;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, LazyLock, Mutex, RwLock, Weak},
    time::{Duration, Instant},
};
use wasmtime::{
    Config, Engine, Instance, Module, Store, StoreLimits, StoreLimitsBuilder, UpdateDeadline,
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

pub static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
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
    let key = unsafe { db.handle() as usize };
    let mut map = REGISTRIES.lock().unwrap_or_else(|e| e.into_inner());
    map.retain(|_, v| v.strong_count() > 0);
    map.insert(key, Arc::downgrade(&registry));
    registry
}

pub fn sync_registry(db: &Connection) -> Result<()> {
    let key = unsafe { db.handle() as usize };
    let target = {
        let map = REGISTRIES.lock().unwrap_or_else(|e| e.into_inner());
        map.get(&key).and_then(Weak::upgrade)
    };
    let Some(registry) = target else {
        return Ok(());
    };
    let exists: bool = db.scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='_wasm_artifacts')",
        [],
    )?;
    if !exists {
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

pub fn lookup_registry(db: &Connection, name: &str) -> Result<Option<ArtifactEntry>> {
    let key = unsafe { db.handle() as usize };
    let target = {
        let map = REGISTRIES.lock().unwrap_or_else(|e| e.into_inner());
        map.get(&key).and_then(Weak::upgrade)
    };
    if let Some(registry) = target {
        let guard = registry.read().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get(name) {
            return Ok(Some(entry.clone()));
        }
    }
    Ok(None)
}

pub fn host_precompile_key() -> String {
    format!(
        "wasmtime-51.0.1-{}-{}",
        std::env::consts::ARCH,
        std::env::consts::OS
    )
}

pub fn precompile_wasm(wasm: &[u8]) -> (Option<String>, Option<Vec<u8>>) {
    match engine().precompile_module(wasm) {
        Ok(bytes) => (Some(host_precompile_key()), Some(bytes)),
        Err(_) => (None, None),
    }
}

pub fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

pub fn compile_wat_or_wasm(input: &[u8]) -> Result<Vec<u8>> {
    if input.starts_with(b"\0asm") {
        return Ok(input.to_vec());
    }
    let parsed = wat::parse_bytes(input).map_err(|e| format!("invalid WAT/WASM: {e}"))?;
    Ok(parsed.into_owned())
}

pub fn compile_module(wasm: &[u8]) -> Result<Module> {
    compile_module_with_cache(wasm, None)
}

pub fn compile_module_with_cache(
    wasm: &[u8],
    precompiled: Option<(&str, &[u8])>,
) -> Result<Module> {
    let digest = sha256_bytes(wasm);
    {
        let mut cache = MODULE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = cache.iter().position(|(k, _)| *k == digest) {
            let item = cache.remove(pos).unwrap();
            let module = item.1.clone();
            cache.push_back(item);
            return Ok(module);
        }
    }
    let module = if let Some((key, bytes)) = precompiled
        && key == host_precompile_key()
        && let Ok(m) = unsafe { Module::deserialize(engine(), bytes) }
    {
        m
    } else {
        Module::new(engine(), wasm).map_err(|e| format!("WASM compile failed: {e}"))?
    };
    let mut cache = MODULE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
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

pub fn run_pure_json(
    wasm_or_wat: &[u8],
    func: &str,
    input_json: &str,
    fuel: u64,
    memory_bytes: usize,
) -> Result<String> {
    run_pure_json_cached(wasm_or_wat, None, func, input_json, fuel, memory_bytes)
}

pub fn run_pure_json_cached(
    wasm_or_wat: &[u8],
    precompiled: Option<(&str, &[u8])>,
    func: &str,
    input_json: &str,
    fuel: u64,
    memory_bytes: usize,
) -> Result<String> {
    if input_json.len() > MAX_OUTPUT {
        return Err("WASM input exceeds 256000 bytes".into());
    }
    let wasm = compile_wat_or_wasm(wasm_or_wat)?;
    let module = compile_module_with_cache(&wasm, precompiled)?;
    let mem_cap = memory_bytes.clamp(65_536, MAX_MEMORY);
    let mut store = Store::new(
        engine(),
        PureState {
            limits: StoreLimitsBuilder::new()
                .memory_size(mem_cap)
                .table_elements(1024)
                .instances(1)
                .build(),
        },
    );
    store.limiter(|s| &mut s.limits);
    store.set_fuel(fuel)?;
    configure_deadline(&mut store, Duration::from_secs(2));
    let instance = Instance::new(&mut store, &module, &[])
        .map_err(|e| format!("WASM instantiation failed: {e}"))?;
    if let Ok(f) = instance.get_typed_func::<(i32, i32), i64>(&mut store, func) {
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or("WASM module missing exported memory")?;
        let alloc = instance
            .get_typed_func::<i32, i32>(&mut store, "alloc")
            .map_err(|_| "WASM module missing exported alloc(i32) -> i32")?;
        let bytes = input_json.as_bytes();
        let len = i32::try_from(bytes.len()).map_err(|_| "input too large")?;
        let in_ptr = alloc
            .call(&mut store, len)
            .map_err(|e| format!("WASM trap: {e}"))?;
        let offset = usize::try_from(in_ptr).map_err(|_| "invalid alloc pointer")?;
        memory
            .write(&mut store, offset, bytes)
            .map_err(|_| "WASM memory write out of bounds")?;
        let packed = f
            .call(&mut store, (in_ptr, len))
            .map_err(|e| format!("WASM trap: {e}"))?;
        let out_ptr = ((packed as u64) >> 32) as u32 as usize;
        let out_len = ((packed as u64) & 0xffff_ffff) as u32 as usize;
        if out_len > MAX_OUTPUT {
            return Err("WASM output exceeds 256000 bytes".into());
        }
        let mut buf = vec![0u8; out_len];
        memory
            .read(&store, out_ptr, &mut buf)
            .map_err(|_| "WASM output slice out of bounds")?;
        if let Ok(dealloc) = instance.get_typed_func::<(i32, i32), ()>(&mut store, "dealloc") {
            let _ = dealloc.call(&mut store, (in_ptr, len));
            let _ = dealloc.call(&mut store, (out_ptr as i32, out_len as i32));
        }
        return Ok(String::from_utf8(buf)?);
    }
    if let Ok(f) = instance.get_typed_func::<i64, i64>(&mut store, func) {
        let arg: i64 = input_json
            .trim()
            .parse()
            .map_err(|_| "expected signed integer JSON input")?;
        let res = f
            .call(&mut store, arg)
            .map_err(|e| format!("WASM trap: {e}"))?;
        return Ok(res.to_string());
    }
    if let Ok(f) = instance.get_typed_func::<(i64, i64), i64>(&mut store, func) {
        let pair: Vec<i64> = deser_json::from_str(input_json)
            .map_err(|_| "expected 2-element integer JSON array")?;
        if pair.len() != 2 {
            return Err("expected 2-element integer JSON array".into());
        }
        let res = f
            .call(&mut store, (pair[0], pair[1]))
            .map_err(|e| format!("WASM trap: {e}"))?;
        return Ok(res.to_string());
    }
    if let Ok(f) = instance.get_typed_func::<f64, f64>(&mut store, func) {
        let arg: f64 = input_json
            .trim()
            .parse()
            .map_err(|_| "expected numeric JSON input")?;
        let res = f
            .call(&mut store, arg)
            .map_err(|e| format!("WASM trap: {e}"))?;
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
        let res = f
            .call(&mut store, arg)
            .map_err(|e| format!("WASM trap: {e}"))?;
        return Ok(res.to_string());
    }
    if let Ok(f) = instance.get_typed_func::<(), i64>(&mut store, func) {
        let res = f
            .call(&mut store, ())
            .map_err(|e| format!("WASM trap: {e}"))?;
        return Ok(res.to_string());
    }
    if let Ok(f) = instance.get_typed_func::<(), i32>(&mut store, func) {
        let res = f
            .call(&mut store, ())
            .map_err(|e| format!("WASM trap: {e}"))?;
        return Ok(res.to_string());
    }
    Err(format!("unsupported or missing WASM export '{func}'").into())
}
