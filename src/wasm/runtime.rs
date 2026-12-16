use crate::Result;
use crate::sandbox::{self, Policy};
use crate::store::Query;
use crate::wasm::{
    DEFAULT_FUEL, DEFAULT_MEMORY, MAX_MEMORY, MAX_OUTPUT, compile_module, compile_wat_or_wasm,
    configure_deadline, engine, lookup_registry, vfs,
};
use crate::{local, runtime, tools, undo, wasm_policy};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};
use wasmtime::{Caller, Extern, Instance, Linker, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::p1::{self, WasiP1Ctx};
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{FsPerms, WasiCtxBuilder};

const MAX_EFFECTS: i64 = 64;

#[derive(Clone)]
pub(crate) struct LoggedEffect {
    pub(crate) kind: String,
    pub(crate) request_hash: String,
    pub(crate) response: Option<String>,
}

pub(crate) struct Kernel {
    db: *mut Connection,
    session: String,
    turn: i64,
    owner: String,
    call_id: String,
    grants: BTreeSet<String>,
    replay_only: bool,
    reads_only: bool,
    pub(crate) seq: i64,
    clock_base_ms: i64,
    rng_seed: String,
    rng_counter: u64,
    fuel_budget: u64,
    pub(crate) logged: BTreeMap<i64, LoggedEffect>,
}

struct HostState {
    limits: StoreLimits,
    wasi: WasiP1Ctx,
    kernel: RefCell<Kernel>,
}

unsafe impl Send for HostState {}

fn json_str(db: &Connection, json: &str, path: &str) -> Result<Option<String>> {
    Ok(crate::store::json_text(db, json, path)?)
}

fn hash_request(kind: &str, req: &str) -> String {
    crate::sha256(format!("{kind}\0{req}"))
}

fn next_rand(seed: &str, counter: u64) -> u64 {
    let bytes = crate::wasm::sha256_bytes(format!("{seed}\0{counter}").as_bytes());
    u64::from_le_bytes(bytes[0..8].try_into().unwrap())
}

fn is_destructive_sql(sql: &str) -> bool {
    let upper = sql.to_ascii_uppercase();
    ["DELETE", "DROP", "ALTER", "TRUNCATE", "REPLACE"]
        .iter()
        .any(|kw| upper.contains(kw))
}

impl Kernel {
    pub(crate) fn new(
        db: &mut Connection,
        session: &str,
        turn: i64,
        owner: &str,
        call_id: &str,
        replay_only: bool,
        fuel_budget: u64,
    ) -> Result<Self> {
        let grants = if replay_only {
            BTreeSet::new()
        } else {
            local::grants(db, session, turn)?
        };
        let clock_base_ms: i64 = db
            .scalar::<Option<f64>>("SELECT at FROM _log WHERE id=?", [turn])
            .optional()?
            .flatten()
            .map(|s| (s * 1000.0) as i64)
            .unwrap_or(0);
        let mut logged = BTreeMap::new();
        let rows = db.tuples::<(i64, String, String, Option<String>)>(
            "SELECT seq,kind,request_hash,response FROM _wasm_effects WHERE turn=? AND call_id=? ORDER BY seq",
            params![turn, call_id],
        )?;
        for (seq, kind, request_hash, response) in rows {
            logged.insert(
                seq,
                LoggedEffect {
                    kind,
                    request_hash,
                    response,
                },
            );
        }
        Ok(Self {
            db,
            session: session.to_string(),
            turn,
            owner: owner.to_string(),
            call_id: call_id.to_string(),
            grants,
            replay_only,
            reads_only: false,
            seq: 0,
            clock_base_ms,
            rng_seed: crate::sha256(format!("{session}\0{turn}\0{call_id}")),
            rng_counter: 0,
            fuel_budget,
            logged,
        })
    }

    pub(crate) fn db_ptr(&self) -> *mut Connection {
        self.db
    }

    pub(crate) fn apply_effect_ref(
        cell: &RefCell<Self>,
        req_json: &str,
        fuel_left: u64,
    ) -> Result<String> {
        let mut k = cell.borrow_mut();
        k.seq += 1;
        let seq = k.seq;
        if seq > MAX_EFFECTS {
            return Err("exceeded 64 host effects per WASM call".into());
        }
        let fuel_used = k.fuel_budget.saturating_sub(fuel_left) as i64;
        let db = unsafe { &mut *k.db };
        let (kind, args): (String, String) = db
            .tuple(
                "SELECT coalesce(?1->>'kind', ?1->>'operation'), coalesce(?1->'arguments', ?1)",
                [req_json],
            )
            .map_err(|_| "effect request must be valid JSON with kind or operation")?;
        let req_hash = hash_request(&kind, req_json);
        if let Some(prev) = k.logged.get(&seq) {
            if prev.kind != kind || prev.request_hash != req_hash {
                return Err(
                    format!("nondeterministic wasm replay mismatch at seq {seq} ({kind})").into(),
                );
            }
            if let Some(resp) = &prev.response {
                return Ok(resp.clone());
            }
        }
        if k.replay_only {
            return Err(
                format!("missing logged effect #{seq} ({kind}) during offline replay").into(),
            );
        }
        let replay = k.replay_only;
        let reads_only = k.reads_only;
        let grants = k.grants.clone();
        let session = k.session.clone();
        let turn = k.turn;
        let owner = k.owner.clone();
        let call_id = k.call_id.clone();
        let result: Result<(bool, String)> = match kind.as_str() {
            "clock_now" => {
                let ts = k.clock_base_ms + seq;
                let resp = format!("{{\"unix_ms\":{ts}}}");
                let tx = runtime::owned(db, &session, &owner)?;
                tx.execute(
                    "INSERT OR IGNORE INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,?,1,?)",
                    params![turn, call_id, seq, kind, req_hash, req_json, resp, fuel_used],
                )?;
                tx.commit()?;
                Ok((true, resp))
            }
            "rand_u64" => {
                k.rng_counter += 1;
                let val = next_rand(&k.rng_seed, k.rng_counter);
                let resp = format!("{{\"value\":{val}}}");
                let tx = runtime::owned(db, &session, &owner)?;
                tx.execute(
                    "INSERT OR IGNORE INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,?,1,?)",
                    params![turn, call_id, seq, kind, req_hash, req_json, resp, fuel_used],
                )?;
                tx.commit()?;
                Ok((true, resp))
            }
            "sql_read" | "sql_exec" => {
                let is_write = kind == "sql_exec";
                let sql = json_str(db, &args, "$.query")?
                    .or(json_str(db, &args, "$.code")?)
                    .ok_or("missing query or code")?;
                if is_write
                    && !wasm_policy::may_sql_write(
                        replay,
                        reads_only,
                        is_destructive_sql(&sql),
                        grants.contains("destructive"),
                    )
                {
                    return Err(
                        "SQL write denied by capability policy. Start a new turn with --allow-destructive"
                            .into(),
                    );
                }
                let max_rows = crate::team::cfg(db, "max_rows", 50)?.clamp(1, 1000) as usize;
                let max_chars = crate::team::cfg(db, "max_chars", 8000)?.clamp(100, 64000) as usize;
                let policy = Policy {
                    replay,
                    destructive: is_write && grants.contains("destructive"),
                    delivery: is_write && grants.contains("delivery"),
                    reads: !is_write,
                    max_rows,
                    max_chars,
                    timeout: sandbox::sql_timeout(db)?,
                };
                db.execute_batch("BEGIN IMMEDIATE")?;
                runtime::renew(db, &session, &owner)?;
                db.execute_batch("SAVEPOINT wasm_effect")?;
                let out = sandbox::run(db, turn, &sql, policy, None);
                let (ok, resp) = match out {
                    Ok(text) => {
                        db.execute_batch("RELEASE wasm_effect")?;
                        (true, deser_json::to_string(&text)?)
                    }
                    Err(e) => {
                        if db.is_autocommit() {
                            db.execute_batch("BEGIN IMMEDIATE")?;
                            runtime::renew(db, &session, &owner)?;
                        } else {
                            db.execute_batch("ROLLBACK TO wasm_effect; RELEASE wasm_effect")?;
                        }
                        (
                            false,
                            db.scalar::<String>("SELECT json_object('error',?)", [e.to_string()])?,
                        )
                    }
                };
                undo::clear(db)?;
                db.execute(
                    "INSERT INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,?,?,?)",
                    params![turn, call_id, seq, kind, req_hash, req_json, resp, ok as i64, fuel_used],
                )?;
                db.execute_batch("COMMIT")?;
                Ok((ok, resp))
            }
            "fs_read" | "fs_write" | "fs_list" | "fs_delete" => {
                let is_write = matches!(kind.as_str(), "fs_write" | "fs_delete");
                if is_write && !wasm_policy::may_fs_write(replay, reads_only) {
                    return Err("FS write denied by capability policy".into());
                }
                let tx = runtime::owned(db, &session, &owner)?;
                let mut u = if is_write {
                    let mut u = undo::Undo::new(&tx, turn, grants.contains("destructive"))?;
                    u.cover(&tx, &["fs_blobs".into(), "fs_entries".into()])?;
                    Some(u)
                } else {
                    None
                };
                tx.execute_batch("SAVEPOINT wasm_fs")?;
                let out = match kind.as_str() {
                    "fs_read" => {
                        let path = json_str(&tx, &args, "$.path")?.ok_or("missing path")?;
                        crate::wasm::vfs::read_text(&tx, &path)
                            .and_then(|s| Ok(deser_json::to_string(&s)?))
                    }
                    "fs_list" => {
                        let path = json_str(&tx, &args, "$.path")?.unwrap_or_else(|| "/".into());
                        crate::wasm::vfs::list_json(&tx, &path)
                    }
                    "fs_write" => {
                        let path = json_str(&tx, &args, "$.path")?.ok_or("missing path")?;
                        let content =
                            json_str(&tx, &args, "$.content")?.ok_or("missing content")?;
                        crate::wasm::vfs::write_bytes(&tx, &path, content.as_bytes())
                            .map(|n| format!("{{\"bytes\":{n}}}"))
                    }
                    "fs_delete" => {
                        let path = json_str(&tx, &args, "$.path")?.ok_or("missing path")?;
                        let recursive: bool =
                            tx.scalar("SELECT coalesce(?->>'recursive',0)", [&args])?;
                        crate::wasm::vfs::delete_path(&tx, &path, recursive)
                            .map(|n| format!("{{\"deleted\":{n}}}"))
                    }
                    _ => unreachable!(),
                };
                let (ok, resp) = match out {
                    Ok(json) => {
                        tx.execute_batch("RELEASE wasm_fs")?;
                        (true, json)
                    }
                    Err(e) => {
                        tx.execute_batch("ROLLBACK TO wasm_fs; RELEASE wasm_fs")?;
                        (
                            false,
                            tx.scalar::<String>("SELECT json_object('error',?)", [e.to_string()])?,
                        )
                    }
                };
                if let Some(u) = u.as_mut() {
                    u.reset(&tx)?;
                }
                tx.execute(
                    "INSERT INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,?,?,?)",
                    params![turn, call_id, seq, kind, req_hash, req_json, resp, ok as i64, fuel_used],
                )?;
                tx.commit()?;
                Ok((ok, resp))
            }
            "outbox_emit" => {
                if !wasm_policy::may_outbox(replay, grants.contains("delivery")) {
                    return Err("outbox emit requires --allow-delivery".into());
                }
                if crate::wasm::branch::is_branch(db) {
                    return Err("a branch cannot queue deliveries; queue them in the main workspace after the merge".into());
                }
                let out_kind = json_str(db, &args, "$.outbox_kind")?
                    .or_else(|| json_str(db, req_json, "$.arguments.kind").ok().flatten())
                    .unwrap_or_else(|| "webhook".into());
                let payload: String = db.scalar("SELECT coalesce(?->'payload','null')", [&args])?;
                let key = json_str(db, &args, "$.key")?
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("walnut-wasm-{turn}-{call_id}-{seq}"));
                let tx = runtime::owned(db, &session, &owner)?;
                let mut u = undo::Undo::new(&tx, turn, false)?;
                u.cover(&tx, &["outbox".into()])?;
                tx.execute(
                    "INSERT INTO outbox(kind,payload,key) VALUES(?,json(?),?)",
                    params![out_kind, payload, key],
                )?;
                let id = tx.last_insert_rowid();
                let resp = format!("{{\"id\":{id},\"key\":{}}}", deser_json::to_string(&key)?);
                u.reset(&tx)?;
                tx.execute(
                    "INSERT INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,?,1,?)",
                    params![turn, call_id, seq, kind, req_hash, req_json, resp, fuel_used],
                )?;
                tx.commit()?;
                Ok((true, resp))
            }
            "luna_judge" | "host_call" => {
                let token = format!("wasm-{turn}-{call_id}-{seq}");
                let (op, op_args): (Option<String>, String) = db.tuple(
                    "SELECT CASE WHEN json_type(?1,'$.operation')='text' THEN ?1->>'operation' ELSE coalesce(?2->>'operation',?2->>'op') END,
                     CASE WHEN json_type(?1,'$.operation')='text' THEN coalesce(?1->'arguments','{}') ELSE coalesce(?2->'arguments','{}') END",
                    [req_json, args.as_str()],
                )?;
                if kind == "host_call" {
                    let declined = local::with(|a| a.declined);
                    if op.as_deref().is_some_and(|op| op.starts_with("mcp_")) {
                        if replay {
                            return Err("MCP calls do not run during replay".into());
                        }
                    } else if !wasm_policy::may_host_call(
                        replay,
                        grants.contains("local"),
                        grants.contains("ask"),
                        declined,
                    ) {
                        return Err(if declined {
                            "local access declined for this turn"
                        } else {
                            "host_call denied by capability policy. Start a chat with walnut --allow-local"
                        }
                        .into());
                    }
                }
                let pending_exists = k.logged.contains_key(&seq);
                if !pending_exists {
                    let tx = runtime::owned(db, &session, &owner)?;
                    tx.execute(
                        "INSERT INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,NULL,NULL,?)",
                        params![turn, call_id, seq, kind, req_hash, req_json, fuel_used],
                    )?;
                    tx.commit()?;
                }
                drop(k);
                let mut compilation = None;
                let mut subcall = None;
                let ext = if kind == "luna_judge" {
                    let mode = json_str(db, &args, "$.mode")?.unwrap_or_else(|| "luna".into());
                    let decision = crate::decisions::Call {
                        session: &session,
                        turn,
                        owner: &owner,
                        id: &token,
                        mode: &mode,
                    };
                    decision.run(db, &args)
                } else if op.as_deref() == Some("wasm_compile") {
                    compilation = Some(tools::prepare_compilation(
                        db, &session, turn, &owner, &token, &op_args,
                    ));
                    Ok(String::new())
                } else {
                    let op = op.ok_or("missing host_call operation")?;
                    let recorded: Option<String> = if pending_exists {
                        db.scalar::<Option<String>>(
                            "SELECT body->>'output' FROM _log WHERE session=? AND turn=? AND kind='result' AND body->>'call_id'=? ORDER BY id DESC LIMIT 1",
                            params![session, turn, token],
                        )
                        .optional()?
                        .flatten()
                    } else {
                        None
                    };
                    match recorded {
                        Some(output) if output.starts_with("error:") => Err(output.into()),
                        Some(output) => Ok(output),
                        None => match tools::prepare_subcall(db, &session, &op, &op_args) {
                            Some(prepared) => {
                                subcall = Some(prepared);
                                Ok(String::new())
                            }
                            None => tools::run_subcall(
                                db, &session, turn, &owner, &token, &op, &op_args,
                            ),
                        },
                    }
                };
                let mut tx = runtime::owned(db, &session, &owner)?;
                let ext = if let Some(prepared) = compilation {
                    let point = tx.savepoint()?;
                    let value = prepared.and_then(|candidate| candidate.save(&point));
                    if value.is_ok() {
                        point.commit()?;
                    } else {
                        point.finish()?;
                    }
                    value
                } else if let Some(prepared) = subcall {
                    let point = tx.savepoint()?;
                    let value = prepared.and_then(|prepared| {
                        tools::apply_subcall(&point, &session, turn, prepared)
                    });
                    if value.is_ok() {
                        point.commit()?;
                    } else {
                        point.finish()?;
                    }
                    value
                } else {
                    ext
                };
                let db = &*tx;
                let (ok, resp) = match ext {
                    Ok(out) => {
                        let valid_json: bool = db.scalar("SELECT json_valid(?)", [&out])?;
                        let wrapped = if valid_json {
                            out
                        } else {
                            deser_json::to_string(&out)?
                        };
                        (true, wrapped)
                    }
                    Err(e) => (
                        false,
                        db.scalar::<String>("SELECT json_object('error',?)", [e.to_string()])?,
                    ),
                };
                if tx.execute(
                    "UPDATE _wasm_effects SET response=?, ok=? WHERE turn=? AND call_id=? AND seq=? AND response IS NULL",
                    params![resp, ok as i64, turn, call_id, seq],
                )? != 1
                {
                    return Err("WASM effect log changed concurrently".into());
                }
                tx.commit()?;
                let mut k = cell.borrow_mut();
                k.logged.insert(
                    seq,
                    LoggedEffect {
                        kind,
                        request_hash: req_hash,
                        response: Some(resp.clone()),
                    },
                );
                return Ok(resp);
            }
            "branch_fork" | "branch_diff" | "branch_commit" | "branch_discard" => {
                crate::wasm::branch::handle_effect(db, &session, turn, &owner, &kind, &args)
                    .map(|json| (true, json))
            }
            _ => Err(format!("unknown WASM effect {kind}").into()),
        };
        let (_ok, resp) = result?;
        k.logged.insert(
            seq,
            LoggedEffect {
                kind,
                request_hash: req_hash,
                response: Some(resp.clone()),
            },
        );
        Ok(resp)
    }
}

fn load_module_bytes(db: &Connection, language: &str, code: &str) -> Result<Vec<u8>> {
    let trimmed = code.trim();
    if let Some(name) = trimmed.strip_prefix('@') {
        if let Some(entry) = lookup_registry(db, name)? {
            return Ok(entry.wasm);
        }
        let bytes: Option<Vec<u8>> = db
            .scalar("SELECT wasm FROM _wasm_artifacts WHERE name=?", [name])
            .optional()?;
        return bytes.ok_or_else(|| format!("unknown WASM artifact {name}").into());
    }
    if language == "wasm"
        && !trimmed.starts_with('(')
        && let Some(bytes) = db
            .scalar::<Vec<u8>>("SELECT wasm FROM _wasm_artifacts WHERE name=?", [trimmed])
            .optional()?
    {
        return Ok(bytes);
    }
    compile_wat_or_wasm(code.as_bytes())
}

fn run_guest(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    wasm: &[u8],
    replay_only: bool,
    fuel_limit: u64,
    memory_bytes: usize,
) -> Result<String> {
    let module = compile_module(wasm)?;
    let kernel = Kernel::new(db, session, turn, owner, call_id, replay_only, fuel_limit)?;
    let ws = vfs::WasiWorkspace::materialize(db)?;
    let perms = if replay_only {
        FsPerms::ReadOnly
    } else {
        FsPerms::ReadWrite
    };
    let stdout_pipe = MemoryOutputPipe::new(MAX_OUTPUT);
    let stderr_pipe = MemoryOutputPipe::new(64_000);
    let mut wasi_builder = WasiCtxBuilder::new();
    wasi_builder
        .stdout(stdout_pipe.clone())
        .stderr(stderr_pipe.clone())
        .preopened_dir(ws.path(), "/workspace", perms)?
        .preopened_dir(ws.path(), ".", perms)?;
    let wasi = wasi_builder.build_p1();
    let state = HostState {
        limits: StoreLimitsBuilder::new()
            .memory_size(memory_bytes.clamp(65_536, MAX_MEMORY))
            .table_elements(4096)
            .instances(2)
            .build(),
        wasi,
        kernel: RefCell::new(kernel),
    };
    let mut store = Store::new(engine(), state);
    store.limiter(|s| &mut s.limits);
    store.set_fuel(fuel_limit)?;
    configure_deadline(&mut store, Duration::from_secs(30));

    let mut linker: Linker<HostState> = Linker::new(engine());
    p1::add_to_linker_sync(&mut linker, |s| &mut s.wasi)?;
    linker.func_wrap(
        "walnut",
        "effect",
        |mut caller: Caller<'_, HostState>,
         req_ptr: i32,
         req_len: i32,
         out_ptr: i32,
         out_cap: i32|
         -> wasmtime::Result<i32> {
            let Some(Extern::Memory(mem)) = caller.get_export("memory") else {
                return Err(wasmtime::Error::msg("WASM module missing exported memory"));
            };
            let (Ok(r_off), Ok(r_len), Ok(o_off), Ok(o_cap)) = (
                usize::try_from(req_ptr),
                usize::try_from(req_len),
                usize::try_from(out_ptr),
                usize::try_from(out_cap),
            ) else {
                return Err(wasmtime::Error::msg("invalid effect buffer pointer"));
            };
            if r_len > MAX_OUTPUT {
                return Err(wasmtime::Error::msg("effect request exceeds 256000 bytes"));
            }
            let mut req_buf = vec![0u8; r_len];
            mem.read(&caller, r_off, &mut req_buf)
                .map_err(|_| wasmtime::Error::msg("effect request out of bounds"))?;
            let req_str = std::str::from_utf8(&req_buf)
                .map_err(|_| wasmtime::Error::msg("effect request must be UTF-8"))?;
            let fuel_left = caller.get_fuel().unwrap_or(0);
            let resp = Kernel::apply_effect_ref(&caller.data().kernel, req_str, fuel_left)
                .map_err(|e| wasmtime::Error::msg(e.to_string()))?;
            let bytes = resp.as_bytes();
            if bytes.len() > o_cap {
                return Err(wasmtime::Error::msg("effect output buffer too small"));
            }
            mem.write(&mut caller, o_off, bytes)
                .map_err(|_| wasmtime::Error::msg("effect response write out of bounds"))?;
            Ok(bytes.len() as i32)
        },
    )?;

    let instance: Instance = linker
        .instantiate(&mut store, &module)
        .map_err(|e| format!("WASM instantiate failed: {e}"))?;

    let output = if let Ok(f) = instance.get_typed_func::<(i32, i32), i64>(&mut store, "run") {
        let mem = instance
            .get_memory(&mut store, "memory")
            .ok_or("WASM module missing exported memory")?;
        let alloc = instance
            .get_typed_func::<i32, i32>(&mut store, "alloc")
            .map_err(|_| "WASM module missing alloc")?;
        let in_bytes = b"{}";
        let ptr = alloc.call(&mut store, in_bytes.len() as i32)?;
        mem.write(&mut store, ptr as usize, in_bytes)?;
        let packed = f.call(&mut store, (ptr, in_bytes.len() as i32))?;
        let out_ptr = ((packed as u64) >> 32) as u32 as usize;
        let out_len = ((packed as u64) & 0xffff_ffff) as u32 as usize;
        if out_len > MAX_OUTPUT {
            return Err("WASM output exceeds 256000 bytes".into());
        }
        let mut buf = vec![0u8; out_len];
        mem.read(&store, out_ptr, &mut buf)?;
        String::from_utf8(buf)?
    } else if let Ok(f) = instance.get_typed_func::<(), i64>(&mut store, "run") {
        f.call(&mut store, ())?.to_string()
    } else if let Ok(f) = instance.get_typed_func::<(), i32>(&mut store, "run") {
        f.call(&mut store, ())?.to_string()
    } else if let Ok(f) = instance.get_typed_func::<(), ()>(&mut store, "_start") {
        f.call(&mut store, ())?;
        let out = stdout_pipe.contents();
        if out.is_empty() {
            "ok".into()
        } else {
            String::from_utf8_lossy(&out).into_owned()
        }
    } else if let Ok(f) = instance.get_typed_func::<(), i32>(&mut store, "main") {
        let code = f.call(&mut store, ())?;
        let out = stdout_pipe.contents();
        if out.is_empty() {
            code.to_string()
        } else {
            String::from_utf8_lossy(&out).into_owned()
        }
    } else {
        return Err("WASM module needs exported run or _start/main".into());
    };
    let next_seq = store.data().kernel.borrow().seq + 1;
    let fuel_used = fuel_limit.saturating_sub(store.get_fuel().unwrap_or(0)) as i64;
    drop(store);
    if !replay_only {
        let diff = ws.diff()?;
        if !diff.writes.is_empty() || !diff.deletes.is_empty() {
            let tx = runtime::owned(db, session, owner)?;
            vfs::commit_diff(&tx, turn, call_id, next_seq, &diff, fuel_used)?;
            tx.commit()?;
        }
    }
    Ok(output)
}

pub fn execute(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    id: &str,
    language: &str,
    code: &str,
) -> Result<bool> {
    if language == "python" {
        return tools::execute(db, session, turn, owner, id, code);
    }
    let started = Instant::now();
    let result = (|| -> Result<String> {
        let wasm = load_module_bytes(db, language, code)?;
        run_guest(
            db,
            session,
            turn,
            owner,
            id,
            &wasm,
            false,
            DEFAULT_FUEL,
            DEFAULT_MEMORY,
        )
    })();
    if runtime::interrupted() {
        return Err("interrupted".into());
    }
    let tx = runtime::owned(db, session, owner)?;
    tools::record(&tx, session, turn, id, result, started)?;
    tx.commit()?;
    Ok(false)
}

pub fn execute_cli(db: &mut Connection, language: &str, code: &str) -> Result<String> {
    let session = "wasm-cli";
    let owner: String = db.scalar("SELECT hex(randomblob(16))", [])?;
    let grants = vec![
        "local".to_string(),
        "destructive".to_string(),
        "delivery".to_string(),
    ];
    let turn = runtime::start(db, session, &format!("wasm exec {language}"), &grants)?;
    local::configure(&grants, None);
    local::begin(session, turn);
    let call_id = format!("cli-{turn}");
    let tx = db.immediate()?;
    if tx.execute(
        "INSERT INTO _runs(session,owner,until) VALUES(?,?,unixepoch('subsec')+coalesce((SELECT v FROM _config WHERE k='lease'),120))
         ON CONFLICT(session) DO UPDATE SET owner=excluded.owner,until=excluded.until WHERE _runs.until<=unixepoch('subsec')",
        params![session, owner],
    )? != 1
    {
        return Err("session busy".into());
    }
    let model_call = tx.scalar::<String>(
        "SELECT json_array(json_object('type','function_call','call_id',?1,'name','exec','arguments',json_object('language',?2,'code',?3)))",
        params![call_id, language, code],
    )?;
    runtime::log(&tx, session, turn, "model", &model_call)?;
    tx.commit()?;
    crate::tools::set_last_ok(true);
    let heartbeat = runtime::Heartbeat::start(db, session, &owner)?;
    let run_res = execute(db, session, turn, &owner, &call_id, language, code);
    drop(heartbeat);
    let _ = db.execute(
        "UPDATE _runs SET until=0 WHERE session=? AND owner=?",
        params![session, owner],
    );
    let out: Option<String> = db
        .scalar(
            "SELECT body->>'output' FROM _log WHERE session=? AND turn=? AND kind='result' ORDER BY id DESC LIMIT 1",
            params![session, turn],
        )
        .optional()?;
    let tx = db.immediate()?;
    let end_body: String = tx.scalar(
        "SELECT json_object('answer',?)",
        [out.as_deref().unwrap_or("")],
    )?;
    runtime::log(&tx, session, turn, "end", &end_body)?;
    tx.commit()?;
    run_res?;
    if !crate::tools::last_ok() {
        return Err(out.unwrap_or_else(|| "execution failed".into()).into());
    }
    Ok(format!(
        "turn={turn} call_id={call_id}\n{}",
        out.unwrap_or_default()
    ))
}

pub fn run_in_branch(
    db: &mut Connection,
    session: &str,
    turn: i64,
    call_id: &str,
    language: &str,
    code: &str,
) -> Result<String> {
    let owner = "branch";
    if db.execute(
        "INSERT INTO _runs(session,owner,until) VALUES(?,?,unixepoch('subsec')+coalesce((SELECT v FROM _config WHERE k='lease'),120))
         ON CONFLICT(session) DO UPDATE SET owner=excluded.owner,until=excluded.until WHERE _runs.until<=unixepoch('subsec') OR _runs.owner=excluded.owner",
        params![session, owner],
    )? != 1
    {
        return Err("session busy".into());
    }
    let heartbeat = runtime::Heartbeat::start(db, session, owner)?;
    let res = if language == "python" {
        crate::wasm::cpython::run_direct(db, session, turn, owner, call_id, code)
    } else {
        let wasm = load_module_bytes(db, language, code)?;
        run_guest(
            db,
            session,
            turn,
            owner,
            call_id,
            &wasm,
            false,
            DEFAULT_FUEL,
            DEFAULT_MEMORY,
        )
    };
    drop(heartbeat);
    let _ = db.execute(
        "UPDATE _runs SET until=0 WHERE session=? AND owner=?",
        params![session, owner],
    );
    res
}

pub fn replay_logged(
    db: &mut Connection,
    turn: i64,
    call_id: &str,
) -> Result<(String, Option<String>)> {
    let (session, language, code, recorded): (String, String, String, Option<String>) = db
        .tuple(
            "SELECT m.session,
                    coalesce(s.language, CASE WHEN json_type(item.value,'$.arguments')='text' THEN json(item.value->>'arguments')->>'language' ELSE item.value->'arguments'->>'language' END),
                    coalesce(s.code, CASE WHEN json_type(item.value,'$.arguments')='text' THEN json(item.value->>'arguments')->>'code' ELSE item.value->'arguments'->>'code' END),
                    r.body->>'output'
             FROM _log m
             JOIN json_each(m.body) item ON item.value->>'call_id'=?2
             LEFT JOIN _skill_runs s ON s.turn=m.turn AND s.call_id=?2
             LEFT JOIN _log r ON r.session=m.session AND r.turn=m.turn AND r.kind='result' AND r.body->>'call_id'=?2
             WHERE m.turn=?1 AND m.kind='model' AND item.value->>'type'='function_call'
             ORDER BY m.id DESC LIMIT 1",
            params![turn, call_id],
        )
        .optional()?
        .ok_or("WASM call not found in journal")?;
    if language == "python" {
        let replayed =
            crate::wasm::cpython::replay_logged_call(db, &session, turn, call_id, &code)?;
        return Ok((replayed, recorded));
    }
    let wasm = load_module_bytes(db, &language, &code)?;
    let replayed = run_guest(
        db,
        &session,
        turn,
        "replay",
        call_id,
        &wasm,
        true,
        DEFAULT_FUEL,
        DEFAULT_MEMORY,
    )?;
    Ok((replayed, recorded))
}
