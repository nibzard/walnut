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
    sync::{LazyLock, Mutex},
    time::{Duration, UNIX_EPOCH},
};
use wasmtime::{Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::cli::{InputFile, OutputFile};
use wasmtime_wasi::p1::{self, WasiP1Ctx};
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{FsPerms, I32Exit, WasiCtxBuilder};
use zip::ZipArchive;

const DEFAULT_CPYTHON_URL: &str = "https://github.com/brettcannon/cpython-wasi-build/releases/download/v3.15.2/python-3.15.2-wasi_sdk-33.zip";
const DEFAULT_CPYTHON_FUEL: u64 = 5_000_000_000;
const COMPILEALL_FUEL: u64 = 50_000_000_000;
const DEFAULT_CPYTHON_MEMORY: usize = 134_217_728;
const RPC_MARKER: &str = "\x1eWALNUT_RPC:";
const RESULT_MARKER: &str = "\x1eWALNUT_RESULT:";

const WALNUT_PY: &str = r#"import base64, json, sys
_SEQ = 0
def _call(kind, **kw):
    global _SEQ
    _SEQ += 1
    payload = {"seq": _SEQ, "kind": kind}
    payload.update(kw)
    sys.stdout.write("\x1eWALNUT_RPC:" + json.dumps(payload, separators=(",", ":")) + "\n")
    sys.stdout.flush()
    line = sys.stdin.readline()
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

const RUNNER_PY: &str = r#"import ast, json, math, os, sys
import walnut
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
ns = {"__name__": "__main__", "walnut": walnut, "host": walnut.host, "request": walnut.request, "read": walnut.read}
if os.path.exists("/walnut_prelude/_input.json"):
    with open("/walnut_prelude/_input.json", "r", encoding="utf-8") as _f:
        ns["value"] = json.load(_f)
with open("/walnut_prelude/_code.py", "r", encoding="utf-8") as _f:
    _src = _f.read()
_tree = ast.parse(_src, "walnut.py", "exec")
_val = None
_has_expr = False
if _tree.body and isinstance(_tree.body[-1], ast.Expr):
    _last = _tree.body.pop()
    if _tree.body:
        exec(compile(_tree, "walnut.py", "exec"), ns)
    _val = eval(compile(ast.Expression(_last.value), "walnut.py", "eval"), ns)
    _has_expr = _val is not None
else:
    exec(compile(_tree, "walnut.py", "exec"), ns)
if _has_expr:
    _encoded = json.dumps(_norm(_val), ensure_ascii=False, separators=(",", ":"))
    if len(_encoded.encode("utf-8")) > 256000:
        raise ValueError("Python result exceeds output limits")
    sys.stdout.write("\x1eWALNUT_RESULT:" + _encoded + "\n")
    sys.stdout.flush()
"#;

static CPYTHON_CACHE: LazyLock<Mutex<Option<(String, Module)>>> = LazyLock::new(Default::default);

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

fn os_pipe() -> Result<(File, File)> {
    let mut fds = [0 as libc::c_int; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let r = unsafe { File::from(OwnedFd::from_raw_fd(fds[0])) };
    let w = unsafe { File::from(OwnedFd::from_raw_fd(fds[1])) };
    Ok((r, w))
}

fn run_wasm_pipe(
    bundle: &Path,
    module: &Module,
    code: &str,
    input_json: Option<&str>,
    workspace: &Path,
    rw_workspace: bool,
    fuel_limit: u64,
    mem_limit: usize,
    timeout: Duration,
    mut on_rpc: impl FnMut(&str) -> Result<String>,
) -> Result<(CpythonOutcome, u64)> {
    if code.chars().count() > 32000 {
        return Err("Python code exceeds 32000 characters".into());
    }
    let prelude_dir = tempfile::TempDir::new()?;
    fs::write(prelude_dir.path().join("walnut.py"), WALNUT_PY)?;
    fs::write(prelude_dir.path().join("_run.py"), RUNNER_PY)?;
    fs::write(prelude_dir.path().join("_code.py"), code)?;
    if let Some(input) = input_json {
        fs::write(prelude_dir.path().join("_input.json"), input)?;
    }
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
        ])
        .preopened_dir(bundle.join("lib"), "/lib", FsPerms::ReadOnly)?
        .preopened_dir(prelude_dir.path(), "/walnut_prelude", FsPerms::ReadOnly)?
        .preopened_dir(workspace, "/workspace", ws_perms)?
        .preopened_dir(workspace, ".", ws_perms)?;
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
    configure_deadline(&mut store, timeout);

    let mut user_stdout = String::new();
    let mut result_json: Option<String> = None;
    let mut pipe_error: Option<String> = None;
    let guest_outcome = std::thread::scope(|scope| {
        let handle = scope.spawn(move || -> (wasmtime::Result<()>, u64) {
            let res = (|| -> wasmtime::Result<()> {
                let instance = linker.instantiate(&mut store, module)?;
                let start = instance.get_typed_func::<(), ()>(&mut store, "_start")?;
                start.call(&mut store, ())
            })();
            let left = store.get_fuel().unwrap_or(0);
            drop(store);
            (res, left)
        });

        let mut reader = BufReader::new(host_read);
        let mut writer = Some(host_write);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    if let Some((prefix, rest)) = line.split_once(RPC_MARKER) {
                        if !prefix.is_empty() {
                            user_stdout.push_str(prefix);
                        }
                        if user_stdout.len() > MAX_OUTPUT {
                            pipe_error = Some("Python output exceeds 256000 bytes".into());
                            writer.take();
                            continue;
                        }
                        let req_json = rest.trim();
                        match on_rpc(req_json) {
                            Ok(resp) => {
                                if let Some(w) = writer.as_mut()
                                    && (writeln!(w, "{resp}").is_err() || w.flush().is_err())
                                {
                                    writer.take();
                                }
                            }
                            Err(e) => {
                                let msg = deser_json::to_string(&e.to_string())
                                    .unwrap_or_else(|_| "\"error\"".into());
                                if let Some(w) = writer.as_mut() {
                                    let _ = writeln!(w, "{{\"__walnut_fatal__\":{msg}}}");
                                    let _ = w.flush();
                                }
                                writer.take();
                            }
                        }
                    } else if let Some((prefix, rest)) = line.split_once(RESULT_MARKER) {
                        if !prefix.is_empty() {
                            user_stdout.push_str(prefix);
                        }
                        result_json = Some(rest.trim_end_matches(['\r', '\n']).to_string());
                    } else {
                        user_stdout.push_str(&line);
                        if user_stdout.len() > MAX_OUTPUT {
                            pipe_error = Some("Python output exceeds 256000 bytes".into());
                            writer.take();
                        }
                    }
                }
                Err(e) => {
                    pipe_error = Some(format!("Python pipe read failed: {e}"));
                    writer.take();
                    break;
                }
            }
        }
        drop(writer);
        handle.join().unwrap()
    });

    if let Some(err) = pipe_error {
        return Err(err.into());
    }
    let (call_res, fuel_left) = guest_outcome;
    let stderr_bytes = stderr_pipe.contents();
    let stderr_text = String::from_utf8_lossy(&stderr_bytes).into_owned();
    let exit_code = match call_res {
        Ok(()) => 0,
        Err(err) => match err.downcast_ref::<I32Exit>() {
            Some(I32Exit(code)) => *code,
            None => {
                let msg = if stderr_text.trim().is_empty() {
                    format!("Python trap: {err}")
                } else {
                    format!("Python trap: {err}\n{}", stderr_text.trim())
                };
                return Err(msg.into());
            }
        },
    };
    if exit_code != 0 {
        let detail = if stderr_text.trim().is_empty() {
            user_stdout.trim().to_string()
        } else {
            stderr_text.trim().to_string()
        };
        return Err(format!("Python exited with code {exit_code}: {detail}").into());
    }
    Ok((
        CpythonOutcome {
            stdout: user_stdout.trim().to_string(),
            result_json,
        },
        fuel_left,
    ))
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
    let ws = vfs::WasiWorkspace::materialize(db)?;
    let (outcome, fuel_left) = run_wasm_pipe(
        &bundle,
        &module,
        code,
        None,
        ws.path(),
        true,
        fuel_limit,
        mem_limit,
        Duration::from_secs(30),
        |req_json| Kernel::apply_effect_ref(&kernel, req_json, 0),
    )?;
    let had_effects = kernel.borrow().seq > 0;
    let diff = ws.diff()?;
    if !diff.writes.is_empty() || !diff.deletes.is_empty() {
        let next_seq = kernel.borrow().seq + 1;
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
    let ws = vfs::WasiWorkspace::materialize(db)?;
    let mut calls = 0usize;
    let db_ptr: *mut Connection = db;
    let (outcome, _) = run_wasm_pipe(
        &bundle,
        &module,
        code,
        input_json,
        ws.path(),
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
