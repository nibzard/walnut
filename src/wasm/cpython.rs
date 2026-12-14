use crate::Result;
use crate::store::Query;
use crate::wasm::{MAX_MEMORY, MAX_OUTPUT, configure_deadline, engine, runtime::Kernel, vfs};
use crate::{runtime, team, tools};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    cell::RefCell,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use wasmtime::{Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::p1::{self, WasiP1Ctx};
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{FsPerms, I32Exit, WasiCtxBuilder};
use zip::ZipArchive;

const DEFAULT_CPYTHON_URL: &str = "https://github.com/brettcannon/cpython-wasi-build/releases/download/v3.15.2/python-3.15.2-wasi_sdk-33.zip";
const DEFAULT_CPYTHON_FUEL: u64 = 5_000_000_000;
const DEFAULT_CPYTHON_MEMORY: usize = 134_217_728;
const YIELD_CODE: i32 = 86;
const YIELD_MARKER: &str = "\x1eWALNUT_YIELD:";
const MAX_YIELDS: usize = 32;

const WALNUT_PY: &str = r#"import json, os, sys
try:
    with open("/walnut_prelude/_effects.json", "r", encoding="utf-8") as _f:
        _CACHED = json.load(_f)
except Exception:
    _CACHED = []
_IDX = 0
def _call(kind, **kw):
    global _IDX
    i = _IDX
    _IDX += 1
    if i < len(_CACHED):
        return _CACHED[i]
    payload = {"seq": _IDX, "kind": kind}
    payload.update(kw)
    sys.stdout.write("\n\x1eWALNUT_YIELD:" + json.dumps(payload) + "\n")
    sys.stdout.flush()
    os._exit(86)
def sql(query):
    return _call("sql_exec", query=query)
def reads(query):
    return _call("sql_read", query=query)
def luna(question, text="", **kw):
    return _call("luna_judge", question=question, text=text, **kw)
def outbox(payload, key="", kind="webhook"):
    return _call("outbox_emit", outbox_kind=kind, payload=payload, key=key)
def clock_now():
    return _call("clock_now")
def rand_u64():
    return _call("rand_u64")
"#;

static CPYTHON_CACHE: LazyLock<Mutex<Option<(String, Module)>>> = LazyLock::new(Default::default);

struct CpythonState {
    limits: StoreLimits,
    wasi: WasiP1Ctx,
}

fn cache_dir() -> Result<PathBuf> {
    let home = env::home_dir().ok_or("missing home directory")?;
    Ok(home.join(".cache").join("walnut").join("cpython-wasi"))
}

fn bundle_valid(dir: &Path) -> bool {
    dir.join("python.wasm").is_file() && dir.join("lib").is_dir()
}

pub fn find_bundle(db: &Connection) -> Result<Option<PathBuf>> {
    if let Ok(val) = env::var("WALNUT_CPYTHON_WASM") {
        let p = PathBuf::from(&val);
        if p.is_file() && p.parent().is_some_and(bundle_valid) {
            return Ok(p.parent().map(Path::to_path_buf));
        }
        if bundle_valid(&p) {
            return Ok(Some(p));
        }
    }
    let cfg_dir: Option<String> = db
        .scalar("SELECT v FROM _config WHERE k='cpython_wasm_dir'", [])
        .optional()?;
    if let Some(dir) = cfg_dir {
        let p = PathBuf::from(dir);
        if bundle_valid(&p) {
            return Ok(Some(p));
        }
    }
    let default_dir = cache_dir()?;
    if bundle_valid(&default_dir) {
        return Ok(Some(default_dir));
    }
    Ok(None)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn extract_zip_bundle(zip_path: &Path, dst: &Path) -> Result<()> {
    let file = fs::File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)?;
    if dst.exists() {
        fs::remove_dir_all(dst)?;
    }
    fs::create_dir_all(dst)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = dst.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out)?;
        }
    }
    if !bundle_valid(dst) {
        return Err("extracted archive is missing python.wasm and lib/".into());
    }
    Ok(())
}

fn precompile_bundle(dir: &Path) -> Result<(String, Module)> {
    let wasm_path = dir.join("python.wasm");
    let wasm_bytes = fs::read(&wasm_path)?;
    let sha = crate::sha256(&wasm_bytes);
    let meta = format!("wasmtime-51.0.1\0{sha}");
    let cwasm_path = dir.join("python.cwasm");
    let meta_path = dir.join("python.cwasm.meta");
    if cwasm_path.is_file()
        && meta_path.is_file()
        && fs::read_to_string(&meta_path).ok().as_deref() == Some(meta.as_str())
        && let Ok(module) = unsafe { Module::deserialize_file(engine(), &cwasm_path) }
    {
        return Ok((sha, module));
    }
    let compiled = engine()
        .precompile_module(&wasm_bytes)
        .map_err(|e| format!("CPython WASI precompile failed: {e}"))?;
    fs::write(&cwasm_path, &compiled)?;
    fs::write(&meta_path, &meta)?;
    let module = unsafe { Module::deserialize(engine(), &compiled) }
        .map_err(|e| format!("CPython WASI load failed: {e}"))?;
    Ok((sha, module))
}

fn load_cpython_module(dir: &Path) -> Result<Module> {
    let wasm_path = dir.join("python.wasm");
    let mut f = fs::File::open(&wasm_path)?;
    let mut head = Vec::new();
    f.read_to_end(&mut head)?;
    let sha = crate::sha256(&head);
    {
        let guard = CPYTHON_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_sha, module)) = guard.as_ref()
            && *cached_sha == sha
        {
            return Ok(module.clone());
        }
    }
    let (sha, module) = precompile_bundle(dir)?;
    *CPYTHON_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((sha, module.clone()));
    Ok(module)
}

fn install_from_url(url: Option<&str>) -> Result<(PathBuf, String)> {
    let target = cache_dir()?;
    let dl_url = url.unwrap_or(DEFAULT_CPYTHON_URL);
    let mut response = crate::tls::agent(120)?
        .get(dl_url)
        .call()
        .map_err(|e| format!("CPython WASI download failed: {e}"))?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(128 << 20)
        .read_to_end(&mut bytes)?;
    let temp_zip = tempfile::NamedTempFile::new()?;
    fs::write(temp_zip.path(), &bytes)?;
    extract_zip_bundle(temp_zip.path(), &target)?;
    let (sha, _) = precompile_bundle(&target)?;
    Ok((target, sha))
}

pub fn ensure_bundle(db: &Connection, session: &str) -> Result<PathBuf> {
    if let Some(dir) = find_bundle(db)? {
        return Ok(dir);
    }
    if team::cfg(db, "cpython_auto_install", 1)? == 0 {
        return Err(
            "CPython-WASI is not installed; run `walnut wasm install-cpython` or set WALNUT_CPYTHON_WASM"
                .into(),
        );
    }
    runtime::say(session, "  installing CPython-WASI runtime (one-time)...");
    let (dir, _) = install_from_url(None)?;
    Ok(dir)
}

pub fn install_cli(_db: &Connection, args: &[String]) -> Result<()> {
    let target = cache_dir()?;
    let mut src_path: Option<String> = None;
    let mut url: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--path" if i + 1 < args.len() => {
                src_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--url" if i + 1 < args.len() => {
                url = Some(args[i + 1].clone());
                i += 2;
            }
            _ => {
                return Err(
                    "usage: walnut wasm install-cpython [--path DIR_OR_ZIP | --url URL]".into(),
                );
            }
        }
    }
    let sha = if let Some(path_str) = src_path {
        let p = Path::new(&path_str);
        if p.is_file() {
            extract_zip_bundle(p, &target)?;
        } else if bundle_valid(p) {
            if target.exists() {
                fs::remove_dir_all(&target)?;
            }
            fs::create_dir_all(&target)?;
            fs::copy(p.join("python.wasm"), target.join("python.wasm"))?;
            copy_dir_recursive(&p.join("lib"), &target.join("lib"))?;
        } else {
            return Err("expected a .zip file or directory with python.wasm and lib/".into());
        }
        precompile_bundle(&target)?.0
    } else {
        install_from_url(url.as_deref())?.1
    };
    println!(
        "installed CPython-WASI at {} (sha256 {sha:.12})",
        target.display()
    );
    Ok(())
}

pub fn run_direct(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    code: &str,
) -> Result<String> {
    let bundle = ensure_bundle(db, session)?;
    let module = load_cpython_module(&bundle)?;
    let fuel_limit = team::cfg(db, "cpython_fuel", DEFAULT_CPYTHON_FUEL as i64)?
        .max(100_000) as u64;
    let mem_limit = (team::cfg(db, "cpython_memory", DEFAULT_CPYTHON_MEMORY as i64)? as usize)
        .clamp(16 << 20, MAX_MEMORY);
    let mut linker: Linker<CpythonState> = Linker::new(engine());
    p1::add_to_linker_sync(&mut linker, |s| &mut s.wasi)?;

    for _attempt in 0..=MAX_YIELDS {
        if runtime::interrupted() {
            return Err("interrupted".into());
        }
        let kernel = RefCell::new(Kernel::new(
            db,
            session,
            turn,
            owner,
            call_id,
            false,
            fuel_limit,
        )?);
        let prelude_dir = tempfile::TempDir::new()?;
        fs::write(prelude_dir.path().join("walnut.py"), WALNUT_PY)?;
        fs::write(
            prelude_dir.path().join("_effects.json"),
            kernel.borrow().cached_responses_json(),
        )?;
        let ws = vfs::WasiWorkspace::materialize(db)?;
        let stdout_pipe = MemoryOutputPipe::new(MAX_OUTPUT);
        let stderr_pipe = MemoryOutputPipe::new(64_000);
        let mut wasi_builder = WasiCtxBuilder::new();
        wasi_builder
            .stdout(stdout_pipe.clone())
            .stderr(stderr_pipe.clone())
            .args(&["python", "-B", "-c", code])
            .envs(&[
                ("PYTHONHOME", "/"),
                ("PYTHONPATH", "/walnut_prelude"),
                ("HOME", "/workspace"),
                ("PYTHONNOUSERSITE", "1"),
            ])
            .preopened_dir(bundle.join("lib"), "/lib", FsPerms::ReadOnly)?
            .preopened_dir(prelude_dir.path(), "/walnut_prelude", FsPerms::ReadOnly)?
            .preopened_dir(ws.path(), "/workspace", FsPerms::ReadWrite)?
            .preopened_dir(ws.path(), ".", FsPerms::ReadWrite)?;
        let state = CpythonState {
            limits: StoreLimitsBuilder::new()
                .memory_size(mem_limit)
                .table_elements(16384)
                .instances(2)
                .build(),
            wasi: wasi_builder.build_p1(),
        };
        let mut store = Store::new(engine(), state);
        store.limiter(|s| &mut s.limits);
        store.set_fuel(fuel_limit)?;
        configure_deadline(&mut store, Duration::from_secs(30));

        let instance = linker.instantiate(&mut store, &module)?;
        let start = instance.get_typed_func::<(), ()>(&mut store, "_start")?;
        let call_res = start.call(&mut store, ());
        let fuel_left = store.get_fuel().unwrap_or(0);
        let stdout_bytes = stdout_pipe.contents();
        let stderr_bytes = stderr_pipe.contents();
        let stdout_text = String::from_utf8_lossy(&stdout_bytes).into_owned();
        let stderr_text = String::from_utf8_lossy(&stderr_bytes).into_owned();
        drop(store);

        let exit_code = match call_res {
            Ok(()) => 0,
            Err(err) => match err.downcast_ref::<I32Exit>() {
                Some(I32Exit(code)) => *code,
                None => {
                    let msg = if stderr_text.trim().is_empty() {
                        format!("CPython-WASI trap: {err}")
                    } else {
                        format!("CPython-WASI trap: {err}\n{}", stderr_text.trim())
                    };
                    return Err(msg.into());
                }
            },
        };

        if exit_code == YIELD_CODE {
            let yield_line = stdout_text
                .lines()
                .rev()
                .find_map(|line| line.strip_prefix(YIELD_MARKER))
                .ok_or("CPython-WASI yield missing payload")?;
            let target_seq: i64 = {
                let k = kernel.borrow();
                let s: i64 = db.scalar(
                    "SELECT coalesce(CAST(?->>'seq' AS INTEGER),0)",
                    [yield_line],
                )?;
                let next_expected = k.logged.len() as i64 + 1;
                if s > 0 { s } else { next_expected }
            };
            {
                let mut k = kernel.borrow_mut();
                k.seq = target_seq - 1;
            }
            Kernel::apply_effect_ref(&kernel, yield_line, fuel_left)?;
            continue;
        }
        if exit_code != 0 {
            let detail = if stderr_text.trim().is_empty() {
                stdout_text.trim().to_string()
            } else {
                stderr_text.trim().to_string()
            };
            return Err(format!("CPython-WASI exited with code {exit_code}: {detail}").into());
        }

        let diff = ws.diff()?;
        if !diff.writes.is_empty() || !diff.deletes.is_empty() {
            let next_seq = kernel.borrow().logged.keys().next_back().copied().unwrap_or(0) + 1;
            let fuel_used = fuel_limit.saturating_sub(fuel_left) as i64;
            let tx = runtime::owned(db, session, owner)?;
            let (writes, deletes) = vfs::commit_diff(&tx, turn, &diff)?;
            let summary = format!("{{\"writes\":{writes},\"deletes\":{deletes}}}");
            let req_hash = crate::sha256(format!("wasi_fs_commit\0{summary}"));
            tx.execute(
                "INSERT OR IGNORE INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,?,1,?)",
                params![turn, call_id, next_seq, "wasi_fs_commit", req_hash, summary, summary, fuel_used],
            )?;
            tx.commit()?;
        }

        let clean_lines: Vec<&str> = stdout_text
            .lines()
            .filter(|l| !l.starts_with(YIELD_MARKER))
            .collect();
        let output = clean_lines.join("\n").trim().to_string();
        return Ok(if output.is_empty() {
            "ok".into()
        } else {
            output
        });
    }
    Err("CPython-WASI exceeded 32 host effect yields".into())
}

pub fn execute(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    id: &str,
    code: &str,
) -> Result<bool> {
    let started = Instant::now();
    let result = run_direct(db, session, turn, owner, id, code);
    if runtime::interrupted() {
        return Err("interrupted".into());
    }
    let tx = runtime::owned(db, session, owner)?;
    tools::record(&tx, session, turn, id, result, started)?;
    tx.commit()?;
    Ok(false)
}
