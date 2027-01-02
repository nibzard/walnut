use crate::Result;
use crate::sandbox::{self, Policy};
use crate::store::{self, Query, in_savepoint};
use crate::wasm::wasi::{self as p1, FsPerms, MemoryOutputPipe, WasiCtxBuilder, WasiP1Ctx};
use crate::wasm::{
    ArtifactEntry, DEFAULT_FUEL, DEFAULT_MEMORY, MAX_MEMORY, MAX_OUTPUT, call_json_abi,
    compile_module_with_cache, compile_wat_or_wasm, configure_deadline, engine, lookup, vfs,
};
use crate::{decisions, local, runtime, tools, undo};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};
use wasmtime::{Caller, Extern, Instance, Linker, Store, StoreLimits, StoreLimitsBuilder};

const MAX_EFFECTS: i64 = 64;
const MAX_DB_EFFECTS: i64 = 4096;
const MAX_DB_BYTES: usize = 32 << 20;
const LOG: &str = "INSERT INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,?,?,?)";
const LOG_IGNORE: &str = "INSERT OR IGNORE INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,?,?,?)";
const LOG_FATAL: &str = "INSERT INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) VALUES(?,?,?,?,?,?,?,0,?)
    ON CONFLICT(turn,call_id,seq) DO UPDATE SET response=excluded.response,ok=0 WHERE _wasm_effects.response IS NULL";

fn fatal_json(db: &Connection, text: &str) -> Result<String> {
    Ok(db.scalar(
        "SELECT json_patch(json_object('error',?1),'{\"fatal\":true}')",
        [text],
    )?)
}

#[derive(Clone)]
pub(crate) struct LoggedEffect {
    pub(crate) kind: String,
    pub(crate) request_hash: String,
    pub(crate) response: Option<String>,
    pub(crate) fatal: Option<String>,
}

pub(crate) struct Kernel {
    db: *mut Connection,
    session: String,
    turn: i64,
    owner: String,
    call_id: String,
    grants: BTreeSet<String>,
    replay_only: bool,
    pub(crate) seq: i64,
    clock_base_ms: i64,
    rng_seed: String,
    rng_counter: u64,
    fuel_budget: u64,
    db_bytes: usize,
    pub(crate) logged: BTreeMap<i64, LoggedEffect>,
    pending_effect: Option<(String, Vec<u8>)>,
}

struct HostState {
    limits: StoreLimits,
    wasi: WasiP1Ctx,
    kernel: RefCell<Kernel>,
}

unsafe impl Send for HostState {}

fn committed(db: &Connection, turn: i64, hash: &str) -> Result<bool> {
    Ok(db.scalar(
        "SELECT EXISTS(SELECT 1 FROM _log l,json_each(l.body) w
         WHERE l.turn=? AND l.kind='committed' AND w.value=?)",
        params![turn, hash],
    )?)
}

fn hash_request(kind: &str, req: &str) -> String {
    crate::sha256(format!("{kind}\0{req}"))
}

fn next_rand(seed: &str, counter: u64) -> u64 {
    let bytes = crate::wasm::sha256_bytes(format!("{seed}\0{counter}").as_bytes());
    u64::from_le_bytes(bytes[0..8].try_into().unwrap())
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
        let rows = db.tuples::<(i64, String, String, Option<String>, Option<String>)>(
            "SELECT seq,kind,request_hash,response,CASE WHEN json_valid(response) AND json_extract(response,'$.fatal') THEN json_extract(response,'$.error') END FROM _wasm_effects WHERE turn=? AND call_id=? ORDER BY seq",
            params![turn, call_id],
        )?;
        for (seq, kind, request_hash, response, fatal) in rows {
            logged.insert(
                seq,
                LoggedEffect {
                    kind,
                    request_hash,
                    response,
                    fatal,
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
            seq: 0,
            clock_base_ms,
            rng_seed: crate::sha256(format!("{session}\0{turn}\0{call_id}")),
            rng_counter: 0,
            fuel_budget,
            db_bytes: 0,
            logged,
            pending_effect: None,
        })
    }

    pub(crate) fn apply_effect_ref(
        cell: &RefCell<Self>,
        req_json: &str,
        fuel_left: u64,
    ) -> Result<String> {
        let mut k = cell.borrow_mut();
        k.seq += 1;
        let seq = k.seq;
        let fuel_used = k.fuel_budget.saturating_sub(fuel_left) as i64;
        let db = unsafe { &mut *k.db };
        let (kind, args): (String, String) = db
            .tuple(
                "SELECT coalesce(?1->>'kind', ?1->>'operation'), coalesce(?1->'arguments', ?1)",
                [req_json],
            )
            .map_err(|_| "effect request must be valid JSON with kind or operation")?;
        if seq
            > if kind == "db_query" {
                MAX_DB_EFFECTS
            } else {
                MAX_EFFECTS
            }
        {
            return Err(if kind == "db_query" {
                format!("exceeded {MAX_DB_EFFECTS} db_query effects per WASM call. Use executemany(sql, rows) for many rows").into()
            } else {
                "exceeded 64 host effects per WASM call".into()
            });
        }
        let req_hash = hash_request(&kind, req_json);
        let mixed: bool = db.scalar(
            "SELECT json_type(?1,'$.arguments') IS NOT NULL AND EXISTS(SELECT 1 FROM json_each(?1) WHERE key NOT IN ('arguments','kind','operation','seq'))",
            [req_json],
        )?;
        if let Some(prev) = k.logged.get(&seq) {
            if prev.kind != kind || prev.request_hash != req_hash {
                return Err(
                    format!("nondeterministic wasm replay mismatch at seq {seq} ({kind})").into(),
                );
            }
            if let Some(cause) = &prev.fatal {
                return Err(cause.clone().into());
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
        let pending = k.logged.contains_key(&seq);
        let random = (kind == "rand_u64").then(|| next_rand(&k.rng_seed, k.rng_counter + 1));
        let (turn, clock_base_ms) = (k.turn, k.clock_base_ms);
        let (session, owner, call_id, grants) = (
            k.session.clone(),
            k.owner.clone(),
            k.call_id.clone(),
            k.grants.clone(),
        );
        let db_bytes = k.db_bytes;
        drop(k);
        let db_used = Cell::new(0);
        let log = |db: &Connection, sql: &str, resp: Option<&str>, ok: Option<i64>| -> Result<()> {
            db.execute(
                sql,
                params![
                    turn, call_id, seq, kind, req_hash, req_json, resp, ok, fuel_used
                ],
            )?;
            Ok(())
        };
        let result: Result<(bool, String)> = (|| match kind.as_str() {
            _ if mixed => {
                Err("effect request has arguments and top-level fields. Send one form".into())
            }
            "clock_now" | "rand_u64" => {
                let resp = match random {
                    Some(val) => format!("{{\"value\":{val}}}"),
                    None => format!("{{\"unix_ms\":{}}}", clock_base_ms + seq),
                };
                let tx = runtime::owned(db, &session, &owner)?;
                log(&tx, LOG_IGNORE, Some(&resp), Some(1))?;
                tx.commit()?;
                Ok((true, resp))
            }
            "sql_query" => {
                let sql = store::json_text(db, &args, "$.query")?.ok_or("missing query")?;
                let params: String = db.scalar("SELECT coalesce(?1->'params','[]')", [&args])?;
                let budget = crate::store::cfg(db, "query_max_bytes", 33_554_432)?
                    .clamp(65_536, 1_073_741_824) as usize;
                db.execute_batch("BEGIN IMMEDIATE")?;
                let out = (|| -> Result<(bool, String)> {
                    runtime::renew(db, &session, &owner)?;
                    let (ok, resp) = match sandbox::typed_query(db, &sql, &params, budget) {
                        Ok(json) => {
                            let fetched: i64 = db.scalar(
                                "SELECT coalesce(sum(length(CAST(response AS BLOB))),0) FROM _wasm_effects WHERE turn=? AND call_id=? AND kind='sql_query'",
                                params![turn, call_id],
                            )?;
                            let limit = budget;
                            if fetched + json.len() as i64 > limit as i64 {
                                (
                                    false,
                                    store::json_err(
                                        db,
                                        &format!(
                                            "this call passed the limit of {limit} bytes from SQL query results. Write the rows to /workspace and continue in a new call"
                                        ),
                                    )?,
                                )
                            } else {
                                (true, json)
                            }
                        }
                        Err(e) => (false, store::json_err(db, &e.to_string())?),
                    };
                    log(db, LOG, Some(&resp), Some(ok as i64))?;
                    Ok((ok, resp))
                })();
                let out = out.and_then(|out| Ok(db.execute_batch("COMMIT").map(|_| out)?));
                if out.is_err() && !db.is_autocommit() {
                    db.execute_batch("ROLLBACK")?;
                }
                out
            }
            "sql_exec" | "fs_write" | "fs_delete" if committed(db, turn, &req_hash)? => Err(
                "this write already committed in this turn. Retry only the remaining work".into(),
            ),
            "sql_read" | "sql_exec" => {
                let is_write = kind == "sql_exec";
                let sql = store::json_text(db, &args, "$.query")?
                    .or(store::json_text(db, &args, "$.code")?)
                    .ok_or("missing query or code")?;
                if is_write && !grants.contains("destructive") && sandbox::irreversible(db, &sql)? {
                    return Err(
                        "SQL write denied by capability policy. Start a new turn with --allow-destructive"
                            .into(),
                    );
                }
                let max_rows = crate::store::cfg(db, "max_rows", 50)?.clamp(1, 1000) as usize;
                let max_chars =
                    crate::store::cfg(db, "max_chars", 8000)?.clamp(100, 64000) as usize;
                let policy = Policy {
                    replay: false,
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
                        (false, store::json_err(db, &e.to_string())?)
                    }
                };
                undo::clear(db)?;
                log(db, LOG, Some(&resp), Some(ok as i64))?;
                db.execute_batch("COMMIT")?;
                Ok((ok, resp))
            }
            "db_query" => {
                let over = |db: &Connection| {
                    store::json_err(
                        db,
                        &format!(
                            "more than {} MiB of SQL data in one WASM call. Aggregate or filter the reads",
                            MAX_DB_BYTES >> 20
                        ),
                    )
                };
                if db_bytes + args.len() > MAX_DB_BYTES {
                    return Err(format!(
                        "more than {} MiB of SQL data in one WASM call. Send less data",
                        MAX_DB_BYTES >> 20
                    )
                    .into());
                }
                let parsed = sandbox::typed(db, &args);
                if let Ok(typed) = &parsed
                    && !typed.readonly
                    && !grants.contains("destructive")
                    && sandbox::irreversible(db, &typed.sql)?
                {
                    return Err(
                        "SQL write denied by capability policy. Start a new turn with --allow-destructive"
                            .into(),
                    );
                }
                db.execute_batch("BEGIN IMMEDIATE")?;
                runtime::renew(db, &session, &owner)?;
                db.execute_batch("SAVEPOINT wasm_effect")?;
                let out = match parsed {
                    Err(e) => Err(e),
                    Ok(typed) => {
                        let policy = Policy {
                            replay: false,
                            destructive: grants.contains("destructive"),
                            delivery: grants.contains("delivery"),
                            reads: typed.readonly,
                            max_rows: 0,
                            max_chars: 0,
                            timeout: sandbox::sql_timeout(db)?,
                        };
                        sandbox::run_typed(db, turn, &typed, policy).and_then(|out| out.response())
                    }
                };
                let size = args.len();
                let (ok, resp) = match out {
                    Ok(resp) if db_bytes + size + resp.len() > MAX_DB_BYTES => {
                        db.execute_batch("ROLLBACK TO wasm_effect; RELEASE wasm_effect")?;
                        (false, over(db)?)
                    }
                    Ok(resp) => {
                        db.execute_batch("RELEASE wasm_effect")?;
                        db_used.set(size + resp.len());
                        (true, resp)
                    }
                    Err(e) => {
                        if db.is_autocommit() {
                            db.execute_batch("BEGIN IMMEDIATE")?;
                            runtime::renew(db, &session, &owner)?;
                        } else {
                            db.execute_batch("ROLLBACK TO wasm_effect; RELEASE wasm_effect")?;
                        }
                        (false, sandbox::error_response(e.as_ref())?)
                    }
                };
                undo::clear(db)?;
                log(db, LOG, Some(&resp), Some(ok as i64))?;
                db.execute_batch("COMMIT")?;
                Ok((ok, resp))
            }
            "fs_read" | "fs_write" | "fs_list" | "fs_delete" => {
                let is_write = matches!(kind.as_str(), "fs_write" | "fs_delete");
                let tx = runtime::owned(db, &session, &owner)?;
                let run = |tx: &Connection| -> Result<(bool, String)> {
                    tx.execute_batch("SAVEPOINT wasm_fs")?;
                    let text = |key: &str| store::json_text(tx, &args, &format!("$.{key}"));
                    let out = match kind.as_str() {
                        "fs_read" => vfs::read_text(tx, &text("path")?.ok_or("missing path")?)
                            .and_then(|s| Ok(deser_json::to_string(&s)?)),
                        "fs_list" => {
                            vfs::list_json(tx, &text("path")?.unwrap_or_else(|| "/".into()))
                        }
                        "fs_write" => {
                            let (path, content) = (
                                text("path")?.ok_or("missing path")?,
                                text("content")?.ok_or("missing content")?,
                            );
                            vfs::write_bytes(tx, &path, content.as_bytes())
                                .map(|n| format!("{{\"bytes\":{n}}}"))
                        }
                        "fs_delete" => {
                            let path = text("path")?.ok_or("missing path")?;
                            let recursive: bool =
                                tx.scalar("SELECT coalesce(?->>'recursive',0)", [&args])?;
                            vfs::delete_path(tx, &path, recursive)
                                .map(|n| format!("{{\"deleted\":{n}}}"))
                        }
                        _ => unreachable!(),
                    };
                    tx.execute_batch(if out.is_ok() {
                        "RELEASE wasm_fs"
                    } else {
                        "ROLLBACK TO wasm_fs; RELEASE wasm_fs"
                    })?;
                    Ok(match out {
                        Ok(json) => (true, json),
                        Err(e) => (false, store::json_err(tx, &e.to_string())?),
                    })
                };
                let (ok, resp) = if is_write {
                    undo::track(&tx, turn, &undo::FS, run)?
                } else {
                    run(&tx)?
                };
                log(&tx, LOG, Some(&resp), Some(ok as i64))?;
                tx.commit()?;
                Ok((ok, resp))
            }
            "outbox_emit" => {
                if !grants.contains("delivery") {
                    return Err("outbox emit requires --allow-delivery".into());
                }
                if crate::wasm::branch::is_branch(db) {
                    return Err("a branch cannot queue deliveries; queue them in the main workspace after the merge".into());
                }
                let out_kind = store::json_text(db, &args, "$.outbox_kind")?
                    .or_else(|| {
                        store::json_text(db, req_json, "$.arguments.kind")
                            .ok()
                            .flatten()
                    })
                    .unwrap_or_else(|| "webhook".into());
                let payload: String = db.scalar("SELECT coalesce(?->'payload','null')", [&args])?;
                let key = store::json_text(db, &args, "$.key")?
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("walnut-wasm-{turn}-{call_id}-{seq}"));
                let tx = runtime::owned(db, &session, &owner)?;
                let (id, key_json) = undo::track(&tx, turn, &["outbox"], |tx| {
                    tx.execute(
                        "INSERT INTO outbox(kind,payload,key) VALUES(?,json(?),?)",
                        params![out_kind, payload, key],
                    )?;
                    Ok((tx.last_insert_rowid(), deser_json::to_string(&key)?))
                })?;
                let resp = format!("{{\"id\":{id},\"key\":{key_json}}}");
                log(&tx, LOG, Some(&resp), Some(1))?;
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
                    if op.as_deref().is_some_and(tools::changes_files)
                        && (owner == "branch" || crate::wasm::branch::is_branch(db))
                    {
                        return Err(tools::BRANCH_LOCAL.into());
                    }
                    let declined = local::with(|a| a.declined);
                    let remote = op.as_deref().is_some_and(|op| op.starts_with("mcp_"));
                    if !remote
                        && op.as_deref() != Some("ask_user")
                        && (declined || !(grants.contains("local") || grants.contains("ask")))
                    {
                        return Err(if declined {
                            "local access declined for this turn"
                        } else {
                            "host_call denied by capability policy. Start a chat with walnut --allow-local"
                        }
                        .into());
                    }
                }
                if !pending {
                    let tx = runtime::owned(db, &session, &owner)?;
                    log(&tx, LOG, None, None)?;
                    tx.commit()?;
                }
                let mut subcall = None;
                let ext = if kind == "luna_judge" {
                    let mode =
                        store::json_text(db, &args, "$.mode")?.unwrap_or_else(|| "luna".into());
                    decisions::Call {
                        session: &session,
                        turn,
                        owner: &owner,
                        id: &token,
                        mode: &mode,
                    }
                    .run(db, &args)
                } else {
                    let op = op.ok_or("missing host_call operation")?;
                    let recorded: Option<String> = if !pending {
                        None
                    } else {
                        db.scalar::<Option<String>>(
                            "SELECT body->>'output' FROM _log WHERE session=? AND turn=? AND kind='result' AND body->>'call_id'=? ORDER BY id DESC LIMIT 1",
                            params![session, turn, token],
                        )
                        .optional()?
                        .flatten()
                    };
                    match recorded {
                        Some(output) if output.starts_with("error:") => Err(output.into()),
                        Some(output) => Ok(output),
                        None => match tools::prepare_subcall(
                            db, &session, turn, &owner, &token, &op, &op_args,
                        ) {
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
                let ext = if let Some(prepared) = subcall {
                    in_savepoint(&mut tx, |point| {
                        prepared.and_then(|prepared| {
                            tools::apply_subcall(point, &session, turn, prepared)
                        })
                    })
                } else {
                    ext
                };
                let (ok, resp) = match ext {
                    Ok(out) => {
                        let valid_json: bool = tx.scalar("SELECT json_valid(?)", [&out])?;
                        (
                            true,
                            if valid_json {
                                out
                            } else {
                                deser_json::to_string(&out)?
                            },
                        )
                    }
                    Err(e) => (false, store::json_err(&tx, &e.to_string())?),
                };
                if tx.execute(
                    "UPDATE _wasm_effects SET response=?, ok=? WHERE turn=? AND call_id=? AND seq=? AND response IS NULL",
                    params![resp, ok as i64, turn, call_id, seq],
                )? != 1 {
                    return Err("WASM effect log changed concurrently".into());
                }
                tx.commit()?;
                Ok((ok, resp))
            }
            "branch_fork" | "branch_diff" | "branch_commit" | "branch_discard" => {
                let journal =
                    |tx: &Connection, response: &str| log(tx, LOG, Some(response), Some(1));
                crate::wasm::branch::effect(db, &session, turn, &owner, &kind, &args, &journal)
                    .map(|json| (true, json))
            }
            _ => Err(format!("unknown WASM effect {kind}").into()),
        })();
        let (_, resp) = match result {
            Ok(result) => result,
            Err(e) => {
                let tx = runtime::owned(db, &session, &owner)?;
                let response = fatal_json(&tx, &e.to_string())?;
                tx.execute(
                    LOG_FATAL,
                    params![
                        turn, call_id, seq, kind, req_hash, req_json, response, fuel_used
                    ],
                )?;
                tx.commit()?;
                return Err(e);
            }
        };
        let mut k = cell.borrow_mut();
        if kind == "rand_u64" {
            k.rng_counter += 1;
        }
        k.db_bytes += db_used.get();
        k.logged.insert(
            seq,
            LoggedEffect {
                kind,
                request_hash: req_hash,
                response: Some(resp.clone()),
                fatal: None,
            },
        );
        Ok(resp)
    }
}

fn artifact(db: &Connection, name: &str) -> Result<Option<ArtifactEntry>> {
    if let Some(found) = lookup(db, name) {
        return Ok(Some(found));
    }
    Ok(db
        .scalar::<Vec<u8>>("SELECT wasm FROM _wasm_artifacts WHERE name=?", [name])
        .optional()?
        .map(|wasm| ArtifactEntry { wasm }))
}

fn load_module(db: &Connection, language: &str, code: &str) -> Result<Vec<u8>> {
    let trimmed = code.trim();
    let found = if let Some(name) = trimmed.strip_prefix('@') {
        Some(artifact(db, name)?.ok_or_else(|| format!("unknown WASM artifact {name}"))?)
    } else if language == "wasm" && !trimmed.starts_with('(') {
        artifact(db, trimmed)?
    } else {
        None
    };
    match found {
        Some(ArtifactEntry { wasm }) => Ok(wasm),
        None => compile_wat_or_wasm(code.as_bytes()),
    }
}

fn stdout_or(pipe: &MemoryOutputPipe, fallback: &str) -> String {
    let out = pipe.contents();
    if out.is_empty() {
        fallback.to_string()
    } else {
        String::from_utf8_lossy(&out).into_owned()
    }
}

pub(crate) fn link_effect<T: 'static>(
    linker: &mut Linker<T>,
    kernel: fn(&T) -> &RefCell<Kernel>,
    resizable: bool,
) -> Result<()> {
    linker.func_wrap(
        "walnut",
        "effect",
        move |mut caller: Caller<'_, T>,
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
            let end = req_buf.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
            let req_str = std::str::from_utf8(&req_buf[..end])
                .map_err(|_| wasmtime::Error::msg("effect request must be UTF-8"))?;
            let kcell = kernel(caller.data());
            let buffered = {
                let mut k = kcell.borrow_mut();
                match k.pending_effect.take() {
                    Some((prev_req, prev_bytes)) if prev_req == req_str => Some(prev_bytes),
                    _ => None,
                }
            };
            let bytes = match buffered {
                Some(b) => b,
                None => {
                    let fuel_left = caller.get_fuel().unwrap_or(0);
                    Kernel::apply_effect_ref(kcell, req_str, fuel_left)
                        .map_err(|e| wasmtime::Error::msg(e.to_string()))?
                        .into_bytes()
                }
            };
            let needed = i32::try_from(bytes.len())
                .map_err(|_| wasmtime::Error::msg("effect response exceeds i32::MAX"))?;
            if bytes.len() > o_cap {
                if resizable {
                    kcell.borrow_mut().pending_effect = Some((req_str.to_string(), bytes));
                    return Ok(-needed);
                }
                return Err(wasmtime::Error::msg("effect output buffer too small"));
            }
            mem.write(&mut caller, o_off, &bytes)
                .map_err(|_| wasmtime::Error::msg("effect response write out of bounds"))?;
            Ok(needed)
        },
    )?;
    Ok(())
}

fn run_guest(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    wasm: &[u8],
    replay_only: bool,
) -> Result<String> {
    let module = compile_module_with_cache(wasm)?;
    let kernel = Kernel::new(db, session, turn, owner, call_id, replay_only, DEFAULT_FUEL)?;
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
            .memory_size(DEFAULT_MEMORY.clamp(65_536, MAX_MEMORY))
            .table_elements(4096)
            .instances(2)
            .build(),
        wasi,
        kernel: RefCell::new(kernel),
    };
    let mut store = Store::new(engine(), state);
    store.limiter(|s| &mut s.limits);
    store.set_fuel(DEFAULT_FUEL)?;
    configure_deadline(&mut store, Duration::from_secs(30));

    let mut linker: Linker<HostState> = Linker::new(engine());
    p1::add_to_linker_sync(&mut linker, |s| &mut s.wasi)?;
    link_effect(&mut linker, |s| &s.kernel, false)?;

    let instance: Instance = linker
        .instantiate(&mut store, &module)
        .map_err(|e| format!("WASM instantiate failed: {e:#}"))?;

    let cause = |e: wasmtime::Error| format!("{e:#}");
    let output = if let Ok(f) = instance.get_typed_func::<(i32, i32), i64>(&mut store, "run") {
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or("WASM module missing exported memory")?;
        let alloc = instance
            .get_typed_func::<i32, i32>(&mut store, "alloc")
            .map_err(|_| "WASM module missing alloc")?;
        call_json_abi(&mut store, &instance, memory, alloc, f, b"{}")?
    } else if let Ok(f) = instance.get_typed_func::<(), i64>(&mut store, "run") {
        f.call(&mut store, ()).map_err(cause)?.to_string()
    } else if let Ok(f) = instance.get_typed_func::<(), i32>(&mut store, "run") {
        f.call(&mut store, ()).map_err(cause)?.to_string()
    } else if let Ok(f) = instance.get_typed_func::<(), ()>(&mut store, "_start") {
        f.call(&mut store, ()).map_err(cause)?;
        stdout_or(&stdout_pipe, "ok")
    } else if let Ok(f) = instance.get_typed_func::<(), i32>(&mut store, "main") {
        stdout_or(
            &stdout_pipe,
            &f.call(&mut store, ()).map_err(cause)?.to_string(),
        )
    } else {
        return Err("WASM module needs exported run or _start/main".into());
    };
    let next_seq = store.data().kernel.borrow().seq + 1;
    let fuel_used = DEFAULT_FUEL.saturating_sub(store.get_fuel().unwrap_or(0)) as i64;
    drop(store);
    if !replay_only {
        vfs::commit_diff(
            db,
            session,
            owner,
            turn,
            call_id,
            next_seq,
            &ws.diff()?,
            fuel_used,
        )?;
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
    let result = if language == "lua" {
        crate::wasm::lua::run_lua(db, session, turn, owner, id, code, false)
    } else {
        (|| -> Result<String> {
            let wasm = load_module(db, language, code)?;
            run_guest(db, session, turn, owner, id, &wasm, false)
        })()
    };
    if runtime::interrupted() {
        return Err("interrupted".into());
    }
    let tx = runtime::owned(db, session, owner)?;
    let view = match &result {
        Ok(output) if language == "lua" && crate::model::pocket_host() => {
            crate::reply::view(&tx, output).transpose()
        }
        _ => None,
    };
    let result = match view {
        Some(Ok(view)) => {
            let body: String = tx.scalar(
                "SELECT json_object('code',?1,'view',json(?2),'input',
                 json((SELECT input FROM _bindings WHERE turn=?3 AND call_id=?4)))",
                params![code, view.blocks, turn, id],
            )?;
            runtime::log(&tx, session, turn, "view", &body)?;
            Ok(view.note())
        }
        Some(Err(error)) => {
            let writes: String = tx.scalar(
                "SELECT json_group_array(request_hash) FROM _wasm_effects WHERE turn=? AND call_id=?
                 AND ok AND kind IN ('sql_exec','fs_write','fs_delete')",
                params![turn, id],
            )?;
            if writes == "[]" {
                Err(error)
            } else {
                runtime::log(&tx, session, turn, "committed", &writes)?;
                Err(format!(
                    "writes committed. Read back the changes and retry only the view. {error}"
                )
                .into())
            }
        }
        None => result,
    };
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
    let run_res = with_lease(db, session, &owner, |db| -> Result<()> {
        let tx = db.immediate()?;
        let model_call: String = tx.scalar(
            "SELECT json_array(json_object('type','function_call','call_id',?1,'name','exec','arguments',json_object('language',?2,'code',?3)))",
            params![call_id, language, code],
        )?;
        runtime::log(&tx, session, turn, "model", &model_call)?;
        tx.commit()?;
        crate::tools::set_last_ok(true);
        execute(db, session, turn, &owner, &call_id, language, code).map(|_| ())
    });
    let out: Option<String> = db
        .scalar::<Option<String>>(
            "SELECT body->>'output' FROM _log WHERE session=? AND turn=? AND kind='result' ORDER BY id DESC LIMIT 1",
            params![session, turn],
        )
        .optional()?
        .flatten();
    let tx = db.immediate()?;
    let end_body = store::json_answer(&tx, out.as_deref().unwrap_or(""))?;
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
    with_lease(db, session, "branch", |db| -> Result<String> {
        if language == "python" {
            let (outcome, _) = crate::wasm::cpython::run_python_outcome(
                db, session, turn, "branch", call_id, code,
            )?;
            crate::wasm::cpython::format_outcome(db, outcome)
        } else if language == "lua" {
            crate::wasm::lua::run_lua(db, session, turn, "branch", call_id, code, false)
        } else {
            let wasm = load_module(db, language, code)?;
            run_guest(db, session, turn, "branch", call_id, &wasm, false)
        }
    })
}

static LEASE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "INSERT INTO _runs(session,owner,until) VALUES(?,?,{})
         ON CONFLICT(session) DO UPDATE SET owner=excluded.owner,until=excluded.until WHERE _runs.until<=unixepoch('subsec') OR _runs.owner=excluded.owner",
        store::LEASE_UNTIL
    )
});

fn with_lease<T>(
    db: &mut Connection,
    session: &str,
    owner: &str,
    run: impl FnOnce(&mut Connection) -> Result<T>,
) -> Result<T> {
    let out = if db.execute(&LEASE, params![session, owner])? == 1 {
        runtime::Heartbeat::start(db, session, owner).and_then(|heartbeat| {
            let out = run(db);
            drop(heartbeat);
            out
        })
    } else {
        Err("session busy".into())
    };
    let _ = db.execute(
        "UPDATE _runs SET until=0 WHERE session=? AND owner=?",
        params![session, owner],
    );
    out
}

pub fn replay_logged(
    db: &mut Connection,
    turn: i64,
    call_id: &str,
) -> Result<(std::result::Result<String, String>, Option<String>)> {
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
             WHERE m.turn=?1 AND m.kind IN ('model','direct') AND item.value->>'type'='function_call'
             ORDER BY m.id DESC LIMIT 1",
            params![turn, call_id],
        )
        .optional()?
        .ok_or("WASM call not found in journal")?;
    if language == "python" {
        let replayed = crate::wasm::cpython::replay_logged_call(db, &session, turn, call_id, &code);
        return Ok((replayed.map_err(|e| e.to_string()), recorded));
    }
    if language == "lua" {
        let replayed =
            crate::wasm::lua::run_lua(db, &session, turn, "replay", call_id, &code, true);
        return Ok((replayed.map_err(|e| e.to_string()), recorded));
    }
    let wasm = load_module(db, &language, &code)?;
    let replayed = run_guest(db, &session, turn, "replay", call_id, &wasm, true);
    Ok((replayed.map_err(|e| e.to_string()), recorded))
}
