use crate::Result;
use crate::store::Query;
use crate::wasm::{MAX_MEMORY, MAX_OUTPUT, configure_deadline, engine, runtime::Kernel, vfs};
use crate::{local, runtime, team};
use rusqlite::{Connection, OptionalExtension};
use std::{
    cell::RefCell,
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    os::unix::fs::PermissionsExt,
    os::unix::net::{UnixListener, UnixStream},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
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
def _mcp(operation, arguments):
    resp = _call("host_call", operation=operation, arguments=arguments)
    if isinstance(resp, dict) and set(resp) == {"error"}:
        raise RuntimeError(resp["error"])
    return resp
def mcp(server, tool, arguments=None):
    return _mcp("mcp_call", {"server": server, "tool": tool, "arguments": arguments or {}})
def mcp_read(server, uri):
    return _mcp("mcp_read", {"server": server, "uri": uri})
"#;

const WORKER_PY: &str = r#"import ast, io, json, linecache, math, os, sys, traceback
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
    _ns = {"__name__": "__main__", "walnut": walnut, "host": walnut.host, "request": walnut.request, "read": walnut.read, "mcp": walnut.mcp, "mcp_read": walnut.mcp_read}
    if _inp is not None:
        _ns["value"] = json.loads(_inp)
    _ok = True
    _encoded = None
    _err_msg = None
    _lazy_lines = set()
    sys.stdin = io.StringIO("")
    sys.stdout = _out
    sys.stderr = _err
    try:
        if os.path.isdir("/workspace/.pylib"):
            _imp = sys.modules.get("importlib")
            if _imp is not None:
                _imp.invalidate_caches()
        if _RW:
            os.chdir("/workspace")
        _tree = ast.parse(_src, "<walnut>", "exec")
        _lazy = {t.id for n in ast.walk(_tree) for t in (*getattr(n, "targets", []), getattr(n, "target", None)) if isinstance(getattr(n, "value", None), ast.Call) and isinstance(n.value.func, ast.Name) and n.value.func.id == "request" and isinstance(t, ast.Name)}
        _lazy_lines = {n.lineno for n in ast.walk(_tree) if isinstance(n, ast.Name) and n.id in _lazy}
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
    except Exception as _fault:
        _ok = False
        _num = getattr(_fault, "lineno", None) if isinstance(_fault, SyntaxError) else None
        if _num is None:
            for _frame, _at in traceback.walk_tb(_fault.__traceback__):
                if _frame.f_code.co_filename == "<walnut>":
                    _num = _at
            _frame = None
        _bad = linecache.getline("<walnut>", _num).strip() if _num else ""
        _err_msg = (f"line {_num}: {_bad[:320]}\n" if _num else "") + type(_fault).__name__ + ": " + str(_fault)[:1000]
        if not isinstance(_fault, SyntaxError) and ("request(" in _bad or _num in _lazy_lines):
            _err_msg += "\nrequest() returns a descriptor. Make it the final expression, or use host()."
        if isinstance(_fault, ModuleNotFoundError) and _fault.name == "_sqlite3":
            _err_msg += "\nThe Python runtime has no sqlite3 module. Read the workspace with host('reads', {'code': SQL}), or change it with host('sql', {'code': SQL})."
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
    let mut response = crate::tls::download(120)?
        .get(dl_url)
        .call()
        .map_err(|e| format!("CPython WASI download failed: {e}"))?;
    if response.status() != 200 {
        return Err(format!(
            "CPython WASI download failed: HTTP {} from {dl_url}",
            response.status()
        )
        .into());
    }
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
            _ => return Err(INSTALL_CPYTHON_USAGE.into()),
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

pub fn install_pkg_cli(db: &mut Connection, args: &[String]) -> Result<()> {
    if args.is_empty() {
        return Err(INSTALL_PKG_USAGE.into());
    }
    let tx = db.immediate()?;
    let mut u = crate::undo::Undo::new(&tx, 0, true)?;
    u.cover(&tx, &["fs_blobs".into(), "fs_entries".into()])?;
    let mut installed = 0usize;
    let mut total_bytes = 0usize;
    for arg in args {
        let file = fs::File::open(arg)?;
        let mut archive = ZipArchive::new(file)?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let rel_s = rel.to_string_lossy().replace('\\', "/");
            if rel_s.split('/').any(|s| {
                s.ends_with(".dist-info") || s.ends_with(".egg-info") || s == "__pycache__"
            }) {
                continue;
            }
            let lower = rel_s.to_ascii_lowercase();
            if [".so", ".pyd", ".dylib", ".dll"]
                .iter()
                .any(|ext| lower.ends_with(ext))
                || lower.contains(".so.")
            {
                return Err(format!(
                    "native extension binary is not permitted in WASI sandbox: {rel_s}"
                )
                .into());
            }
            let mut data = Vec::new();
            let remaining = 32 * 1024 * 1024 - total_bytes;
            entry
                .by_ref()
                .take(remaining as u64 + 1)
                .read_to_end(&mut data)?;
            total_bytes += data.len();
            if data.len() > remaining {
                return Err("pure-Python package install exceeds 32 MiB limit".into());
            }
            let vpath = format!("/.pylib/{rel_s}");
            vfs::write_bytes(&tx, &vpath, &data)?;
            installed += 1;
        }
    }
    u.reset(&tx)?;
    tx.commit()?;
    println!("installed {installed} files ({total_bytes} bytes) under /workspace/.pylib");
    Ok(())
}

use wasmtime_wasi::I32Exit;

#[cfg(target_os = "linux")]
fn os_pipe() -> Result<(File, File)> {
    let mut fds = [0 as libc::c_int; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let r = unsafe { File::from(OwnedFd::from_raw_fd(fds[0])) };
    let w = unsafe { File::from(OwnedFd::from_raw_fd(fds[1])) };
    Ok((r, w))
}

#[cfg(not(target_os = "linux"))]
fn os_pipe() -> Result<(File, File)> {
    let mut fds = [0 as libc::c_int; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    for fd in fds {
        unsafe {
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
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
    cause: Arc<Mutex<Option<&'static str>>>,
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
                ("PYTHONPATH", "/walnut_prelude:/workspace/.pylib"),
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
        let deadline: Arc<Mutex<Option<Instant>>> =
            Arc::new(Mutex::new(Some(Instant::now() + Duration::from_secs(30))));
        let cause: Arc<Mutex<Option<&'static str>>> = Arc::new(Mutex::new(None));
        let fuel_budget = Arc::new(AtomicU64::new(WORKER_BOOT_FUEL));
        let reset_fuel = Arc::new(AtomicBool::new(false));
        let start_fuel = Arc::new(AtomicU64::new(WORKER_BOOT_FUEL));
        let last_spent = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let dl_cb = Arc::clone(&deadline);
        let cause_cb = Arc::clone(&cause);
        let fb_cb = Arc::clone(&fuel_budget);
        let rf_cb = Arc::clone(&reset_fuel);
        let sf_cb = Arc::clone(&start_fuel);
        let ls_cb = Arc::clone(&last_spent);
        let stop_cb = Arc::clone(&stop);
        store.epoch_deadline_callback(move |cx| {
            let stopped = |why: &'static str| {
                *cause_cb.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
                wasmtime::Error::msg(why)
            };
            if stop_cb.load(Ordering::Acquire) {
                return Err(stopped("worker stopped"));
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
                        return Err(stopped("out of fuel"));
                    }
                }
            }
            if cur_dl.is_some() && runtime::interrupted() {
                return Err(stopped("interrupted"));
            }
            if let Some(dl) = cur_dl
                && Instant::now() >= dl
            {
                return Err(stopped("WASM timeout"));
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
            cause,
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
        *self.cause.lock().unwrap_or_else(|e| e.into_inner()) = None;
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
                    let stopped = *self.cause.lock().unwrap_or_else(|e| e.into_inner());
                    let detail = match stopped {
                        Some("WASM timeout") => format!(
                            "Python stopped at the time limit of {} seconds. SQL changes before the stop stay. Split the work into smaller calls",
                            timeout.as_secs_f64()
                        ),
                        Some("out of fuel") => format!(
                            "Python stopped at the fuel limit of {fuel_limit} units. SQL changes before the stop stay. Reduce the work, or ask for a higher cpython_fuel"
                        ),
                        Some("interrupted") => "interrupted".into(),
                        Some(_) => "CPython worker stopped".into(),
                        None => match self.handle.take().map(|h| h.join()) {
                            Some(Ok(Ok(()))) => "CPython worker exited".into(),
                            Some(Ok(Err(e))) => match e.downcast_ref::<I32Exit>() {
                                Some(I32Exit(c)) => format!("Python exited with code {c}"),
                                None if stderr_text.trim().is_empty() => {
                                    format!("Python trap: {}", e.root_cause())
                                }
                                None => format!(
                                    "Python trap: {}\n{}",
                                    e.root_cause(),
                                    stderr_text.trim()
                                ),
                            },
                            _ => "CPython worker crashed".into(),
                        },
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
                        let saved_left = {
                            let mut guard = self.deadline.lock().unwrap_or_else(|e| e.into_inner());
                            guard
                                .take()
                                .map(|d| d.saturating_duration_since(Instant::now()))
                        };
                        let rpc_res = on_rpc(req_json);
                        if let Some(left) = saved_left {
                            *self.deadline.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some(Instant::now() + left);
                        }
                        match rpc_res {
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

fn run_with_pool_local(
    pool: &Mutex<Option<WarmWorker>>,
    db: Option<&Connection>,
    bundle: &Path,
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
    let module = load_cpython_module(bundle)?;
    let mut worker = take_worker(pool, bundle, &module, mem_limit, rw_workspace)?;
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
                Some(vfs::diff_dir(
                    worker.workspace.path(),
                    init_files,
                    init_dirs,
                )?)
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

#[derive(deser::Deserialize)]
struct DaemonReq {
    op: String,
    bundle: Option<String>,
    mem_limit: Option<usize>,
    rw: Option<bool>,
    has_files: Option<bool>,
    code: Option<String>,
    input: Option<String>,
    fuel_limit: Option<u64>,
    timeout_ms: Option<u64>,
}

#[derive(deser::Deserialize)]
struct DaemonMsg {
    ws: Option<String>,
    rpc: Option<String>,
    resp: Option<String>,
    fatal: Option<String>,
    done: Option<bool>,
    ok: Option<bool>,
    stdout: Option<String>,
    result: Option<String>,
    error: Option<String>,
    fuel_used: Option<u64>,
}

fn daemon_sock_path() -> Result<PathBuf> {
    if let Ok(val) = env::var("WALNUT_CPYTHON_SOCK")
        && !val.trim().is_empty()
    {
        return Ok(PathBuf::from(val.trim()));
    }
    let dir = cache_dir()?;
    Ok(dir.join(format!("cpython-daemon-{}.sock", unsafe {
        libc::geteuid()
    })))
}

#[cfg(target_os = "linux")]
fn peer_uid_ok(stream: &UnixStream) -> bool {
    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut cred as *mut libc::ucred as *mut libc::c_void,
            &mut len,
        )
    };
    rc == 0 && cred.uid == unsafe { libc::geteuid() }
}

#[cfg(not(target_os = "linux"))]
fn peer_uid_ok(stream: &UnixStream) -> bool {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    let rc = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    rc == 0 && uid == unsafe { libc::geteuid() }
}

fn daemon_ping(sock: &Path) -> bool {
    let Ok(mut stream) = UnixStream::connect(sock) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    if stream.write_all(b"{\"op\":\"ping\"}\n").is_err() || stream.flush().is_err() {
        return false;
    }
    let mut r = BufReader::new(stream);
    let mut line = String::new();
    r.read_line(&mut line).is_ok()
        && deser_json::from_str::<DaemonMsg>(line.trim()).is_ok_and(|m| m.ok == Some(true))
}

fn spawn_daemon_detached(sock: &Path) -> Result<()> {
    let exe = env::current_exe()?;
    if let Some(parent) = sock.parent() {
        fs::create_dir_all(parent)?;
        let _ = fs::set_permissions(parent, PermissionsExt::from_mode(0o700));
    }
    let mut cmd = Command::new(exe);
    cmd.args(["wasm", "daemon", "serve"])
        .env("WALNUT_DB", crate::store::location()?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let _ = cmd.spawn()?;
    for _ in 0..50 {
        if daemon_ping(sock) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err("CPython daemon did not become ready".into())
}

fn daemon_enabled(conn: Option<&Connection>, sock: &Path) -> bool {
    if let Ok(val) = env::var("WALNUT_CPYTHON_DAEMON") {
        let v = val.trim();
        if v == "0" {
            return false;
        }
        if v == "1" {
            return true;
        }
    }
    let cfg_val = conn
        .and_then(|db| team::cfg(db, "cpython_daemon", 0).ok())
        .unwrap_or(0);
    if cfg_val != 0 {
        return true;
    }
    sock.exists()
}

fn try_run_via_daemon(
    db: Option<&Connection>,
    bundle: &Path,
    code: &str,
    input_json: Option<&str>,
    rw_workspace: bool,
    fuel_limit: u64,
    mem_limit: usize,
    timeout: Duration,
    mut on_rpc: impl FnMut(&str) -> Result<String>,
) -> Option<Result<(CpythonOutcome, Option<vfs::VfsDiff>, u64)>> {
    let Ok(sock) = daemon_sock_path() else {
        return None;
    };
    if !daemon_enabled(db, &sock) {
        return None;
    }
    let auto_start = env::var("WALNUT_CPYTHON_DAEMON").ok().as_deref() == Some("1")
        || db
            .and_then(|c| team::cfg(c, "cpython_daemon", 0).ok())
            .unwrap_or(0)
            != 0;
    let mut stream = match UnixStream::connect(&sock) {
        Ok(s) => s,
        Err(_) if auto_start => {
            if spawn_daemon_detached(&sock).is_err() {
                return None;
            }
            UnixStream::connect(&sock).ok()?
        }
        Err(_) => return None,
    };
    let _ = stream.set_read_timeout(Some(timeout + Duration::from_secs(120)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let has_files = db.is_some();
    let req_line = {
        let Ok(b) = deser_json::to_string(&bundle.to_string_lossy().into_owned()) else {
            return None;
        };
        let Ok(c) = deser_json::to_string(code) else {
            return None;
        };
        let inp = match input_json {
            Some(s) => deser_json::to_string(s).ok()?,
            None => "null".into(),
        };
        format!(
            "{{\"op\":\"run\",\"bundle\":{b},\"mem_limit\":{mem_limit},\"rw\":{rw_workspace},\"has_files\":{has_files},\"code\":{c},\"input\":{inp},\"fuel_limit\":{fuel_limit},\"timeout_ms\":{}}}\n",
            timeout.as_millis() as u64
        )
    };
    if stream.write_all(req_line.as_bytes()).is_err() || stream.flush().is_err() {
        return None;
    }
    let mut writer = match stream.try_clone() {
        Ok(w) => w,
        Err(_) => return None,
    };
    let mut reader = BufReader::new(stream);
    let mut ws_path: Option<PathBuf> = None;
    let mut snap = None;
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return None,
            Ok(_) => {
                let Ok(msg) = deser_json::from_str::<DaemonMsg>(line.trim()) else {
                    return Some(Err("invalid daemon message".into()));
                };
                if let Some(ws) = msg.ws {
                    let wp = PathBuf::from(&ws);
                    if let Some(conn) = db {
                        match vfs::populate_dir(conn, &wp) {
                            Ok(s) => snap = Some(s),
                            Err(e) => {
                                let _ = writer.write_all(b"{\"ack\":true}\n");
                                let _ = writer.flush();
                                return Some(Err(e));
                            }
                        }
                    }
                    ws_path = Some(wp);
                    if writer.write_all(b"{\"ready\":true}\n").is_err() || writer.flush().is_err() {
                        return Some(Err("daemon ready write failed".into()));
                    }
                } else if let Some(req_json) = msg.rpc {
                    let reply = match on_rpc(&req_json) {
                        Ok(r) => {
                            let enc = deser_json::to_string(&r).unwrap_or_else(|_| "\"\"".into());
                            format!("{{\"resp\":{enc}}}\n")
                        }
                        Err(e) => {
                            let enc = deser_json::to_string(&e.to_string())
                                .unwrap_or_else(|_| "\"error\"".into());
                            format!("{{\"fatal\":{enc}}}\n")
                        }
                    };
                    if writer.write_all(reply.as_bytes()).is_err() || writer.flush().is_err() {
                        return Some(Err("daemon RPC reply failed".into()));
                    }
                } else if msg.done == Some(true) {
                    if !msg.ok.unwrap_or(false) {
                        if has_files {
                            let _ = writer.write_all(b"{\"ack\":true}\n");
                            let _ = writer.flush();
                        }
                        return Some(Err(msg
                            .error
                            .unwrap_or_else(|| "CPython daemon failed".into())
                            .into()));
                    }
                    let diff = if let (Some(wp), Some((init_files, init_dirs))) =
                        (ws_path.as_ref(), snap.as_ref())
                    {
                        Some(vfs::diff_dir(wp, init_files, init_dirs))
                    } else {
                        None
                    };
                    if has_files {
                        let _ = writer.write_all(b"{\"ack\":true}\n");
                        let _ = writer.flush();
                    }
                    let diff = match diff {
                        Some(Ok(d)) => Some(d),
                        Some(Err(e)) => return Some(Err(e)),
                        None => None,
                    };
                    return Some(Ok((
                        CpythonOutcome {
                            stdout: msg.stdout.unwrap_or_default(),
                            result_json: msg.result,
                        },
                        diff,
                        msg.fuel_used.unwrap_or(0),
                    )));
                }
            }
            Err(e) => return Some(Err(format!("daemon read failed: {e}").into())),
        }
    }
}

fn handle_daemon_client(stream: UnixStream) -> bool {
    if !peer_uid_ok(&stream) {
        return true;
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let Ok(mut writer) = stream.try_clone() else {
        return true;
    };
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return true;
    }
    let Ok(req) = deser_json::from_str::<DaemonReq>(line.trim()) else {
        let _ = writer.write_all(b"{\"done\":true,\"ok\":false,\"error\":\"invalid request\"}\n");
        return true;
    };
    match req.op.as_str() {
        "ping" => {
            let _ = writer.write_all(b"{\"ok\":true}\n");
            let _ = writer.flush();
            true
        }
        "stop" => {
            let _ = writer.write_all(b"{\"ok\":true}\n");
            let _ = writer.flush();
            false
        }
        "run" => {
            let Some(bundle_s) = req.bundle else {
                let _ = writer
                    .write_all(b"{\"done\":true,\"ok\":false,\"error\":\"missing bundle\"}\n");
                return true;
            };
            let bundle = PathBuf::from(bundle_s);
            let module = match load_cpython_module(&bundle) {
                Ok(m) => m,
                Err(e) => {
                    let msg = deser_json::to_string(&e.to_string())
                        .unwrap_or_else(|_| "\"load error\"".into());
                    let _ = writeln!(writer, "{{\"done\":true,\"ok\":false,\"error\":{msg}}}");
                    let _ = writer.flush();
                    return true;
                }
            };
            let rw = req.rw.unwrap_or(false);
            let pool = if rw { &WORKSPACE_POOL } else { &REPLAY_POOL };
            let mem_limit = req
                .mem_limit
                .unwrap_or(DEFAULT_CPYTHON_MEMORY)
                .clamp(16 << 20, MAX_MEMORY);
            let mut worker = match take_worker(pool, &bundle, &module, mem_limit, rw) {
                Ok(w) => w,
                Err(e) => {
                    let msg = deser_json::to_string(&e.to_string())
                        .unwrap_or_else(|_| "\"spawn error\"".into());
                    let _ = writeln!(writer, "{{\"done\":true,\"ok\":false,\"error\":{msg}}}");
                    let _ = writer.flush();
                    return true;
                }
            };
            let _ = vfs::clear_dir(worker.workspace.path());
            let has_files = req.has_files.unwrap_or(false);
            if has_files {
                let ws_s =
                    deser_json::to_string(&worker.workspace.path().to_string_lossy().into_owned())
                        .unwrap_or_else(|_| "\"\"".into());
                if writeln!(writer, "{{\"ws\":{ws_s}}}").is_err() || writer.flush().is_err() {
                    let _ = vfs::clear_dir(worker.workspace.path());
                    return_worker(pool, worker);
                    return true;
                }
                let mut rline = String::new();
                if reader.read_line(&mut rline).unwrap_or(0) == 0 {
                    let _ = vfs::clear_dir(worker.workspace.path());
                    return_worker(pool, worker);
                    return true;
                }
            }
            let code = req.code.unwrap_or_default();
            let fuel_limit = req.fuel_limit.unwrap_or(DEFAULT_CPYTHON_FUEL).max(100_000);
            let timeout =
                Duration::from_millis(req.timeout_ms.unwrap_or(30_000).clamp(100, 120_000));
            let res = worker.run_job(
                &code,
                req.input.as_deref(),
                fuel_limit,
                timeout,
                |rpc_json| {
                    let enc = deser_json::to_string(rpc_json)?;
                    writeln!(writer, "{{\"rpc\":{enc}}}")?;
                    writer.flush()?;
                    let mut rline = String::new();
                    let _ = reader.get_ref().set_read_timeout(None);
                    let read_res = reader.read_line(&mut rline);
                    let _ = reader
                        .get_ref()
                        .set_read_timeout(Some(Duration::from_secs(60)));
                    if read_res? == 0 {
                        return Err("daemon client closed during RPC".into());
                    }
                    let reply: DaemonMsg = deser_json::from_str(rline.trim())?;
                    if let Some(fatal) = reply.fatal {
                        return Err(fatal.into());
                    }
                    Ok(reply.resp.unwrap_or_else(|| "null".into()))
                },
            );
            match res {
                Ok(outcome) => {
                    let fuel_used = worker.last_spent.load(Ordering::Acquire);
                    let so =
                        deser_json::to_string(&outcome.stdout).unwrap_or_else(|_| "\"\"".into());
                    let rj = match outcome.result_json {
                        Some(s) => deser_json::to_string(&s).unwrap_or_else(|_| "null".into()),
                        None => "null".into(),
                    };
                    let _ = writeln!(
                        writer,
                        "{{\"done\":true,\"ok\":true,\"stdout\":{so},\"result\":{rj},\"fuel_used\":{fuel_used}}}"
                    );
                    let _ = writer.flush();
                    if has_files {
                        let mut ack = String::new();
                        let _ = reader.read_line(&mut ack);
                    }
                    let _ = vfs::clear_dir(worker.workspace.path());
                    return_worker(pool, worker);
                }
                Err((err_msg, reusable)) => {
                    let err_s =
                        deser_json::to_string(&err_msg).unwrap_or_else(|_| "\"error\"".into());
                    let _ = writeln!(writer, "{{\"done\":true,\"ok\":false,\"error\":{err_s}}}");
                    let _ = writer.flush();
                    if has_files {
                        let mut ack = String::new();
                        let _ = reader.read_line(&mut ack);
                    }
                    if reusable {
                        let _ = vfs::clear_dir(worker.workspace.path());
                        return_worker(pool, worker);
                    }
                }
            }
            true
        }
        _ => true,
    }
}

fn serve_daemon(db: &Connection) -> Result<()> {
    let sock = daemon_sock_path()?;
    if sock.exists() {
        if daemon_ping(&sock) {
            return Ok(());
        }
        let _ = fs::remove_file(&sock);
    }
    if let Some(parent) = sock.parent() {
        fs::create_dir_all(parent)?;
        let _ = fs::set_permissions(parent, PermissionsExt::from_mode(0o700));
    }
    if let Some(bundle) = find_bundle(db)?
        && let Ok(module) = load_cpython_module(&bundle)
    {
        let mem = (team::cfg(db, "cpython_memory", DEFAULT_CPYTHON_MEMORY as i64)? as usize)
            .clamp(16 << 20, MAX_MEMORY);
        if let Ok(w) = WarmWorker::spawn(&bundle, &module, mem, true) {
            return_worker(&WORKSPACE_POOL, w);
        }
    }
    let listener = UnixListener::bind(&sock)?;
    let _ = fs::set_permissions(&sock, PermissionsExt::from_mode(0o600));
    listener.set_nonblocking(true)?;
    let idle_secs = env::var("WALNUT_CPYTHON_DAEMON_IDLE")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(120)
        .clamp(5, 86400);
    let idle_dur = Duration::from_secs(idle_secs);
    let mut last_active = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                if !handle_daemon_client(stream) {
                    break;
                }
                last_active = Instant::now();
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if runtime::interrupted() || last_active.elapsed() >= idle_dur {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => break,
        }
    }
    let _ = fs::remove_file(&sock);
    Ok(())
}

pub fn daemon_cli(db: &Connection, args: &[String]) -> Result<()> {
    let sock = daemon_sock_path()?;
    match args.first().map(String::as_str) {
        Some("start") => {
            if !daemon_ping(&sock) {
                spawn_daemon_detached(&sock)?;
            }
            println!("cpython-daemon running at {}", sock.display());
        }
        Some("stop") => {
            if let Ok(mut s) = UnixStream::connect(&sock) {
                let _ = s.write_all(b"{\"op\":\"stop\"}\n");
                let _ = s.flush();
                for _ in 0..30 {
                    if !sock.exists() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            let _ = fs::remove_file(&sock);
            println!("cpython-daemon stopped");
        }
        Some("status") => {
            if daemon_ping(&sock) {
                println!("cpython-daemon running at {}", sock.display());
            } else {
                println!("cpython-daemon stopped ({})", sock.display());
            }
        }
        Some("serve") => serve_daemon(db)?,
        _ => return Err(DAEMON_USAGE.into()),
    }
    Ok(())
}

pub const DAEMON_USAGE: &str = "usage: walnut wasm daemon <start|stop|status>";
pub const INSTALL_CPYTHON_USAGE: &str =
    "usage: walnut wasm install-cpython [--path DIR_OR_ZIP | --url URL]";
pub const INSTALL_PKG_USAGE: &str = "usage: walnut wasm install-pkg <wheel_or_zip> ...";

fn run_with_pool(
    pool: &Mutex<Option<WarmWorker>>,
    db: Option<&Connection>,
    bundle: &Path,
    code: &str,
    input_json: Option<&str>,
    rw_workspace: bool,
    fuel_limit: u64,
    mem_limit: usize,
    timeout: Duration,
    mut on_rpc: impl FnMut(&str) -> Result<String>,
) -> Result<(CpythonOutcome, Option<vfs::VfsDiff>, u64)> {
    if code.chars().count() > 32000 {
        return Err("Python code exceeds 32000 characters".into());
    }
    if let Some(res) = try_run_via_daemon(
        db,
        bundle,
        code,
        input_json,
        rw_workspace,
        fuel_limit,
        mem_limit,
        timeout,
        &mut on_rpc,
    ) {
        return res;
    }
    run_with_pool_local(
        pool,
        db,
        bundle,
        code,
        input_json,
        rw_workspace,
        fuel_limit,
        mem_limit,
        timeout,
        on_rpc,
    )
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
    let fuel_limit =
        team::cfg(db, "cpython_fuel", DEFAULT_CPYTHON_FUEL as i64)?.max(100_000) as u64;
    let mem_limit = (team::cfg(db, "cpython_memory", DEFAULT_CPYTHON_MEMORY as i64)? as usize)
        .clamp(16 << 20, MAX_MEMORY);
    if runtime::interrupted() {
        return Err("interrupted".into());
    }
    let kernel = RefCell::new(Kernel::new(
        db, session, turn, owner, call_id, false, fuel_limit,
    )?);
    let db_conn: &Connection = unsafe { &*kernel.borrow().db_ptr() };
    let (outcome, diff, fuel_used) = run_with_pool(
        &WORKSPACE_POOL,
        Some(db_conn),
        &bundle,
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
        vfs::commit_diff(&tx, turn, call_id, next_seq, &diff, fuel_used as i64)?;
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
    let fuel_limit =
        team::cfg(db, "cpython_fuel", DEFAULT_CPYTHON_FUEL as i64)?.max(100_000) as u64;
    let mem_limit = (team::cfg(db, "cpython_memory", DEFAULT_CPYTHON_MEMORY as i64)? as usize)
        .clamp(16 << 20, MAX_MEMORY);
    let kernel = RefCell::new(Kernel::new(
        db, session, turn, "replay", call_id, true, fuel_limit,
    )?);
    let db_conn: &Connection = unsafe { &*kernel.borrow().db_ptr() };
    let (outcome, _, _) = run_with_pool(
        &WORKSPACE_POOL,
        Some(db_conn),
        &bundle,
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
    mut effect: impl FnMut(&mut Connection, &str) -> Result<String>,
) -> Result<String> {
    let bundle = find_bundle(db)?.ok_or("CPython-WASI is not installed for Python replay")?;
    let fuel_limit =
        team::cfg(db, "cpython_fuel", DEFAULT_CPYTHON_FUEL as i64)?.max(100_000) as u64;
    let mem_limit = (team::cfg(db, "cpython_memory", DEFAULT_CPYTHON_MEMORY as i64)? as usize)
        .clamp(16 << 20, MAX_MEMORY);
    let mut calls = 0usize;
    let db_ptr: *mut Connection = db;
    let (outcome, _, _) = run_with_pool(
        &REPLAY_POOL,
        None,
        &bundle,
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
            effect(conn, req_json)
        },
    )?;
    let json = outcome.result_json.unwrap_or_else(|| "null".into());
    if calls == 0
        && db.scalar::<bool>(
            "SELECT coalesce(json_type(?1,'$.operation') IS NOT NULL OR
                 (json_type(?1)='array' AND EXISTS(SELECT 1 FROM json_each(?1)
                    WHERE CASE WHEN type='object' THEN json_type(value,'$.operation') IS NOT NULL ELSE 0 END)), 0)",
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
