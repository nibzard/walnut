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

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum KeyPart {
    Integer(i64),
    Text(String),
    Blob(Vec<u8>),
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum RowKey {
    Id(i64),
    Primary(Vec<KeyPart>),
}

impl std::fmt::Display for RowKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Id(id) => write!(f, "{id}"),
            Self::Primary(_) => f.write_str("with matching primary key"),
        }
    }
}

#[derive(Clone, PartialEq)]
struct TableSnap {
    ddl: String,
    cols: Vec<String>,
    explicit_pk: bool,
    primary: Vec<usize>,
    rows: BTreeMap<RowKey, Vec<Value>>,
}

impl TableSnap {
    fn insert(
        &self,
        db: &Connection,
        ident: &str,
        key: Option<&RowKey>,
        values: &[Value],
    ) -> Result<()> {
        let mut cols = self.cols.iter().map(|c| undo::ident(c)).collect::<Vec<_>>();
        let mut params = Vec::with_capacity(cols.len() + 1);
        let id;
        if let Some(RowKey::Id(rowid)) = key {
            cols.insert(0, "rowid".into());
            id = Value::Integer(*rowid);
            params.push(&id);
        }
        params.extend(values);
        let sql = format!(
            "INSERT OR ABORT INTO {ident}({}) VALUES({})",
            cols.join(","),
            vec!["?"; cols.len()].join(",")
        );
        db.prepare_cached(&sql)?
            .execute(rusqlite::params_from_iter(params))?;
        Ok(())
    }

    fn key_values<'a>(&'a self, key: &RowKey, id: &'a Value) -> Vec<&'a Value> {
        if self.primary.is_empty() {
            vec![id]
        } else {
            self.primary.iter().map(|i| &self.rows[key][*i]).collect()
        }
    }
}

enum RowAction {
    Delete(RowKey),
    Update(RowKey, Vec<Value>),
    Insert(RowKey, Vec<Value>),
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
    let (path, base_schema, state): (Option<String>, String, String) = main_db
        .query_row(
            "SELECT path, base_schema_hash, state FROM _wasm_branches WHERE id=?",
            [branch_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| format!("unknown branch {branch_id}"))?;
    if state != "active" {
        return Err(format!("branch {branch_id} is already {state}").into());
    }
    let path = PathBuf::from(path.ok_or("branch has no workspace file")?);
    if !path.exists() {
        return Err("branch workspace file is missing".into());
    }
    Ok((path, base_schema))
}

fn snapshot_tables(db: &Connection) -> Result<BTreeMap<String, TableSnap>> {
    let mut map = BTreeMap::new();
    for (name, ddl) in public_tables(db)? {
        map.insert(name.clone(), table_rows(db, &name, ddl)?);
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

pub struct Prepared {
    pub id: String,
    path: PathBuf,
    base_schema: String,
}

fn sweep(db: &Connection, dir: &Path) -> Result<()> {
    for path in db.column::<String>(
        "SELECT path FROM _wasm_branches WHERE state<>'active' AND path IS NOT NULL",
        [],
    )? {
        let path = PathBuf::from(path);
        if path.exists() || base_path(&path).exists() {
            remove_files(&path);
        }
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let Some(id) = name.strip_suffix(".db").filter(|id| !id.contains('.')) else {
            continue;
        };
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() > 600);
        if old
            && !db.scalar::<bool>(
                "SELECT EXISTS(SELECT 1 FROM _wasm_branches WHERE id=?)",
                [id],
            )?
        {
            remove_files(&path);
        }
    }
    Ok(())
}

pub fn prepare(db: &Connection) -> Result<Prepared> {
    sweep(db, &branch_dir(db)?)?;
    let base_schema: String = db.scalar("SELECT digest FROM _replay_schema", [])?;
    let id: String = db.scalar("SELECT lower(hex(randomblob(8)))", [])?;
    let path = branch_dir(db)?.join(format!("{id}.db"));
    clone_db_to_path(db, &path)?;
    if let Err(e) = std::fs::copy(&path, base_path(&path)) {
        remove_files(&path);
        return Err(e.into());
    }
    Ok(Prepared {
        id,
        path,
        base_schema,
    })
}

pub fn register(
    tx: &Connection,
    prepared: &Prepared,
    session: &str,
    turn: i64,
    label: &str,
) -> Result<()> {
    tx.execute(
        "INSERT INTO _wasm_branches(id,parent_turn,session,label,state,base_schema_hash,path) VALUES(?,?,?,?,'active',?,?)",
        params![prepared.id, turn, session, label, prepared.base_schema, prepared.path.to_string_lossy().as_ref()],
    )?;
    ACTIVE_PATHS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(prepared.path.clone());
    Ok(())
}

pub fn abandon(prepared: Prepared) {
    remove_files(&prepared.path);
}

pub fn fork(db: &Connection, session: &str, turn: i64, label: &str) -> Result<String> {
    let prepared = prepare(db)?;
    if let Err(e) = register(db, &prepared, session, turn, label) {
        abandon(prepared);
        return Err(e);
    }
    Ok(prepared.id)
}

pub fn tidy(db: &Connection, branch_id: &str) -> Result<()> {
    if let Some((Some(path), state)) = db
        .tuple::<(Option<String>, String)>(
            "SELECT path,state FROM _wasm_branches WHERE id=?",
            [branch_id],
        )
        .optional()?
        && state != "active"
    {
        remove_files(Path::new(&path));
    }
    Ok(())
}

fn close(
    db: &Connection,
    branch_id: &str,
    summary: Option<&str>,
) -> Result<(usize, Option<(Option<String>, String)>)> {
    let changed = db.execute(
        "UPDATE _wasm_branches SET state='discarded', finished=unixepoch(), diff_summary=coalesce(?2,diff_summary) WHERE id=?1 AND state='active'",
        params![branch_id, summary],
    )?;
    tidy(db, branch_id)?;
    let row = db
        .tuple::<(Option<String>, String)>(
            "SELECT path,state FROM _wasm_branches WHERE id=?",
            [branch_id],
        )
        .optional()?;
    Ok((changed, row))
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

fn table_rows(db: &Connection, table: &str, ddl: String) -> Result<TableSnap> {
    let cols = db.column::<String>(
        "SELECT name FROM pragma_table_info(?) ORDER BY cid",
        [table],
    )?;
    let ident = undo::ident(table);
    let without: bool = db.scalar(
        "SELECT wr FROM pragma_table_list WHERE schema='main' AND name=?",
        [table],
    )?;
    let mut primary = db
        .column::<u32>(
            "SELECT cid FROM pragma_table_info(?) WHERE pk>0 ORDER BY pk",
            [table],
        )?
        .into_iter()
        .map(|n| n as usize)
        .collect::<Vec<_>>();
    let explicit_pk = !primary.is_empty();
    if without {
        if !explicit_pk || db.scalar::<bool>("SELECT EXISTS(SELECT 1 FROM pragma_index_list(?1) i, pragma_index_xinfo(i.name) x WHERE i.origin='pk' AND x.key AND x.coll!='BINARY' COLLATE NOCASE)",[table])? {
            return Err(format!("cannot merge table {table}: unsupported primary key collation").into());
        }
    } else {
        primary.clear();
        if cols.iter().any(|c| c.eq_ignore_ascii_case("rowid")) {
            return Err(format!("cannot merge table {table}: column shadows rowid").into());
        }
    }
    let col_list = cols
        .iter()
        .map(|c| undo::ident(c))
        .collect::<Vec<_>>()
        .join(",");
    let prefix = if without { "" } else { "rowid," };
    let mut stmt = db.prepare(&format!("SELECT {prefix}{col_list} FROM {ident}"))?;
    let mut rows = BTreeMap::new();
    let mut q = stmt.query([])?;
    while let Some(r) = q.next()? {
        let mut vals = Vec::with_capacity(cols.len());
        for i in 0..cols.len() {
            vals.push(r.get::<_, Value>(i + usize::from(!without))?);
        }
        let key = if without {
            let mut parts = Vec::with_capacity(primary.len());
            for i in &primary {
                parts.push(match &vals[*i] {
                    Value::Integer(v) => KeyPart::Integer(*v),
                    Value::Text(v) => KeyPart::Text(v.clone()),
                    Value::Blob(v) => KeyPart::Blob(v.clone()),
                    _ => {
                        return Err(format!(
                            "cannot merge table {table}: unsupported primary key type"
                        )
                        .into());
                    }
                });
            }
            RowKey::Primary(parts)
        } else {
            RowKey::Id(r.get(0)?)
        };
        if rows.insert(key, vals).is_some() {
            return Err(format!("cannot merge table {table}: ambiguous row identity").into());
        }
    }
    Ok(TableSnap {
        ddl,
        cols,
        explicit_pk,
        primary,
        rows,
    })
}

fn diff_summary(
    main_db: &Connection,
    branch_db: &Connection,
) -> Result<(Vec<String>, Vec<String>, Vec<String>)> {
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
        let m_rows = table_rows(main_db, name, ddl.clone())?;
        let b_rows = table_rows(branch_db, name, ddl.clone())?;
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
    let base_db = open_base(&path)?;
    let (fs_changed, sql_tables, dropped_tables) = diff_summary(&base_db, &branch_db)?;
    let before = indexes(&base_db)?;
    let after = indexes(&branch_db)?;
    let changed_indexes: BTreeSet<_> = before
        .keys()
        .chain(after.keys())
        .filter(|name| before.get(*name) != after.get(*name))
        .collect();
    Ok(main_db.scalar(
        "SELECT json_object('branch',?1,'fs_changed',json(?2),'sql_tables',json(?3),'dropped_tables',json(?4),'indexes',json(?5))",
        params![
            branch_id,
            deser_json::to_string(&fs_changed)?,
            deser_json::to_string(&sql_tables)?,
            deser_json::to_string(&dropped_tables)?,
            deser_json::to_string(&changed_indexes)?,
        ],
    )?)
}

fn may_destroy(db: &Connection, session: &str, turn: i64, owner: &str) -> Result<bool> {
    Ok(owner == "cli" || crate::local::grants(db, session, turn)?.contains("destructive"))
}

pub fn commit(
    main_db: &mut Connection,
    branch_id: &str,
    session: &str,
    turn: i64,
    owner: &str,
) -> Result<String> {
    let (path, _) = load_active(main_db, branch_id)?;
    let (sql_ops, fs_ops) = merge_changes(
        main_db,
        branch_id,
        turn,
        &path,
        MergeAccess::Caller(session, owner),
    )?;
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
    finish: &dyn Fn(&Connection) -> Result<()>,
) -> Result<(usize, usize)> {
    let (path, _) = load_active(main_db, branch_id)?;
    let result = merge_changes(
        main_db,
        branch_id,
        turn,
        &path,
        MergeAccess::Team(destructive, finish),
    );
    match &result {
        Ok(_) => remove_files(&path),
        Err(err) => {
            close(main_db, branch_id, Some(&format!("merge failed: {err}")))?;
        }
    }
    result
}

enum MergeAccess<'a> {
    Caller(&'a str, &'a str),
    Team(bool, &'a dyn Fn(&Connection) -> Result<()>),
}

fn open_base(path: &Path) -> Result<Connection> {
    let base = base_path(path);
    if !base.is_file() {
        return Err("branch base snapshot is missing".into());
    }
    store::connect(&base.to_string_lossy())
}

fn indexes(db: &Connection) -> Result<BTreeMap<String, (String, String)>> {
    Ok(db
        .tuples::<(String, String, String)>(
            "SELECT name,tbl_name,sql FROM sqlite_schema WHERE type='index'
         AND sql IS NOT NULL AND tbl_name NOT GLOB '_*' AND tbl_name NOT GLOB 'sqlite_*'",
            [],
        )?
        .into_iter()
        .map(|(name, table, sql)| (name, (table, sql)))
        .collect())
}

fn merge_changes(
    main_db: &mut Connection,
    branch_id: &str,
    turn: i64,
    path: &Path,
    access: MergeAccess<'_>,
) -> Result<(usize, usize)> {
    let base_db = open_base(path)?;
    let base_tables = snapshot_tables(&base_db)?;
    let base_fs = snapshot_fs(&base_db)?;
    let base_indexes = indexes(&base_db)?;
    let branch_db = store::connect(&path.to_string_lossy())?;
    let branch_db = branch_db.unchecked_transaction()?;
    let other_schema = "SELECT type,name,sql FROM sqlite_schema
                        WHERE type IN ('view','trigger') AND name NOT GLOB '_*'
                        ORDER BY type,name";
    if base_db.tuples::<(String, String, String)>(other_schema, [])?
        != branch_db.tuples::<(String, String, String)>(other_schema, [])?
    {
        return Err("branch merge does not support changes to views or triggers".into());
    }
    drop(base_db);
    let branch_indexes = indexes(&branch_db)?;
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
    let tx = match access {
        MergeAccess::Caller(session, owner) if owner != "cli" => {
            runtime::owned(main_db, session, owner)?
        }
        _ => main_db.immediate()?,
    };
    tx.execute_batch("PRAGMA defer_foreign_keys=ON")?;
    let destructive = match access {
        MergeAccess::Caller(session, owner) => may_destroy(&tx, session, turn, owner)?,
        MergeAccess::Team(allowed, _) => allowed,
    };
    let (_, base_schema) = load_active(&tx, branch_id)?;
    if matches!(access, MergeAccess::Caller(..))
        && tx.scalar::<String>("SELECT digest FROM _replay_schema", [])? != base_schema
    {
        return Err("branch commit conflict: workspace schema changed".into());
    }
    let main_indexes = indexes(&tx)?;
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
                        main_changed.insert(rowid.clone());
                    }
                }
                let mut branch_changed = BTreeSet::new();
                for rowid in base_t.rows.keys().chain(branch_t.rows.keys()) {
                    if branch_t.rows.get(rowid) != base_t.rows.get(rowid) {
                        branch_changed.insert(rowid.clone());
                    }
                }
                let mut actions = Vec::new();
                let reassign = !base_t.explicit_pk
                    && branch_changed
                        .iter()
                        .any(|id| !base_t.rows.contains_key(id) && main_changed.contains(id));
                for rowid in branch_changed {
                    let in_base = base_t.rows.contains_key(&rowid);
                    if in_base && main_changed.contains(&rowid) {
                        table_conflict = Some(format!("table {name} row {rowid}"));
                        break;
                    }
                    match branch_t.rows.get(&rowid) {
                        None => actions.push(RowAction::Delete(rowid)),
                        Some(vals) if in_base => {
                            actions.push(RowAction::Update(rowid, vals.clone()))
                        }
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
    if !crate::wasm_policy::may_merge_branch(
        true,
        table_conflict.is_some(),
        file_conflict.is_some(),
    ) {
        drop(tx);
        let msg = table_conflict
            .or(file_conflict)
            .unwrap_or_else(|| "denied".into());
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

    let mut changed_indexes = BTreeSet::new();
    for name in base_indexes
        .keys()
        .chain(branch_indexes.keys())
        .chain(main_indexes.keys())
    {
        let before = base_indexes.get(name);
        let after = branch_indexes.get(name);
        let current = main_indexes.get(name);
        let rebuilt = current.is_some_and(|(table, _)| {
            changed_tables.contains(table) && !table_row_plans.contains_key(table)
        });
        if before == after && !rebuilt {
            continue;
        }
        if current != before {
            return Err(format!("branch merge conflict on index {name}").into());
        }
        if before.is_some() {
            denied(name)?;
        }
        changed_indexes.insert(name);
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
    for name in &changed_indexes {
        if let Some((_, ddl)) = main_indexes.get(*name) {
            tx.execute(&format!("DROP INDEX {}", undo::ident(name)), [])?;
            tx.execute(
                "INSERT INTO _undo(turn,sql) VALUES(?,?)",
                params![turn, ddl],
            )?;
            sql_ops += 1;
        }
    }
    for name in &changed_tables {
        let ident = undo::ident(name);
        if let Some(actions) = table_row_plans.get(name) {
            let bt = branch_tables.get(name).unwrap();
            let col_sql = bt
                .cols
                .iter()
                .map(|c| undo::ident(c))
                .collect::<Vec<_>>()
                .join(",");
            let base = &base_tables[name];
            let predicate = if base.primary.is_empty() {
                "rowid=?".into()
            } else {
                base.primary
                    .iter()
                    .map(|i| format!("{}=?", undo::ident(&base.cols[*i])))
                    .collect::<Vec<_>>()
                    .join(" AND ")
            };
            let placeholders = vec!["?"; bt.cols.len()].join(",");
            let update_sql = format!(
                "UPDATE OR ABORT {ident} SET ({col_sql})=({placeholders}) WHERE {predicate}"
            );
            let del_sql = format!("DELETE FROM {ident} WHERE {predicate}");
            for act in actions {
                match act {
                    RowAction::Delete(key) | RowAction::Update(key, _) => {
                        let id = match key {
                            RowKey::Id(id) => Value::Integer(*id),
                            _ => Value::Null,
                        };
                        let keys = base.key_values(key, &id);
                        let changed = if let RowAction::Update(_, vals) = act {
                            tx.execute(
                                &update_sql,
                                rusqlite::params_from_iter(vals.iter().chain(keys)),
                            )?
                        } else {
                            tx.execute(&del_sql, rusqlite::params_from_iter(keys))?
                        };
                        if changed != 1 {
                            return Err(format!("branch merge conflict on table {name}").into());
                        }
                    }
                    RowAction::Insert(key, vals) => bt.insert(&tx, &ident, Some(key), vals)?,
                    RowAction::Append(vals) => bt.insert(&tx, &ident, None, vals)?,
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
                for (key, vals) in &bt.rows {
                    bt.insert(&tx, &ident, Some(key), vals)?;
                    sql_ops += 1;
                }
            }
            (Some(mt), Some(bt)) if mt.ddl != bt.ddl => {
                tx.execute_batch(&format!("DROP TABLE {ident}"))?;
                tx.execute_batch(&bt.ddl)?;
                for (key, vals) in &bt.rows {
                    bt.insert(&tx, &ident, Some(key), vals)?;
                    sql_ops += 1;
                }
            }
            _ => {}
        }
    }

    for name in changed_indexes {
        if let Some((_, ddl)) = branch_indexes.get(name) {
            tx.execute(ddl, [])?;
            tx.execute(
                "INSERT INTO _undo(turn,sql) VALUES(?,?)",
                params![turn, format!("DROP INDEX IF EXISTS {}", undo::ident(name))],
            )?;
            sql_ops += 1;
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
                .query_row([sha], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
                })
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
        del_paths.sort_by_key(|p| std::cmp::Reverse(p.len()));
        for p in del_paths {
            tx.execute("DELETE FROM fs_entries WHERE path=?", [p])?;
            fs_ops += 1;
        }
    }
    u.reset(&tx)?;
    let summary = format!("sql:{sql_ops} fs:{fs_ops}");
    if tx.execute(
        "UPDATE _wasm_branches SET state='committed', finished=unixepoch(), diff_summary=? WHERE id=? AND state='active'",
        params![summary, branch_id],
    )? != 1
    {
        return Err("branch closed during the merge".into());
    }
    if let MergeAccess::Team(_, finish) = access {
        finish(&tx)?;
    }
    tx.commit()?;
    Ok((sql_ops, fs_ops))
}

pub fn verify_branch_sql(branch_db: &mut Connection, turn: i64, verify_sql: &str) -> Result<()> {
    sandbox::verify(branch_db, turn, verify_sql)
}

pub fn discard(main_db: &Connection, branch_id: &str) -> Result<String> {
    match close(main_db, branch_id, None)? {
        (_, None) => Err(format!("unknown branch {branch_id}").into()),
        (0, Some((_, state))) => Err(format!("branch {branch_id} is already {state}").into()),
        _ => Ok(format!(
            "{{\"branch\":{},\"discarded\":true}}",
            deser_json::to_string(branch_id)?
        )),
    }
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
                        "wat" | "wasm" | "wasi" | "python" => {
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
            commit_info = Some(commit(main_db, &outcome.branch_id, session, turn, owner));
            if matches!(commit_info, Some(Err(_))) {
                let _ = discard(main_db, &outcome.branch_id);
            }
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
    if let Some(info) = commit_info.transpose()? {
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
        return Err(
            "usage: walnut wasm branch <list|fork|exec|diff|commit|discard|race> ...".into(),
        );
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
                _ => {
                    let call_id: String =
                        bdb.scalar("SELECT 'branch-cli-' || hex(randomblob(16))", [])?;
                    crate::wasm::runtime::run_in_branch(&mut bdb, "cli", 0, &call_id, lang, &code)?
                }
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
        _ => {
            return Err(
                "usage: walnut wasm branch <list|fork|exec|diff|commit|discard|race> ...".into(),
            );
        }
    }
    Ok(())
}
