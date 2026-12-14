use crate::Result;
use crate::sandbox::{self, Policy};
use crate::store::{self, Query};
use crate::{runtime, undo};
use deser::Deserialize;
use rusqlite::{
    Connection, OptionalExtension,
    backup::{Backup, StepResult},
    params,
    types::Value,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::Duration,
};

#[derive(Clone, PartialEq)]
struct TableSnap {
    ddl: String,
    cols: Vec<String>,
    explicit_pk: bool,
    rows: BTreeMap<i64, Vec<Value>>,
}

enum RowAction {
    Delete(i64),
    Update(i64, Vec<Value>),
    Insert(i64, Vec<Value>),
    Append(Vec<Value>),
}

type FsSnap = BTreeMap<String, (String, Option<String>, i64, i64)>;

static ACTIVE_PATHS: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

fn branch_dir(db: &Connection) -> Result<PathBuf> {
    let dir = match db.path().filter(|p| !p.is_empty()) {
        Some(p) => Path::new(p)
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join(".walnut-branches"),
        None => std::env::temp_dir().join("walnut-branches"),
    };
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn base_path(path: &Path) -> PathBuf {
    path.with_extension("base.db")
}

fn remove_files(path: &Path) {
    ACTIVE_PATHS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(path);
    let base = base_path(path);
    for p in [path, base.as_path()] {
        let s = p.to_string_lossy();
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{s}{suffix}"));
        }
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::remove_dir(dir);
    }
}

pub fn is_branch(db: &Connection) -> bool {
    let Some(path) = db.path() else {
        return false;
    };
    let p = Path::new(path);
    if p.parent()
        .and_then(|d| d.file_name())
        .is_some_and(|n| n == ".walnut-branches")
    {
        return true;
    }
    ACTIVE_PATHS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(p)
}

fn load_active(main_db: &Connection, branch_id: &str) -> Result<(PathBuf, String)> {
    let (path, base_schema): (Option<String>, String) = main_db
        .query_row(
            "SELECT path, base_schema_hash FROM _wasm_branches WHERE id=? AND state='active'",
            [branch_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or("unknown or already closed branch")?;
    let path = PathBuf::from(path.ok_or("branch has no workspace file")?);
    if !path.exists() {
        return Err("branch workspace file is missing".into());
    }
    Ok((path, base_schema))
}

fn snapshot_tables(db: &Connection) -> Result<BTreeMap<String, TableSnap>> {
    let mut map = BTreeMap::new();
    for (name, ddl) in public_tables(db)? {
        let (cols, rows) = table_rows(db, &name)?;
        let explicit_pk: bool = db.scalar(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?) WHERE pk>0)",
            [&name],
        )?;
        map.insert(
            name,
            TableSnap {
                ddl,
                cols,
                explicit_pk,
                rows,
            },
        );
    }
    Ok(map)
}

fn snapshot_fs(db: &Connection) -> Result<FsSnap> {
    Ok(db
        .tuples::<(String, String, Option<String>, i64, i64)>(
            "SELECT path, kind, blob_sha256, mode, size FROM fs_entries",
            [],
        )?
        .into_iter()
        .map(|(p, k, s, m, sz)| (p, (k, s, m, sz)))
        .collect())
}

pub fn branch_path(db: &Connection, branch_id: &str) -> Result<PathBuf> {
    Ok(load_active(db, branch_id)?.0)
}

fn clone_db_to_path(db: &Connection, dst_path: &Path) -> Result<()> {
    let size: i64 = db.scalar(
        "SELECT page_count*page_size FROM pragma_page_count,pragma_page_size",
        [],
    )?;
    if size > 128 << 20 {
        return Err("workspace exceeds 128 MiB branching limit".into());
    }
    let mut dst = Connection::open(dst_path)?;
    if !matches!(Backup::new(db, &mut dst)?.step(-1)?, StepResult::Done) {
        return Err("workspace busy during branch fork".into());
    }
    Ok(())
}

pub fn fork(db: &Connection, session: &str, turn: i64, label: &str) -> Result<String> {
    let base_schema: String = db.scalar("SELECT digest FROM _replay_schema", [])?;
    let id: String = db.scalar("SELECT lower(hex(randomblob(8)))", [])?;
    let dir = branch_dir(db)?;
    let path = dir.join(format!("{id}.db"));
    clone_db_to_path(db, &path)?;
    if let Err(e) = std::fs::copy(&path, base_path(&path)) {
        remove_files(&path);
        return Err(e.into());
    }
    if let Err(e) = db.execute(
        "INSERT INTO _wasm_branches(id,parent_turn,session,label,state,base_schema_hash,path) VALUES(?,?,?,?,'active',?,?)",
        params![id, turn, session, label, base_schema, path.to_string_lossy().as_ref()],
    ) {
        remove_files(&path);
        return Err(e.into());
    }
    ACTIVE_PATHS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(path);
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
    let (path, _) = load_active(main_db, branch_id)?;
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

fn may_destroy(db: &Connection, session: &str, turn: i64, owner: &str) -> Result<bool> {
    Ok(owner == "cli" || crate::local::grants(db, session, turn)?.contains("destructive"))
}

fn apply_branch_changes(
    tx: &Connection,
    branch_db: &Connection,
    turn: i64,
    destructive: bool,
) -> Result<(usize, usize)> {
    let main_tabs: BTreeMap<String, String> = public_tables(tx)?.into_iter().collect();
    let branch_tabs: BTreeMap<String, String> = public_tables(branch_db)?.into_iter().collect();
    let mut table_names: BTreeSet<String> = main_tabs.keys().cloned().collect();
    table_names.extend(branch_tabs.keys().cloned());
    let denied = |name: &str| -> Result<()> {
        if destructive {
            Ok(())
        } else {
            Err(format!("branch commit changes or removes data in {name}; this turn needs --allow-destructive permission").into())
        }
    };
    let mut u = undo::Undo::new(tx, turn, destructive)?;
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
                denied(name)?;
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
                denied(name)?;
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
                if m_rows.iter().any(|(rowid, vals)| b_rows.get(rowid) != Some(vals)) {
                    denied(name)?;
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
    let (path, base_schema) = load_active(main_db, branch_id)?;
    let current_schema: String = main_db.scalar("SELECT digest FROM _replay_schema", [])?;
    if current_schema != base_schema {
        main_db.execute(
            "UPDATE _wasm_branches SET state='discarded', finished=unixepoch() WHERE id=?",
            [branch_id],
        )?;
        remove_files(&path);
        return Err("branch commit conflict: workspace schema changed".into());
    }
    let branch_db = store::connect(&path.to_string_lossy())?;
    let tx = if owner == "cli" {
        main_db.immediate()?
    } else {
        runtime::owned(main_db, session, owner)?
    };
    let destructive = may_destroy(&tx, session, turn, owner)?;
    let (sql_ops, fs_ops) = apply_branch_changes(&tx, &branch_db, turn, destructive)?;
    let summary = format!("sql:{sql_ops} fs:{fs_ops}");
    tx.execute(
        "UPDATE _wasm_branches SET state='committed', finished=unixepoch(), diff_summary=? WHERE id=?",
        params![summary, branch_id],
    )?;
    tx.commit()?;
    drop(branch_db);
    remove_files(&path);
    Ok(format!(
        "{{\"branch\":{},\"committed\":true,\"sql_ops\":{sql_ops},\"fs_ops\":{fs_ops}}}",
        deser_json::to_string(branch_id)?
    ))
}

pub fn merge_isolated(
    main_db: &mut Connection,
    branch_id: &str,
    turn: i64,
    destructive: bool,
) -> Result<(usize, usize)> {
    let (path, _) = load_active(main_db, branch_id)?;
    let result = apply_isolated(main_db, branch_id, turn, &path, destructive);
    if let Err(err) = &result {
        let _ = main_db.execute(
            "UPDATE _wasm_branches SET state='discarded', finished=unixepoch(), diff_summary=? WHERE id=?",
            params![format!("merge failed: {err}"), branch_id],
        );
    }
    remove_files(&path);
    result
}

fn apply_isolated(
    main_db: &mut Connection,
    branch_id: &str,
    turn: i64,
    path: &Path,
    destructive: bool,
) -> Result<(usize, usize)> {
    let base_db = store::connect(&base_path(path).to_string_lossy())?;
    let base_tables = snapshot_tables(&base_db)?;
    let base_fs = snapshot_fs(&base_db)?;
    drop(base_db);
    let branch_db = store::connect(&path.to_string_lossy())?;
    let branch_tables = snapshot_tables(&branch_db)?;
    let branch_fs = snapshot_fs(&branch_db)?;

    let mut changed_tables: BTreeSet<String> = BTreeSet::new();
    for name in base_tables.keys().chain(branch_tables.keys()) {
        if base_tables.get(name) != branch_tables.get(name) {
            changed_tables.insert(name.clone());
        }
    }
    let mut changed_paths: BTreeSet<String> = BTreeSet::new();
    for p in base_fs.keys().chain(branch_fs.keys()) {
        if base_fs.get(p) != branch_fs.get(p) {
            changed_paths.insert(p.clone());
        }
    }
    if changed_tables.is_empty() && changed_paths.is_empty() {
        main_db.execute(
            "UPDATE _wasm_branches SET state='committed', finished=unixepoch(), diff_summary='sql:0 fs:0' WHERE id=?",
            [branch_id],
        )?;
        return Ok((0, 0));
    }

    let tx = main_db.immediate()?;
    let main_tables = snapshot_tables(&tx)?;
    let main_fs = snapshot_fs(&tx)?;

    let mut table_row_plans: BTreeMap<String, Vec<RowAction>> = BTreeMap::new();
    let mut table_conflict: Option<String> = None;
    let mut file_conflict: Option<String> = None;
    for name in &changed_tables {
        match (
            base_tables.get(name),
            main_tables.get(name),
            branch_tables.get(name),
        ) {
            (Some(base_t), Some(main_t), Some(branch_t))
                if base_t.ddl == main_t.ddl && base_t.ddl == branch_t.ddl =>
            {
                let mut main_changed = BTreeSet::new();
                for rowid in base_t.rows.keys().chain(main_t.rows.keys()) {
                    if main_t.rows.get(rowid) != base_t.rows.get(rowid) {
                        main_changed.insert(*rowid);
                    }
                }
                let mut branch_changed = BTreeSet::new();
                for rowid in base_t.rows.keys().chain(branch_t.rows.keys()) {
                    if branch_t.rows.get(rowid) != base_t.rows.get(rowid) {
                        branch_changed.insert(*rowid);
                    }
                }
                let mut actions = Vec::new();
                let reassign = !base_t.explicit_pk && branch_changed.iter().any(|id| {
                    !base_t.rows.contains_key(id) && main_changed.contains(id)
                });
                for rowid in branch_changed {
                    let in_base = base_t.rows.contains_key(&rowid);
                    if in_base && main_changed.contains(&rowid) {
                        table_conflict = Some(format!("table {name} row {rowid}"));
                        break;
                    }
                    match branch_t.rows.get(&rowid) {
                        None => actions.push(RowAction::Delete(rowid)),
                        Some(vals) if in_base => actions.push(RowAction::Update(rowid, vals.clone())),
                        Some(vals) if reassign => actions.push(RowAction::Append(vals.clone())),
                        Some(_) if main_changed.contains(&rowid) => {
                            table_conflict = Some(format!("table {name} pk {rowid}"));
                            break;
                        }
                        Some(vals) => actions.push(RowAction::Insert(rowid, vals.clone())),
                    }
                }
                if table_conflict.is_some() {
                    break;
                }
                actions.sort_by_key(|action| match action {
                    RowAction::Delete(_) => 0,
                    RowAction::Update(..) => 1,
                    RowAction::Insert(..) | RowAction::Append(_) => 2,
                });
                table_row_plans.insert(name.clone(), actions);
            }
            _ => {
                if main_tables.get(name) != base_tables.get(name) {
                    table_conflict = Some(format!("table {name}"));
                    break;
                }
            }
        }
    }
    if table_conflict.is_none() {
        for p in &changed_paths {
            if main_fs.get(p) != base_fs.get(p) {
                file_conflict = Some(format!("path {p}"));
                break;
            }
        }
    }
    if !crate::wasm_policy::may_merge_branch(true, table_conflict.is_some(), file_conflict.is_some()) {
        drop(tx);
        let msg = table_conflict.or(file_conflict).unwrap_or_else(|| "denied".into());
        return Err(format!("branch merge conflict on {msg}").into());
    }

    let denied = |name: &str| -> Result<()> {
        if destructive {
            Ok(())
        } else {
            Err(format!("branch merge changes or removes data in {name}; this turn needs --allow-destructive permission").into())
        }
    };
    for (name, actions) in &table_row_plans {
        if actions
            .iter()
            .any(|a| matches!(a, RowAction::Delete(_) | RowAction::Update(..)))
        {
            denied(name)?;
        }
    }
    for name in &changed_tables {
        if !table_row_plans.contains_key(name) {
            match (main_tables.get(name), branch_tables.get(name)) {
                (Some(_), None) => denied(name)?,
                (Some(mt), Some(bt)) if mt.ddl != bt.ddl => denied(name)?,
                _ => {}
            }
        }
    }

    let mut u = undo::Undo::new(&tx, turn, destructive)?;
    let mut cover_list: Vec<String> = changed_tables
        .iter()
        .filter(|n| main_tables.contains_key(*n))
        .cloned()
        .collect();
    if !changed_paths.is_empty() {
        cover_list.push("fs_blobs".into());
        cover_list.push("fs_entries".into());
    }
    u.cover(&tx, &cover_list)?;

    let mut sql_ops = 0usize;
    for name in &changed_tables {
        let ident = undo::ident(name);
        if let Some(actions) = table_row_plans.get(name) {
            let bt = branch_tables.get(name).unwrap();
            let col_sql = bt.cols.iter().map(|c| undo::ident(c)).collect::<Vec<_>>().join(",");
            let insert_ph = vec!["?"; bt.cols.len() + 1].join(",");
            let append_ph = vec!["?"; bt.cols.len()].join(",");
            let insert_sql =
                format!("INSERT OR ABORT INTO {ident}(rowid,{col_sql}) VALUES({insert_ph})");
            let update_sql = format!("UPDATE OR ABORT {ident} SET ({col_sql})=({append_ph}) WHERE rowid=?");
            let append_sql = format!("INSERT OR ABORT INTO {ident}({col_sql}) VALUES({append_ph})");
            let del_sql = format!("DELETE FROM {ident} WHERE rowid=?");
            for act in actions {
                match act {
                    RowAction::Delete(rowid) => {
                        tx.execute(&del_sql, [rowid])?;
                    }
                    RowAction::Update(rowid, vals) => {
                        let id = Value::Integer(*rowid);
                        let params = vals.iter().chain(std::iter::once(&id));
                        tx.execute(&update_sql, rusqlite::params_from_iter(params))?;
                    }
                    RowAction::Insert(rowid, vals) => {
                        let mut p = Vec::with_capacity(vals.len() + 1);
                        p.push(Value::Integer(*rowid));
                        p.extend(vals.iter().cloned());
                        tx.execute(&insert_sql, rusqlite::params_from_iter(p))?;
                    }
                    RowAction::Append(vals) => {
                        tx.execute(&append_sql, rusqlite::params_from_iter(vals.iter().cloned()))?;
                    }
                }
                sql_ops += 1;
            }
            continue;
        }
        match (main_tables.get(name), branch_tables.get(name)) {
            (Some(_), None) => {
                tx.execute_batch(&format!("DROP TABLE {ident}"))?;
                sql_ops += 1;
            }
            (None, Some(bt)) => {
                tx.execute_batch(&bt.ddl)?;
                tx.execute(
                    "INSERT INTO _undo(turn,sql) VALUES(?,?)",
                    params![turn, format!("DROP TABLE IF EXISTS {ident}")],
                )?;
                let col_sql = bt.cols.iter().map(|c| undo::ident(c)).collect::<Vec<_>>().join(",");
                let placeholders = vec!["?"; bt.cols.len() + 1].join(",");
                let ins = format!("INSERT INTO {ident}(rowid,{col_sql}) VALUES({placeholders})");
                for (rowid, vals) in &bt.rows {
                    let mut p = Vec::with_capacity(vals.len() + 1);
                    p.push(Value::Integer(*rowid));
                    p.extend(vals.iter().cloned());
                    tx.execute(&ins, rusqlite::params_from_iter(p))?;
                    sql_ops += 1;
                }
            }
            (Some(mt), Some(bt)) if mt.ddl != bt.ddl => {
                tx.execute_batch(&format!("DROP TABLE {ident}"))?;
                tx.execute_batch(&bt.ddl)?;
                let col_sql = bt.cols.iter().map(|c| undo::ident(c)).collect::<Vec<_>>().join(",");
                let placeholders = vec!["?"; bt.cols.len() + 1].join(",");
                let ins = format!("INSERT INTO {ident}(rowid,{col_sql}) VALUES({placeholders})");
                for (rowid, vals) in &bt.rows {
                    let mut p = Vec::with_capacity(vals.len() + 1);
                    p.push(Value::Integer(*rowid));
                    p.extend(vals.iter().cloned());
                    tx.execute(&ins, rusqlite::params_from_iter(p))?;
                    sql_ops += 1;
                }
            }
            _ => {}
        }
    }

    let mut fs_ops = 0usize;
    if !changed_paths.is_empty() {
        let mut needed_shas: BTreeSet<String> = BTreeSet::new();
        for p in &changed_paths {
            if let Some((_, Some(sha), _, _)) = branch_fs.get(p) {
                needed_shas.insert(sha.clone());
            }
        }
        for sha in &needed_shas {
            if let Some((size, data)) = branch_db
                .prepare("SELECT size, data FROM fs_blobs WHERE sha256=?")?
                .query_row([sha], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))
                .optional()?
            {
                tx.execute(
                    "INSERT OR IGNORE INTO fs_blobs(sha256,size,data) VALUES(?,?,?)",
                    params![sha, size, data],
                )?;
            }
        }
        let mut del_paths = Vec::new();
        for p in &changed_paths {
            match branch_fs.get(p) {
                Some((kind, sha, mode, size)) => {
                    if main_fs.contains_key(p) {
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
                None => del_paths.push(p.clone()),
            }
        }
        del_paths.sort_by(|a, b| b.len().cmp(&a.len()));
        for p in del_paths {
            tx.execute("DELETE FROM fs_entries WHERE path=?", [p])?;
            fs_ops += 1;
        }
    }
    u.reset(&tx)?;
    let summary = format!("sql:{sql_ops} fs:{fs_ops}");
    tx.execute(
        "UPDATE _wasm_branches SET state='committed', finished=unixepoch(), diff_summary=? WHERE id=?",
        params![summary, branch_id],
    )?;
    tx.commit()?;
    Ok((sql_ops, fs_ops))
}

pub fn verify_branch_sql(branch_db: &mut Connection, turn: i64, verify_sql: &str) -> Result<()> {
    let v_out = sandbox::run(
        branch_db,
        turn,
        verify_sql,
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
    let passed = v_out
        .lines()
        .last()
        .map(|s| {
            let t = s.trim();
            t != "0"
                && !t.eq_ignore_ascii_case("false")
                && !t.eq_ignore_ascii_case("null")
                && !t.eq_ignore_ascii_case("(no rows)")
        })
        .unwrap_or(false);
    if !passed {
        return Err(format!("verification returned false: {v_out}").into());
    }
    Ok(())
}

pub fn discard(main_db: &Connection, branch_id: &str) -> Result<String> {
    let path: Option<String> = main_db
        .scalar("SELECT path FROM _wasm_branches WHERE id=?", [branch_id])
        .optional()?
        .flatten();
    main_db.execute(
        "UPDATE _wasm_branches SET state='discarded', finished=unixepoch() WHERE id=? AND state='active'",
        [branch_id],
    )?;
    if let Some(p) = path {
        remove_files(Path::new(&p));
    }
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
    let destructive = may_destroy(main_db, session, turn, owner)?;
    let mut handles = Vec::with_capacity(candidates.len());
    for (idx, c) in candidates.iter().enumerate() {
        let id = fork(main_db, session, turn, &c.label)?;
        let path = branch_path(main_db, &id)?;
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
                                destructive,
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
                    verify_branch_sql(&mut bdb, turn, &cand.verify_sql)?;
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
        return Err("usage: walnut wasm branch <list|fork|exec|diff|commit|discard|race> ...".into());
    };
    match sub.as_str() {
        "list" if rest.is_empty() => {
            crate::terminal::Output::Table.show(
                db,
                "SELECT id, label, state, parent_turn, diff_summary FROM _wasm_branches ORDER BY rowid DESC LIMIT 50",
                [],
            )?;
        }
        "fork" if rest.len() == 1 => {
            println!("{}", fork(db, "cli", 0, &rest[0])?);
        }
        "exec" if rest.len() == 3 => {
            let (path, _) = load_active(db, &rest[0])?;
            let lang = &rest[1];
            let code = if Path::new(&rest[2]).exists() {
                std::fs::read_to_string(&rest[2])?
            } else {
                rest[2].clone()
            };
            let mut bdb = store::connect(&path.to_string_lossy())?;
            let out = match lang.as_str() {
                "sql" | "reads" => {
                    let policy = Policy {
                        replay: false,
                        destructive: true,
                        delivery: false,
                        reads: lang == "reads",
                        max_rows: 100,
                        max_chars: 16000,
                        timeout: Duration::from_secs(5),
                    };
                    bdb.execute_batch("BEGIN IMMEDIATE")?;
                    let res = sandbox::run(&mut bdb, 0, &code, policy, None)?;
                    bdb.execute_batch("COMMIT")?;
                    res
                }
                _ => crate::wasm::runtime::run_in_branch(&mut bdb, "cli", 0, "branch-cli", lang, &code)?,
            };
            println!("{out}");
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
            let raw = if Path::new(&rest[0]).exists() {
                std::fs::read_to_string(&rest[0])?
            } else {
                rest[0].clone()
            };
            let candidates: Vec<Candidate> = deser_json::from_str(&raw)?;
            println!("{}", race_candidates(db, "cli", 0, "cli", &candidates)?);
        }
        _ => return Err("usage: walnut wasm branch <list|fork|exec|diff|commit|discard|race> ...".into()),
    }
    Ok(())
}
