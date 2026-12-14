use crate::Result;
use crate::sandbox::{self, Policy};
use crate::store::{self, Query};
use crate::{runtime, undo};
use deser::Deserialize;
use rusqlite::{
    Connection,
    backup::{Backup, StepResult},
    params,
    types::Value,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{LazyLock, Mutex},
    time::Duration,
};
use tempfile::NamedTempFile;

struct BranchState {
    temp: NamedTempFile,
    base_schema: String,
}

static BRANCHES: LazyLock<Mutex<HashMap<String, BranchState>>> = LazyLock::new(Default::default);

fn clone_db_to_temp(db: &Connection) -> Result<NamedTempFile> {
    let size: i64 = db.scalar(
        "SELECT page_count*page_size FROM pragma_page_count,pragma_page_size",
        [],
    )?;
    if size > 128 << 20 {
        return Err("workspace exceeds 128 MiB branching limit".into());
    }
    let temp = NamedTempFile::new()?;
    let mut dst = Connection::open(temp.path())?;
    if !matches!(Backup::new(db, &mut dst)?.step(-1)?, StepResult::Done) {
        return Err("workspace busy during branch fork".into());
    }
    Ok(temp)
}

pub fn fork(db: &Connection, session: &str, turn: i64, label: &str) -> Result<String> {
    let base_schema: String = db.scalar("SELECT digest FROM _replay_schema", [])?;
    let id: String = db.scalar("SELECT lower(hex(randomblob(8)))", [])?;
    let temp = clone_db_to_temp(db)?;
    db.execute(
        "INSERT INTO _wasm_branches(id,parent_turn,session,label,state,base_schema_hash) VALUES(?,?,?,?,'active',?)",
        params![id, turn, session, label, base_schema],
    )?;
    BRANCHES.lock().unwrap_or_else(|e| e.into_inner()).insert(
        id.clone(),
        BranchState {
            temp,
            base_schema,
        },
    );
    Ok(id)
}

fn public_tables(db: &Connection) -> Result<Vec<(String, String)>> {
    Ok(db.tuples(
        "SELECT name, sql FROM sqlite_schema
         WHERE type='table' AND name NOT GLOB '_*' AND name NOT GLOB 'sqlite_*'
           AND name NOT IN ('fs_blobs','fs_entries','outbox') AND sql IS NOT NULL
         ORDER BY name",
        [],
    )?)
}

fn table_rows(db: &Connection, table: &str) -> Result<(Vec<String>, BTreeMap<i64, Vec<Value>>)> {
    let cols = db.column::<String>("SELECT name FROM pragma_table_info(?)", [table])?;
    let ident = undo::ident(table);
    let col_list = cols
        .iter()
        .map(|c| undo::ident(c))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!("SELECT rowid, {col_list} FROM {ident} ORDER BY rowid");
    let mut stmt = db.prepare(&sql)?;
    let mut rows = BTreeMap::new();
    let mut q = stmt.query([])?;
    while let Some(r) = q.next()? {
        let rowid: i64 = r.get(0)?;
        let mut vals = Vec::with_capacity(cols.len());
        for i in 0..cols.len() {
            vals.push(r.get::<_, Value>(i + 1)?);
        }
        rows.insert(rowid, vals);
    }
    Ok((cols, rows))
}

fn diff_summary(main_db: &Connection, branch_db: &Connection) -> Result<(Vec<String>, Vec<String>, Vec<String>)> {
    let main_files = main_db
        .tuples::<(String, Option<String>)>("SELECT path, blob_sha256 FROM fs_entries", [])?
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let branch_files = branch_db
        .tuples::<(String, Option<String>)>("SELECT path, blob_sha256 FROM fs_entries", [])?
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let mut fs_changed = Vec::new();
    for (p, sha) in &branch_files {
        if main_files.get(p) != Some(sha) {
            fs_changed.push(p.clone());
        }
    }
    for p in main_files.keys() {
        if !branch_files.contains_key(p) {
            fs_changed.push(format!("-{p}"));
        }
    }
    let main_tabs: BTreeMap<String, String> = public_tables(main_db)?.into_iter().collect();
    let branch_tabs: BTreeMap<String, String> = public_tables(branch_db)?.into_iter().collect();
    let mut sql_tables = Vec::new();
    let mut dropped_tables = Vec::new();
    for (name, ddl) in &branch_tabs {
        if main_tabs.get(name) != Some(ddl) {
            sql_tables.push(name.clone());
            continue;
        }
        let (_, m_rows) = table_rows(main_db, name)?;
        let (_, b_rows) = table_rows(branch_db, name)?;
        if m_rows != b_rows {
            sql_tables.push(name.clone());
        }
    }
    for name in main_tabs.keys() {
        if !branch_tabs.contains_key(name) {
            dropped_tables.push(name.clone());
        }
    }
    Ok((fs_changed, sql_tables, dropped_tables))
}

pub fn diff_json(main_db: &Connection, branch_id: &str) -> Result<String> {
    let path = {
        let guard = BRANCHES.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(branch_id)
            .ok_or("unknown or closed branch")?
            .temp
            .path()
            .to_path_buf()
    };
    let branch_db = store::connect(&path.to_string_lossy())?;
    let (fs_changed, sql_tables, dropped_tables) = diff_summary(main_db, &branch_db)?;
    Ok(main_db.scalar(
        "SELECT json_object('branch',?1,'fs_changed',json(?2),'sql_tables',json(?3),'dropped_tables',json(?4))",
        params![
            branch_id,
            deser_json::to_string(&fs_changed)?,
            deser_json::to_string(&sql_tables)?,
            deser_json::to_string(&dropped_tables)?,
        ],
    )?)
}

fn apply_branch_changes(
    tx: &Connection,
    branch_db: &Connection,
    turn: i64,
) -> Result<(usize, usize)> {
    let main_tabs: BTreeMap<String, String> = public_tables(tx)?.into_iter().collect();
    let branch_tabs: BTreeMap<String, String> = public_tables(branch_db)?.into_iter().collect();
    let mut table_names: BTreeSet<String> = main_tabs.keys().cloned().collect();
    table_names.extend(branch_tabs.keys().cloned());
    let mut u = undo::Undo::new(tx, turn, true)?;
    let cover_list: Vec<String> = main_tabs
        .keys()
        .cloned()
        .chain(["fs_blobs".into(), "fs_entries".into()])
        .collect();
    u.cover(tx, &cover_list)?;

    let mut sql_ops = 0usize;
    for name in &table_names {
        let ident = undo::ident(name);
        match (main_tabs.get(name), branch_tabs.get(name)) {
            (Some(_), None) => {
                tx.execute_batch(&format!("DROP TABLE {ident}"))?;
                sql_ops += 1;
            }
            (None, Some(ddl)) => {
                tx.execute_batch(ddl)?;
                tx.execute(
                    "INSERT INTO _undo(turn,sql) VALUES(?,?)",
                    params![turn, format!("DROP TABLE IF EXISTS {ident}")],
                )?;
                let (cols, b_rows) = table_rows(branch_db, name)?;
                let col_sql = cols.iter().map(|c| undo::ident(c)).collect::<Vec<_>>().join(",");
                let placeholders = vec!["?"; cols.len() + 1].join(",");
                let ins = format!("INSERT INTO {ident}(rowid,{col_sql}) VALUES({placeholders})");
                for (rowid, vals) in b_rows {
                    let mut p = Vec::with_capacity(vals.len() + 1);
                    p.push(Value::Integer(rowid));
                    p.extend(vals);
                    tx.execute(&ins, rusqlite::params_from_iter(p))?;
                    sql_ops += 1;
                }
            }
            (Some(m_ddl), Some(b_ddl)) if m_ddl != b_ddl => {
                tx.execute_batch(&format!("DROP TABLE {ident}"))?;
                tx.execute_batch(b_ddl)?;
                let (cols, b_rows) = table_rows(branch_db, name)?;
                let col_sql = cols.iter().map(|c| undo::ident(c)).collect::<Vec<_>>().join(",");
                let placeholders = vec!["?"; cols.len() + 1].join(",");
                let ins = format!("INSERT INTO {ident}(rowid,{col_sql}) VALUES({placeholders})");
                for (rowid, vals) in b_rows {
                    let mut p = Vec::with_capacity(vals.len() + 1);
                    p.push(Value::Integer(rowid));
                    p.extend(vals);
                    tx.execute(&ins, rusqlite::params_from_iter(p))?;
                    sql_ops += 1;
                }
            }
            (Some(_), Some(_)) => {
                let (cols, m_rows) = table_rows(tx, name)?;
                let (_, b_rows) = table_rows(branch_db, name)?;
                if m_rows == b_rows {
                    continue;
                }
                let col_sql = cols.iter().map(|c| undo::ident(c)).collect::<Vec<_>>().join(",");
                let placeholders = vec!["?"; cols.len() + 1].join(",");
                let ins = format!("INSERT OR REPLACE INTO {ident}(rowid,{col_sql}) VALUES({placeholders})");
                for rowid in m_rows.keys() {
                    if !b_rows.contains_key(rowid) {
                        tx.execute(&format!("DELETE FROM {ident} WHERE rowid=?"), [rowid])?;
                        sql_ops += 1;
                    }
                }
                for (rowid, vals) in b_rows {
                    if m_rows.get(&rowid) != Some(&vals) {
                        let mut p = Vec::with_capacity(vals.len() + 1);
                        p.push(Value::Integer(rowid));
                        p.extend(vals);
                        tx.execute(&ins, rusqlite::params_from_iter(p))?;
                        sql_ops += 1;
                    }
                }
            }
            (None, None) => {}
        }
    }

    let mut fs_ops = 0usize;
    let main_entries: BTreeMap<String, (String, Option<String>, i64, i64)> = tx
        .tuples("SELECT path, kind, blob_sha256, mode, size FROM fs_entries", [])?
        .into_iter()
        .map(|(p, k, s, m, sz)| (p, (k, s, m, sz)))
        .collect();
    let branch_entries: BTreeMap<String, (String, Option<String>, i64, i64)> = branch_db
        .tuples("SELECT path, kind, blob_sha256, mode, size FROM fs_entries", [])?
        .into_iter()
        .map(|(p, k, s, m, sz)| (p, (k, s, m, sz)))
        .collect();
    let blobs = branch_db.tuples::<(String, i64, Vec<u8>)>(
        "SELECT sha256, size, data FROM fs_blobs",
        [],
    )?;
    for (sha, size, data) in blobs {
        tx.execute(
            "INSERT OR IGNORE INTO fs_blobs(sha256,size,data) VALUES(?,?,?)",
            params![sha, size, data],
        )?;
    }
    for (p, (kind, sha, mode, size)) in &branch_entries {
        if main_entries.get(p) != Some(&(kind.clone(), sha.clone(), *mode, *size)) {
            if main_entries.contains_key(p) {
                tx.execute(
                    "UPDATE fs_entries SET kind=?,blob_sha256=?,mode=?,size=?,mtime=unixepoch() WHERE path=?",
                    params![kind, sha, mode, size, p],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO fs_entries(path,kind,blob_sha256,mode,size,mtime,target) VALUES(?,?,?,?,?,unixepoch(),NULL)",
                    params![p, kind, sha, mode, size],
                )?;
            }
            fs_ops += 1;
        }
    }
    let mut to_del: Vec<String> = main_entries
        .keys()
        .filter(|p| !branch_entries.contains_key(*p))
        .cloned()
        .collect();
    to_del.sort_by(|a, b| b.len().cmp(&a.len()));
    for p in to_del {
        tx.execute("DELETE FROM fs_entries WHERE path=?", [p])?;
        fs_ops += 1;
    }
    u.reset(tx)?;
    Ok((sql_ops, fs_ops))
}

pub fn commit(
    main_db: &mut Connection,
    branch_id: &str,
    session: &str,
    turn: i64,
    owner: &str,
) -> Result<String> {
    let state = BRANCHES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(branch_id)
        .ok_or("unknown or already closed branch")?;
    let current_schema: String = main_db.scalar("SELECT digest FROM _replay_schema", [])?;
    if current_schema != state.base_schema {
        main_db.execute(
            "UPDATE _wasm_branches SET state='discarded', finished=unixepoch() WHERE id=?",
            [branch_id],
        )?;
        return Err("branch commit conflict: workspace schema changed".into());
    }
    let branch_db = store::connect(&state.temp.path().to_string_lossy())?;
    let tx = if owner == "cli" {
        main_db.immediate()?
    } else {
        runtime::owned(main_db, session, owner)?
    };
    let (sql_ops, fs_ops) = apply_branch_changes(&tx, &branch_db, turn)?;
    tx.execute(
        "UPDATE _wasm_branches SET state='committed', finished=unixepoch() WHERE id=?",
        [branch_id],
    )?;
    tx.commit()?;
    Ok(format!(
        "{{\"branch\":{},\"committed\":true,\"sql_ops\":{sql_ops},\"fs_ops\":{fs_ops}}}",
        deser_json::to_string(branch_id)?
    ))
}

pub fn discard(main_db: &Connection, branch_id: &str) -> Result<String> {
    BRANCHES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(branch_id);
    main_db.execute(
        "UPDATE _wasm_branches SET state='discarded', finished=unixepoch() WHERE id=? AND state='active'",
        [branch_id],
    )?;
    Ok(format!(
        "{{\"branch\":{},\"discarded\":true}}",
        deser_json::to_string(branch_id)?
    ))
}

pub fn handle_effect(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    kind: &str,
    args: &str,
) -> Result<String> {
    match kind {
        "branch_fork" => {
            let label = crate::store::json_text(db, args, "$.label")?
                .unwrap_or_else(|| "speculative".into());
            let id = fork(db, session, turn, &label)?;
            Ok(format!("{{\"branch\":{}}}", deser_json::to_string(&id)?))
        }
        "branch_diff" => {
            let id = crate::store::json_text(db, args, "$.branch")?.ok_or("missing branch")?;
            diff_json(db, &id)
        }
        "branch_commit" => {
            let id = crate::store::json_text(db, args, "$.branch")?.ok_or("missing branch")?;
            commit(db, &id, session, turn, owner)
        }
        "branch_discard" => {
            let id = crate::store::json_text(db, args, "$.branch")?.ok_or("missing branch")?;
            discard(db, &id)
        }
        _ => Err(format!("unknown branch effect {kind}").into()),
    }
}

#[derive(Deserialize)]
pub struct Candidate {
    pub label: String,
    pub language: String,
    pub code: String,
    pub verify_sql: String,
}

struct CandidateOutcome {
    index: usize,
    branch_id: String,
    label: String,
    ok: bool,
    detail: String,
}

pub fn race_candidates(
    main_db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    candidates: &[Candidate],
) -> Result<String> {
    if candidates.is_empty() {
        return Err("provide at least one branch candidate".into());
    }
    let mut handles = Vec::with_capacity(candidates.len());
    for (idx, c) in candidates.iter().enumerate() {
        let id = fork(main_db, session, turn, &c.label)?;
        let path = {
            let guard = BRANCHES.lock().unwrap_or_else(|e| e.into_inner());
            guard.get(&id).unwrap().temp.path().to_path_buf()
        };
        handles.push((idx, id, path, c));
    }
    let outcomes: Vec<CandidateOutcome> = std::thread::scope(|scope| {
        let mut jobs = Vec::new();
        for (idx, branch_id, path, cand) in &handles {
            let session_s = session.to_string();
            let call_id = format!("race-{turn}-{idx}");
            jobs.push(scope.spawn(move || {
                let run = (|| -> Result<()> {
                    let mut bdb = store::connect(&path.to_string_lossy())?;
                    match cand.language.as_str() {
                        "sql" | "reads" => {
                            let policy = Policy {
                                replay: false,
                                destructive: true,
                                delivery: false,
                                reads: cand.language == "reads",
                                max_rows: 100,
                                max_chars: 16000,
                                timeout: Duration::from_secs(5),
                            };
                            bdb.execute_batch("BEGIN IMMEDIATE")?;
                            sandbox::run(&mut bdb, turn, &cand.code, policy, None)?;
                            bdb.execute_batch("COMMIT")?;
                        }
                        "wat" | "wasm" | "wasi" | "python" | "cpython" => {
                            crate::wasm::runtime::run_in_branch(
                                &mut bdb,
                                &session_s,
                                turn,
                                &call_id,
                                &cand.language,
                                &cand.code,
                            )?;
                        }
                        other => return Err(format!("unsupported race language {other}").into()),
                    }
                    let v_out = sandbox::run(
                        &mut bdb,
                        turn,
                        &cand.verify_sql,
                        Policy {
                            replay: false,
                            destructive: false,
                            delivery: false,
                            reads: true,
                            max_rows: 10,
                            max_chars: 1000,
                            timeout: Duration::from_secs(2),
                        },
                        None,
                    )?;
                    let lines: Vec<&str> = v_out.lines().collect();
                    let passed = lines
                        .last()
                        .map(|s| {
                            let t = s.trim();
                            t != "0" && !t.eq_ignore_ascii_case("false") && !t.eq_ignore_ascii_case("null") && !t.eq_ignore_ascii_case("(no rows)")
                        })
                        .unwrap_or(false);
                    if !passed {
                        return Err(format!("verification returned false: {v_out}").into());
                    }
                    Ok(())
                })();
                match run {
                    Ok(()) => CandidateOutcome {
                        index: *idx,
                        branch_id: branch_id.clone(),
                        label: cand.label.clone(),
                        ok: true,
                        detail: "verified".into(),
                    },
                    Err(e) => CandidateOutcome {
                        index: *idx,
                        branch_id: branch_id.clone(),
                        label: cand.label.clone(),
                        ok: false,
                        detail: e.to_string(),
                    },
                }
            }));
        }
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });

    let winner_idx = outcomes
        .iter()
        .filter(|o| o.ok)
        .min_by_key(|o| o.index)
        .map(|o| o.index);
    let mut commit_info = None;
    for outcome in &outcomes {
        if Some(outcome.index) == winner_idx {
            commit_info = Some(commit(main_db, &outcome.branch_id, session, turn, owner)?);
        } else {
            let _ = discard(main_db, &outcome.branch_id);
        }
    }
    let summary: Vec<String> = outcomes
        .iter()
        .map(|o| {
            format!(
                "{{\"label\":{},\"ok\":{},\"detail\":{}}}",
                deser_json::to_string(&o.label).unwrap_or_default(),
                o.ok,
                deser_json::to_string(&o.detail).unwrap_or_default()
            )
        })
        .collect();
    if let Some(info) = commit_info {
        Ok(format!(
            "{{\"commit\":{info},\"candidates\":[{}]}}",
            summary.join(",")
        ))
    } else {
        Err(format!(
            "all {} speculative branches failed verification: [{}]",
            outcomes.len(),
            summary.join(",")
        )
        .into())
    }
}

pub fn command(db: &mut Connection, args: &[String]) -> Result<()> {
    let [sub, rest @ ..] = args else {
        return Err("usage: walnut wasm branch <fork|diff|commit|discard|race> ...".into());
    };
    match sub.as_str() {
        "fork" if rest.len() == 1 => {
            println!("{}", fork(db, "cli", 0, &rest[0])?);
        }
        "diff" if rest.len() == 1 => {
            println!("{}", diff_json(db, &rest[0])?);
        }
        "commit" if rest.len() == 1 => {
            println!("{}", commit(db, &rest[0], "cli", 0, "cli")?);
        }
        "discard" if rest.len() == 1 => {
            println!("{}", discard(db, &rest[0])?);
        }
        "race" if rest.len() == 1 => {
            let raw = if std::path::Path::new(&rest[0]).exists() {
                std::fs::read_to_string(&rest[0])?
            } else {
                rest[0].clone()
            };
            let candidates: Vec<Candidate> = deser_json::from_str(&raw)?;
            println!("{}", race_candidates(db, "cli", 0, "cli", &candidates)?);
        }
        _ => return Err("usage: walnut wasm branch <fork|diff|commit|discard|race> ...".into()),
    }
    Ok(())
}
