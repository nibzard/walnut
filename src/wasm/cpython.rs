use crate::Result;
use crate::store::Query;
use crate::wasm::{MAX_MEMORY, MAX_OUTPUT, configure_deadline, engine, runtime::Kernel, vfs};
use crate::{local, runtime, team};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    cell::RefCell,
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    os::fd::{FromRawFd, OwnedFd},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, UNIX_EPOCH},
};
use wasmtime::{Linker, Module, Store, StoreLimits, StoreLimitsBuilder, UpdateDeadline};
use wasmtime_wasi::cli::{InputFile, OutputFile};
use wasmtime_wasi::p1::{self, WasiP1Ctx};
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{FsPerms, WasiCtxBuilder};
use zip::ZipArchive;

const DEFAULT_CPYTHON_URL: &str = "https://github.com/brettcannon/cpython-wasi-build/releases/download/v3.15.2/python-3.15.2-wasi_sdk-33.zip";
const DEFAULT_CPYTHON_FUEL: u64 = 5_000_000_000;
const WORKER_BOOT_FUEL: u64 = u64::MAX / 4;
const COMPILEALL_FUEL: u64 = 50_000_000_000;
const DEFAULT_CPYTHON_MEMORY: usize = 134_217_728;
const WORKER_MAX_JOBS: usize = 64;
const RPC_MARKER: &str = "\x1eWALNUT_RPC:";
const READY_MARKER: &str = "\x1eWALNUT_READY";
const DONE_MARKER: &str = "\x1eWALNUT_DONE:";

const WALNUT_PY: &str = r#"import base64, json, sys
_SEQ = 0
_RAW_IN = None
_RAW_OUT = None
def _call(kind, **kw):
    global _SEQ
    _SEQ += 1
    payload = {"seq": _SEQ, "kind": kind}
    payload.update(kw)
    out = _RAW_OUT if _RAW_OUT is not None else sys.stdout
    inp = _RAW_IN if _RAW_IN is not None else sys.stdin
    out.write("\x1eWALNUT_RPC:" + json.dumps(payload, separators=(",", ":")) + "\n")
    out.flush()
    line = inp.readline()
    if not line:
        raise RuntimeError("walnut host pipe closed")
    resp = json.loads(line)
    if isinstance(resp, dict) and "__walnut_fatal__" in resp:
        raise RuntimeError(resp["__walnut_fatal__"])
    return resp
def _as_text(resp):
    if isinstance(resp, dict) and "error" in resp:
        return "error: " + str(resp["error"])
    if isinstance(resp, str):
        return resp
    return json.dumps(resp)
def sql(query):
    return _as_text(_call("sql_exec", query=query))
def reads(query):
    return _as_text(_call("sql_read", query=query))
def luna(question, text="", **kw):
    return _call("luna_judge", question=question, text=text, **kw)
def outbox(payload, key="", kind="webhook"):
    return _call("outbox_emit", outbox_kind=kind, payload=payload, key=key)
def clock_now():
    return _call("clock_now")
def rand_u64():
    return _call("rand_u64")
def request(operation, arguments=None):
    return {"operation": operation, "arguments": arguments}
def host(operation, arguments=None):
    if arguments is None:
        arguments = {}
    if not isinstance(arguments, dict):
        raise TypeError("expected a dictionary of host arguments")
    if operation == "reads":
        return _as_text(_call("sql_read", query=arguments.get("code", "")))
    if operation == "sql":
        return _as_text(_call("sql_exec", query=arguments.get("code", "")))
    if operation in ("luna", "decide", "choose", "decide_batch"):
        kw = dict(arguments)
        kw["mode"] = operation
        return _as_text(_call("luna_judge", **kw))
    return _as_text(_call("host_call", operation=operation, arguments=arguments))
def read(path, offset=0, size=None):
    args = {"path": path, "offset": offset}
    if size is not None:
        args["size"] = size
    data = host("read_bytes", args)
    if not data.startswith("bytes:"):
        raise ValueError(data)
    return base64.b64decode(data[6:])
"#;

const WORKER_PY: &str = r#"import ast, base64, collections, csv, datetime, decimal, functools, hashlib, io, itertools, json, linecache, math, os, re, statistics, sys, traceback
import walnut
_RAW_IN = sys.stdin
_RAW_OUT = sys.stdout
_RAW_ERR = sys.stderr
walnut._RAW_IN = _RAW_IN
walnut._RAW_OUT = _RAW_OUT
_RW = os.environ.get("WALNUT_RW") == "1"
_BASE_MODULES = set(sys.modules.keys())
class _CappedIO(io.StringIO):
    def __init__(self, limit=256000):
        super().__init__()
        self._limit = limit
        self._bytes = 0
    def write(self, s):
        self._bytes += len(s.encode("utf-8"))
        if self._bytes > self._limit:
            raise ValueError("Python output exceeds 256000 bytes")
        return super().write(s)
def _norm(v, depth=0):
    if depth > 12:
        raise ValueError("Python result exceeds output limits")
    if v is None or isinstance(v, (bool, int, str)):
        return v
    if isinstance(v, float):
        if not math.isfinite(v):
            raise ValueError("expected a finite number")
        return v
    if isinstance(v, (list, tuple)):
        if len(v) > 4000:
            raise ValueError("sequence exceeds 4000 entries")
        return [_norm(x, depth + 1) for x in v]
    if isinstance(v, dict):
        if len(v) > 4000:
            raise ValueError("dictionary exceeds 4000 entries")
        out = {}
        for k, val in v.items():
            if not isinstance(k, str):
                raise TypeError("use string keys")
            out[k] = _norm(val, depth + 1)
        return out
    raise TypeError("use a JSON-compatible final expression")
_RAW_OUT.write("\x1eWALNUT_READY\n")
_RAW_OUT.flush()
while True:
    _line = _RAW_IN.readline()
    if not _line:
        break
    _job = json.loads(_line)
    _src = _job["code"]
    _inp = _job.get("input")
    _out = _CappedIO()
    _err = _CappedIO()
    walnut._SEQ = 0
    linecache.cache["<walnut>"] = (len(_src), None, _src.splitlines(True), "<walnut>")
    _ns = {"__name__": "__main__", "walnut": walnut, "host": walnut.host, "request": walnut.request, "read": walnut.read}
    if _inp is not None:
        _ns["value"] = json.loads(_inp)
    _ok = True
    _encoded = None
    _err_msg = None
    sys.stdin = io.StringIO("")
    sys.stdout = _out
    sys.stderr = _err
    try:
        if _RW:
            os.chdir("/workspace")
        _tree = ast.parse(_src, "<walnut>", "exec")
        _val = None
        _has_expr = False
        if _tree.body and isinstance(_tree.body[-1], ast.Expr):
            _last = _tree.body.pop()
            if _tree.body:
                exec(compile(_tree, "<walnut>", "exec"), _ns)
            _val = eval(compile(ast.Expression(_last.value), "<walnut>", "eval"), _ns)
            _has_expr = _val is not None
        else:
            exec(compile(_tree, "<walnut>", "exec"), _ns)
        if _has_expr:
            _encoded = json.dumps(_norm(_val), ensure_ascii=False, separators=(",", ":"))
            if len(_encoded.encode("utf-8")) > 256000:
                raise ValueError("Python result exceeds output limits")
    except SystemExit as _se:
        if _se.code is not None and _se.code != 0:
            _ok = False
            _err_msg = "Python exited with code " + str(_se.code)
    except Exception:
        _ok = False
        _err_msg = traceback.format_exc().strip()
    finally:
        sys.stdin = _RAW_IN
        sys.stdout = _RAW_OUT
        sys.stderr = _RAW_ERR
        for _k in list(sys.modules.keys()):
            if _k not in _BASE_MODULES:
                sys.modules.pop(_k, None)
        _ns.clear()
        if _RW:
            try:
                os.chdir("/workspace")
            except OSError:
                pass
    _resp = {"ok": _ok, "stdout": _out.getvalue(), "stderr": _err.getvalue(), "result": _encoded, "error": _err_msg}
    _RAW_OUT.write("\x1eWALNUT_DONE:" + json.dumps(_resp, ensure_ascii=False, separators=(",", ":")) + "\n")
    _RAW_OUT.flush()
"#;

static CPYTHON_CACHE: LazyLock<Mutex<Option<(String, Module)>>> = LazyLock::new(Default::default);
static WORKSPACE_POOL: LazyLock<Mutex<Option<WarmWorker>>> = LazyLock::new(Default::default);
static REPLAY_POOL: LazyLock<Mutex<Option<WarmWorker>>> = LazyLock::new(Default::default);

struct CpythonState {
    limits: StoreLimits,
    wasi: WasiP1Ctx,
}

pub struct CpythonOutcome {
    pub stdout: String,
    pub result_json: Option<String>,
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

fn meta_fingerprint(wasm_path: &Path) -> Result<String> {
    let meta = fs::metadata(wasm_path)?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(format!(
        "{}\0{}\0{}",
        crate::wasm::host_precompile_key(),
        meta.len(),
        mtime
    ))
}

fn precompile_bundle(dir: &Path) -> Result<(String, Module)> {
    let wasm_path = dir.join("python.wasm");
    let fp = meta_fingerprint(&wasm_path)?;
    let cwasm_path = dir.join("python.cwasm");
    let meta_path = dir.join("python.cwasm.meta");
    if cwasm_path.is_file()
        && meta_path.is_file()
        && fs::read_to_string(&meta_path).ok().as_deref() == Some(fp.as_str())
        && let Ok(module) = unsafe { Module::deserialize_file(engine(), &cwasm_path) }
    {
        return Ok((fp, module));
    }
    let wasm_bytes = fs::read(&wasm_path)?;
    let compiled = engine()
        .precompile_module(&wasm_bytes)
        .map_err(|e| format!("CPython WASI precompile failed: {e}"))?;
    fs::write(&cwasm_path, &compiled)?;
    fs::write(&meta_path, &fp)?;
    let module = unsafe { Module::deserialize(engine(), &compiled) }
        .map_err(|e| format!("CPython WASI load failed: {e}"))?;
    Ok((fp, module))
}

fn precompile_stdlib(dir: &Path, module: &Module) -> Result<()> {
    let marker = dir.join("lib").join(".pyc_ready");
    if marker.is_file() {
        return Ok(());
    }
    let mut linker: Linker<CpythonState> = Linker::new(engine());
    p1::add_to_linker_sync(&mut linker, |s| &mut s.wasi)?;
    let stdout_pipe = MemoryOutputPipe::new(64_000);
    let stderr_pipe = MemoryOutputPipe::new(64_000);
    let mut wasi_builder = WasiCtxBuilder::new();
    wasi_builder
        .stdout(stdout_pipe)
        .stderr(stderr_pipe)
        .args(&["python", "-m", "compileall", "-q", "/lib"])
        .env("PYTHONHOME", "/")
        .preopened_dir(dir.join("lib"), "/lib", FsPerms::ReadWrite)?;
    let state = CpythonState {
        limits: StoreLimitsBuilder::new()
            .memory_size(DEFAULT_CPYTHON_MEMORY)
            .table_elements(16384)
            .instances(2)
            .build(),
        wasi: wasi_builder.build_p1(),
    };
    let mut store = Store::new(engine(), state);
    store.limiter(|s| &mut s.limits);
    store.set_fuel(COMPILEALL_FUEL)?;
    configure_deadline(&mut store, Duration::from_secs(120));
    let instance = linker.instantiate(&mut store, module)?;
    let start = instance.get_typed_func::<(), ()>(&mut store, "_start")?;
    let res = start.call(&mut store, ());
    if let Err(err) = res
        && !matches!(err.downcast_ref::<I32Exit>(), Some(I32Exit(0)))
    {
        return Err(format!("CPython stdlib compileall failed: {err}").into());
    }
    fs::write(marker, b"1")?;
    Ok(())
}

fn load_cpython_module(dir: &Path) -> Result<Module> {
    let wasm_path = dir.join("python.wasm");
    let fp = meta_fingerprint(&wasm_path)?;
    {
        let guard = CPYTHON_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_fp, module)) = guard.as_ref()
            && *cached_fp == fp
        {
            return Ok(module.clone());
        }
    }
    let (fp, module) = precompile_bundle(dir)?;
    let _ = precompile_stdlib(dir, &module);
    *CPYTHON_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((fp, module.clone()));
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
    let (_, module) = precompile_bundle(&target)?;
    precompile_stdlib(&target, &module)?;
    let sha = crate::sha256(fs::read(target.join("python.wasm"))?);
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
        let (_, module) = precompile_bundle(&target)?;
        precompile_stdlib(&target, &module)?;
        crate::sha256(fs::read(target.join("python.wasm"))?)
    } else {
        install_from_url(url.as_deref())?.1
    };
    println!(
        "installed CPython-WASI at {} (sha256 {sha:.12})",
        target.display()
    );
    Ok(())
}

use wasmtime_wasi::I32Exit;

fn os_pipe() -> Result<(File, File)> {
    let mut fds = [0 as libc::c_int; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let r = unsafe { File::from(OwnedFd::from_raw_fd(fds[0])) };
    let w = unsafe { File::from(OwnedFd::from_raw_fd(fds[1])) };
    Ok((r, w))
}

#[derive(deser::Deserialize)]
struct WorkerDone {
    ok: bool,
    stdout: String,
    stderr: String,
    result: Option<String>,
    error: Option<String>,
}

struct WarmWorker {
    bundle: PathBuf,
    mem_limit: usize,
    rw_workspace: bool,
    workspace: tempfile::TempDir,
    _prelude: tempfile::TempDir,
    reader: BufReader<File>,
    writer: Option<File>,
    stderr_pipe: MemoryOutputPipe,
    deadline: Arc<Mutex<Option<Instant>>>,
    fuel_budget: Arc<AtomicU64>,
    reset_fuel: Arc<AtomicBool>,
    last_spent: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<wasmtime::Result<()>>>,
    jobs: usize,
}

impl Drop for WarmWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        *self.deadline.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        drop(self.writer.take());
        engine().increment_epoch();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl WarmWorker {
    fn spawn(bundle: &Path, module: &Module, mem_limit: usize, rw_workspace: bool) -> Result<Self> {
        let prelude = tempfile::TempDir::new()?;
        fs::write(prelude.path().join("walnut.py"), WALNUT_PY)?;
        fs::write(prelude.path().join("_run.py"), WORKER_PY)?;
        let workspace = tempfile::TempDir::new()?;
        let (host_read, guest_write) = os_pipe()?;
        let (guest_read, host_write) = os_pipe()?;
        let stderr_pipe = MemoryOutputPipe::new(64_000);
        let mut linker: Linker<CpythonState> = Linker::new(engine());
        p1::add_to_linker_sync(&mut linker, |s| &mut s.wasi)?;
        let ws_perms = if rw_workspace {
            FsPerms::ReadWrite
        } else {
            FsPerms::ReadOnly
        };
        let mut wasi_builder = WasiCtxBuilder::new();
        wasi_builder
            .stdin(InputFile::new(guest_read))
            .stdout(OutputFile::new(guest_write))
            .stderr(stderr_pipe.clone())
            .args(&["python", "/walnut_prelude/_run.py"])
            .envs(&[
                ("PYTHONHOME", "/"),
                ("PYTHONPATH", "/walnut_prelude"),
                ("HOME", "/workspace"),
                ("PYTHONNOUSERSITE", "1"),
                ("WALNUT_RW", if rw_workspace { "1" } else { "0" }),
            ])
            .preopened_dir(bundle.join("lib"), "/lib", FsPerms::ReadOnly)?
            .preopened_dir(prelude.path(), "/walnut_prelude", FsPerms::ReadOnly)?
            .preopened_dir(workspace.path(), "/workspace", ws_perms)?
            .preopened_dir(workspace.path(), ".", ws_perms)?;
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
        store.set_fuel(WORKER_BOOT_FUEL)?;
        store.set_epoch_deadline(1);
        let deadline: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(Some(
            Instant::now() + Duration::from_secs(30),
        )));
        let fuel_budget = Arc::new(AtomicU64::new(WORKER_BOOT_FUEL));
        let reset_fuel = Arc::new(AtomicBool::new(false));
        let start_fuel = Arc::new(AtomicU64::new(WORKER_BOOT_FUEL));
        let last_spent = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let dl_cb = Arc::clone(&deadline);
        let fb_cb = Arc::clone(&fuel_budget);
        let rf_cb = Arc::clone(&reset_fuel);
        let sf_cb = Arc::clone(&start_fuel);
        let ls_cb = Arc::clone(&last_spent);
        let stop_cb = Arc::clone(&stop);
        store.epoch_deadline_callback(move |cx| {
            if stop_cb.load(Ordering::Acquire) {
                return Err(wasmtime::Error::msg("worker stopped"));
            }
            let cur_dl = *dl_cb.lock().unwrap_or_else(|e| e.into_inner());
            use wasmtime::AsContext;
            if let Ok(rem) = cx.as_context().get_fuel() {
                if rf_cb.swap(false, Ordering::AcqRel) {
                    sf_cb.store(rem, Ordering::Release);
                    ls_cb.store(0, Ordering::Release);
                } else if cur_dl.is_some() {
                    let spent = sf_cb.load(Ordering::Acquire).saturating_sub(rem);
                    ls_cb.store(spent, Ordering::Release);
                    if spent >= fb_cb.load(Ordering::Acquire) {
                        return Err(wasmtime::Error::msg("out of fuel"));
                    }
                }
            }
            if cur_dl.is_some() && runtime::interrupted() {
                return Err(wasmtime::Error::msg("interrupted"));
            }
            if let Some(dl) = cur_dl
                && Instant::now() >= dl
            {
                return Err(wasmtime::Error::msg("WASM timeout"));
            }
            Ok(UpdateDeadline::Continue(1))
        });

        let module_owned = module.clone();
        let handle = std::thread::spawn(move || -> wasmtime::Result<()> {
            let instance = linker.instantiate(&mut store, &module_owned)?;
            let start = instance.get_typed_func::<(), ()>(&mut store, "_start")?;
            start.call(&mut store, ())
        });

        let mut reader = BufReader::new(host_read);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let err = match handle.join() {
                        Ok(Ok(())) => "CPython worker exited before ready".into(),
                        Ok(Err(e)) => {
                            let s = String::from_utf8_lossy(&stderr_pipe.contents()).into_owned();
                            if s.trim().is_empty() {
                                format!("Python boot trap: {e}")
                            } else {
                                format!("Python boot trap: {e}\n{}", s.trim())
                            }
                        }
                        Err(_) => "CPython worker thread panicked".into(),
                    };
                    return Err(err.into());
                }
                Ok(_) => {
                    if line.trim_end_matches(['\r', '\n']) == READY_MARKER {
                        break;
                    }
                }
                Err(e) => return Err(format!("CPython worker pipe error: {e}").into()),
            }
        }
        *deadline.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(Self {
            bundle: bundle.to_path_buf(),
            mem_limit,
            rw_workspace,
            workspace,
            _prelude: prelude,
            reader,
            writer: Some(host_write),
            stderr_pipe,
            deadline,
            fuel_budget,
            reset_fuel,
            last_spent,
            stop,
            handle: Some(handle),
            jobs: 0,
        })
    }

    fn run_job(
        &mut self,
        code: &str,
        input_json: Option<&str>,
        fuel_limit: u64,
        timeout: Duration,
        mut on_rpc: impl FnMut(&str) -> Result<String>,
    ) -> std::result::Result<CpythonOutcome, (String, bool)> {
        self.jobs += 1;
        *self.deadline.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + timeout);
        self.fuel_budget.store(fuel_limit, Ordering::Release);
        self.last_spent.store(0, Ordering::Release);
        self.reset_fuel.store(true, Ordering::Release);
        engine().increment_epoch();
        let job_json = match (
            deser_json::to_string(code),
            input_json.map(deser_json::to_string).transpose(),
        ) {
            (Ok(c), Ok(Some(i))) => format!("{{\"code\":{c},\"input\":{i}}}\n"),
            (Ok(c), Ok(None)) => format!("{{\"code\":{c},\"input\":null}}\n"),
            _ => return Err(("failed to serialize Python job".into(), true)),
        };
        let Some(w) = self.writer.as_mut() else {
            return Err(("CPython worker writer closed".into(), false));
        };
        if w.write_all(job_json.as_bytes()).is_err() || w.flush().is_err() {
            return Err(("CPython worker pipe write failed".into(), false));
        }

        let mut extra_stdout = String::new();
        let mut line = String::new();
        loop {
            line.clear();
            match self.reader.read_line(&mut line) {
                Ok(0) => {
                    let stderr_text =
                        String::from_utf8_lossy(&self.stderr_pipe.contents()).into_owned();
                    let detail = match self.handle.take().map(|h| h.join()) {
                        Some(Ok(Ok(()))) => "CPython worker exited".into(),
                        Some(Ok(Err(e))) => match e.downcast_ref::<I32Exit>() {
                            Some(I32Exit(c)) => format!("Python exited with code {c}"),
                            None if stderr_text.trim().is_empty() => format!("Python trap: {e}"),
                            None => format!("Python trap: {e}\n{}", stderr_text.trim()),
                        },
                        _ => "CPython worker crashed".into(),
                    };
                    return Err((detail, false));
                }
                Ok(_) => {
                    if let Some((prefix, rest)) = line.split_once(RPC_MARKER) {
                        if !prefix.is_empty() {
                            extra_stdout.push_str(prefix);
                        }
                        if extra_stdout.len() > MAX_OUTPUT {
                            return Err(("Python output exceeds 256000 bytes".into(), false));
                        }
                        let req_json = rest.trim();
                        match on_rpc(req_json) {
                            Ok(resp) => {
                                if let Some(w) = self.writer.as_mut()
                                    && (writeln!(w, "{resp}").is_err() || w.flush().is_err())
                                {
                                    return Err(("CPython worker RPC write failed".into(), false));
                                }
                            }
                            Err(e) => {
                                let msg = deser_json::to_string(&e.to_string())
                                    .unwrap_or_else(|_| "\"error\"".into());
                                if let Some(w) = self.writer.as_mut() {
                                    let _ = writeln!(w, "{{\"__walnut_fatal__\":{msg}}}");
                                    let _ = w.flush();
                                }
                            }
                        }
                    } else if let Some((prefix, rest)) = line.split_once(DONE_MARKER) {
                        if !prefix.is_empty() {
                            extra_stdout.push_str(prefix);
                        }
                        *self.deadline.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        let done: WorkerDone = deser_json::from_str(rest.trim())
                            .map_err(|e| (format!("invalid worker output: {e}"), false))?;
                        if !done.ok {
                            let detail = done
                                .error
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or_else(|| done.stderr.trim().to_string());
                            return Err((detail, true));
                        }
                        let mut combined = extra_stdout;
                        combined.push_str(&done.stdout);
                        if !done.stderr.trim().is_empty() {
                            if !combined.is_empty() && !combined.ends_with('\n') {
                                combined.push('\n');
                            }
                            combined.push_str(done.stderr.trim());
                        }
                        if combined.len() > MAX_OUTPUT {
                            return Err(("Python output exceeds 256000 bytes".into(), true));
                        }
                        return Ok(CpythonOutcome {
                            stdout: combined.trim().to_string(),
                            result_json: done.result,
                        });
                    } else {
                        extra_stdout.push_str(&line);
                        if extra_stdout.len() > MAX_OUTPUT {
                            return Err(("Python output exceeds 256000 bytes".into(), false));
                        }
                    }
                }
                Err(e) => {
                    return Err((format!("CPython worker read failed: {e}"), false));
                }
            }
        }
    }
}

fn take_worker(
    pool: &Mutex<Option<WarmWorker>>,
    bundle: &Path,
    module: &Module,
    mem_limit: usize,
    rw_workspace: bool,
) -> Result<WarmWorker> {
    {
        let mut guard = pool.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = guard.take()
            && w.bundle == bundle
            && w.mem_limit == mem_limit
            && w.rw_workspace == rw_workspace
            && w.jobs < WORKER_MAX_JOBS
        {
            return Ok(w);
        }
    }
    WarmWorker::spawn(bundle, module, mem_limit, rw_workspace)
}

fn return_worker(pool: &Mutex<Option<WarmWorker>>, worker: WarmWorker) {
    if worker.jobs >= WORKER_MAX_JOBS {
        return;
    }
    let mut guard = pool.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(worker);
    }
}

fn run_with_pool(
    pool: &Mutex<Option<WarmWorker>>,
    db: Option<&Connection>,
    bundle: &Path,
    module: &Module,
    code: &str,
    input_json: Option<&str>,
    rw_workspace: bool,
    fuel_limit: u64,
    mem_limit: usize,
    timeout: Duration,
    on_rpc: impl FnMut(&str) -> Result<String>,
) -> Result<(CpythonOutcome, Option<vfs::VfsDiff>, u64)> {
    if code.chars().count() > 32000 {
        return Err("Python code exceeds 32000 characters".into());
    }
    let mut worker = take_worker(pool, bundle, module, mem_limit, rw_workspace)?;
    let snap = if let Some(conn) = db {
        Some(vfs::populate_dir(conn, worker.workspace.path())?)
    } else {
        let _ = vfs::clear_dir(worker.workspace.path());
        None
    };
    let res = worker.run_job(code, input_json, fuel_limit, timeout, on_rpc);
    match res {
        Ok(outcome) => {
            let diff = if let Some((ref init_files, ref init_dirs)) = snap {
                Some(vfs::diff_dir(worker.workspace.path(), init_files, init_dirs)?)
            } else {
                None
            };
            let _ = vfs::clear_dir(worker.workspace.path());
            let fuel_used = worker.last_spent.load(Ordering::Acquire);
            return_worker(pool, worker);
            Ok((outcome, diff, fuel_used))
        }
        Err((msg, reusable)) => {
            if reusable {
                let _ = vfs::clear_dir(worker.workspace.path());
                return_worker(pool, worker);
            }
            Err(msg.into())
        }
    }
}

pub fn run_python_outcome(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    code: &str,
) -> Result<(CpythonOutcome, bool)> {
    let bundle = ensure_bundle(db, session)?;
    let module = load_cpython_module(&bundle)?;
    let fuel_limit = team::cfg(db, "cpython_fuel", DEFAULT_CPYTHON_FUEL as i64)?
        .max(100_000) as u64;
    let mem_limit = (team::cfg(db, "cpython_memory", DEFAULT_CPYTHON_MEMORY as i64)? as usize)
        .clamp(16 << 20, MAX_MEMORY);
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
    let db_conn: &Connection = unsafe { &*kernel.borrow().db_ptr() };
    let (outcome, diff, fuel_used) = run_with_pool(
        &WORKSPACE_POOL,
        Some(db_conn),
        &bundle,
        &module,
        code,
        None,
        true,
        fuel_limit,
        mem_limit,
        Duration::from_secs(30),
        |req_json| Kernel::apply_effect_ref(&kernel, req_json, fuel_limit),
    )?;
    let had_effects = kernel.borrow().seq > 0;
    if let Some(diff) = diff
        && (!diff.writes.is_empty() || !diff.deletes.is_empty())
    {
        let next_seq = kernel.borrow().seq + 1;
        let tx = runtime::owned(db, session, owner)?;
        let (writes, deletes) = vfs::commit_diff(&tx, turn, &diff)?;
        let summary = format!("{{\"writes\":{writes},\"deletes\":{deletes}}}");
        let req_hash = crate::sha256(format!("wasi_fs_commit\0{summary}"));
        tx.execute(
            "INSERT OR IGNORE INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,?,1,?)",
            params![turn, call_id, next_seq, "wasi_fs_commit", req_hash, summary, summary, fuel_used as i64],
        )?;
        tx.commit()?;
    }
    Ok((outcome, had_effects))
}

pub fn format_outcome(db: &Connection, outcome: CpythonOutcome) -> Result<String> {
    match outcome.result_json {
        Some(json) => {
            let formatted: String = db.scalar("SELECT py_json(?,0)", [json])?;
            if outcome.stdout.is_empty() {
                Ok(formatted)
            } else {
                Ok(format!("{}\n{formatted}", outcome.stdout))
            }
        }
        None => Ok(if outcome.stdout.is_empty() {
            "ok".into()
        } else {
            outcome.stdout
        }),
    }
}

pub fn run_direct(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    code: &str,
) -> Result<String> {
    let (outcome, _) = run_python_outcome(db, session, turn, owner, call_id, code)?;
    format_outcome(db, outcome)
}

pub fn replay_logged_call(
    db: &mut Connection,
    session: &str,
    turn: i64,
    call_id: &str,
    code: &str,
) -> Result<String> {
    if let Some(json) = crate::wasm::fast_req::parse_request_expr(code) {
        return Ok(json);
    }
    let bundle = find_bundle(db)?.ok_or("CPython-WASI is not installed for Python replay")?;
    let module = load_cpython_module(&bundle)?;
    let fuel_limit = team::cfg(db, "cpython_fuel", DEFAULT_CPYTHON_FUEL as i64)?
        .max(100_000) as u64;
    let mem_limit = (team::cfg(db, "cpython_memory", DEFAULT_CPYTHON_MEMORY as i64)? as usize)
        .clamp(16 << 20, MAX_MEMORY);
    let kernel = RefCell::new(Kernel::new(
        db,
        session,
        turn,
        "replay",
        call_id,
        true,
        fuel_limit,
    )?);
    let db_conn: &Connection = unsafe { &*kernel.borrow().db_ptr() };
    let (outcome, _, _) = run_with_pool(
        &WORKSPACE_POOL,
        Some(db_conn),
        &bundle,
        &module,
        code,
        None,
        true,
        fuel_limit,
        mem_limit,
        Duration::from_secs(30),
        |req_json| Kernel::apply_effect_ref(&kernel, req_json, fuel_limit),
    )?;
    format_outcome(db, outcome)
}

pub fn run_replay(
    db: &mut Connection,
    code: &str,
    input_json: Option<&str>,
    max_chars: usize,
    timeout: Duration,
    mut read_fn: impl FnMut(&mut Connection, &str) -> Result<String>,
) -> Result<String> {
    let bundle = find_bundle(db)?.ok_or("CPython-WASI is not installed for Python replay")?;
    let module = load_cpython_module(&bundle)?;
    let fuel_limit = team::cfg(db, "cpython_fuel", DEFAULT_CPYTHON_FUEL as i64)?
        .max(100_000) as u64;
    let mem_limit = (team::cfg(db, "cpython_memory", DEFAULT_CPYTHON_MEMORY as i64)? as usize)
        .clamp(16 << 20, MAX_MEMORY);
    let mut calls = 0usize;
    let db_ptr: *mut Connection = db;
    let (outcome, _, _) = run_with_pool(
        &REPLAY_POOL,
        None,
        &bundle,
        &module,
        code,
        input_json,
        false,
        fuel_limit,
        mem_limit,
        timeout,
        |req_json| {
            calls += 1;
            if calls > 16 {
                return Err("too many replay reads".into());
            }
            let conn = unsafe { &mut *db_ptr };
            let (kind, sql): (Option<String>, Option<String>) = conn.tuple(
                "SELECT ?1->>'kind', coalesce(?1->>'query', ?1->>'$.arguments.code')",
                [req_json],
            )?;
            if kind.as_deref() != Some("sql_read") {
                return Err("only host('reads', ...) is allowed in replay".into());
            }
            let sql = sql.ok_or("only host('reads', ...) is allowed in replay")?;
            let text = read_fn(conn, &sql)?;
            Ok(deser_json::to_string(&text)?)
        },
    )?;
    let json = outcome.result_json.unwrap_or_else(|| "null".into());
    if calls == 0
        && db.scalar::<bool>(
            "SELECT json_type(?1,'$.operation') IS NOT NULL OR
                 (json_type(?1)='array' AND EXISTS(SELECT 1 FROM json_each(?1)
                    WHERE CASE WHEN type='object' THEN json_type(value,'$.operation') IS NOT NULL END))",
            [&json],
        )?
    {
        return Err("replay cannot dispatch requests".into());
    }
    let output = local::dumps(&json, false, false)?;
    if output.chars().count() > max_chars {
        return Err("replay output too large".into());
    }
    Ok(output)
}
