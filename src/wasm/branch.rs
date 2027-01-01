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

fn idents(cols: &[String]) -> Vec<String> {
    cols.iter().map(|c| undo::ident(c)).collect()
}

fn rowid_alias(cols: &[String]) -> Option<&'static str> {
    ["rowid", "_rowid_", "oid"]
        .into_iter()
        .find(|alias| !cols.iter().any(|c| c.eq_ignore_ascii_case(alias)))
}

#[derive(Clone, PartialEq)]
struct TableSnap {
    ddl: String,
    cols: Vec<String>,
    explicit_pk: bool,
    primary: Vec<usize>,
    rows: BTreeMap<RowKey, Vec<Value>>,
    unit: Option<String>,
    unsupported: Option<(String, String)>,
}

impl TableSnap {
    fn insert(
        &self,
        db: &Connection,
        ident: &str,
        key: Option<&RowKey>,
        values: &[Value],
    ) -> Result<()> {
        let mut cols = idents(&self.cols);
        let mut params = Vec::with_capacity(cols.len() + 1);
        let id;
        if let Some(RowKey::Id(rowid)) = key {
            cols.insert(0, self.rowid().into());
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

    fn rowid(&self) -> &'static str {
        rowid_alias(&self.cols).unwrap_or("rowid")
    }

    fn populate(&self, db: &Connection, ident: &str) -> Result<usize> {
        for (key, vals) in &self.rows {
            self.insert(db, ident, Some(key), vals)?;
        }
        Ok(self.rows.len())
    }

    fn replace(&self, db: &Connection, ident: &str) -> Result<usize> {
        Ok(db.execute(&format!("DELETE FROM {ident}"), [])? + self.populate(db, ident)?)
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

fn branch_dir(db: &Connection) -> PathBuf {
    match db.path().filter(|p| !p.is_empty()) {
        Some(p) => Path::new(p)
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join(".walnut-branches"),
        None => std::env::temp_dir().join("walnut-branches"),
    }
}

fn branch_file(db: &Connection, id: &str) -> Option<PathBuf> {
    (id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| branch_dir(db).join(format!("{id}.db")))
}

fn owner_mark(db: &Connection) -> String {
    crate::sha256(db.path().unwrap_or_default())[..8].to_owned()
}

fn base_path(path: &Path) -> PathBuf {
    path.with_extension("base.db")
}

fn remove_files(path: &Path) {
    crate::store::lock(&ACTIVE_PATHS).remove(path);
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
    crate::store::lock(&ACTIVE_PATHS).contains(p)
}

fn load_active(main_db: &Connection, branch_id: &str) -> Result<(PathBuf, String)> {
    let unknown = || format!("unknown branch {branch_id}");
    let path = branch_file(main_db, branch_id).ok_or_else(unknown)?;
    let (base_schema, state) = main_db
        .tuple::<(String, String)>(
            "SELECT base_schema_hash, state FROM _wasm_branches WHERE id=?",
            [branch_id],
        )
        .optional()?
        .ok_or_else(unknown)?;
    if state != "active" {
        return Err(format!("branch {branch_id} is already {state}").into());
    }
    if !path.exists() {
        return Err("branch workspace file is missing".into());
    }
    Ok((path, base_schema))
}

fn snapshot_tables(db: &Connection) -> Result<BTreeMap<String, TableSnap>> {
    let tables = public_tables(db)?;
    let vtabs: Vec<&str> = tables
        .iter()
        .filter(|(_, ddl)| ddl.starts_with("CREATE VIRTUAL TABLE"))
        .map(|(name, _)| name.as_str())
        .collect();
    let shadow = |name: &str, vtab: &str| {
        !vtabs.contains(&name)
            && name.starts_with(vtab)
            && name.as_bytes().get(vtab.len()) == Some(&b'_')
    };
    let mut map = BTreeMap::new();
    for (name, ddl) in &tables {
        let unit = if vtabs.contains(&name.as_str()) {
            tables
                .iter()
                .any(|(other, _)| shadow(other.as_str(), name))
                .then(|| name.clone())
        } else {
            vtabs
                .iter()
                .rev()
                .copied()
                .find(|vtab| shadow(name, vtab))
                .map(str::to_string)
        };
        map.insert(name.clone(), table_rows(db, name, ddl.clone(), unit)?);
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

fn clone_db_to_path(
    db: &Connection,
    dst_path: &Path,
    setup: impl FnOnce(&Connection) -> Result<()>,
) -> Result<()> {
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
    dst.execute("DELETE FROM _runs", [])?;
    setup(&dst)
}

pub struct Prepared {
    pub id: String,
    pub path: PathBuf,
    base_schema: String,
}

fn sweep(db: &Connection, dir: &Path) -> Result<()> {
    for id in db.column::<String>("SELECT id FROM _wasm_branches WHERE state<>'active'", [])? {
        let Some(path) = branch_file(db, &id) else {
            continue;
        };
        if path.exists() || base_path(&path).exists() {
            remove_files(&path);
        }
    }
    let mark = owner_mark(db);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let Some(id) = name.strip_suffix(".db").filter(|id| id.ends_with(&mark)) else {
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
    prepare_with(db, |_| Ok(()))
}

pub fn prepare_with(
    db: &Connection,
    setup: impl FnOnce(&Connection) -> Result<()>,
) -> Result<Prepared> {
    let dir = branch_dir(db);
    sweep(db, &dir)?;
    std::fs::create_dir_all(&dir)?;
    let base_schema: String = db.scalar("SELECT digest FROM _replay_schema", [])?;
    let id: String = db.scalar("SELECT lower(hex(randomblob(4)))||?", [owner_mark(db)])?;
    let path = dir.join(format!("{id}.db"));
    if let Err(e) = clone_db_to_path(db, &path, setup) {
        remove_files(&path);
        return Err(e);
    }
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
    crate::store::lock(&ACTIVE_PATHS).insert(prepared.path.clone());
    Ok(())
}

pub fn abandon(prepared: Prepared) {
    remove_files(&prepared.path);
}

pub fn fork(db: &Connection, session: &str, turn: i64, label: &str) -> Result<Prepared> {
    let prepared = prepare(db)?;
    if let Err(e) = register(db, &prepared, session, turn, label) {
        abandon(prepared);
        return Err(e);
    }
    Ok(prepared)
}

pub fn tidy(db: &Connection, branch_id: &str) -> Result<Option<String>> {
    let Some(path) = branch_file(db, branch_id) else {
        return Ok(None);
    };
    let state: Option<String> = db
        .scalar("SELECT state FROM _wasm_branches WHERE id=?", [branch_id])
        .optional()?;
    if state.as_deref().is_some_and(|state| state != "active") {
        remove_files(&path);
    }
    Ok(state)
}

fn close(
    db: &Connection,
    branch_id: &str,
    summary: Option<&str>,
) -> Result<(usize, Option<String>)> {
    let changed = db.execute(
        "UPDATE _wasm_branches SET state='discarded', finished=unixepoch(), diff_summary=coalesce(?2,diff_summary) WHERE id=?1 AND state='active'",
        params![branch_id, summary],
    )?;
    Ok((changed, tidy(db, branch_id)?))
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

fn unkeyed(
    db: &Connection,
    table: &str,
    cols: &[String],
    ddl: String,
    unit: Option<String>,
    reason: &str,
) -> Result<TableSnap> {
    let text = idents(cols)
        .iter()
        .map(|c| format!("quote({c})"))
        .collect::<Vec<_>>()
        .join("||char(31)||");
    let sql = format!("SELECT {text} FROM {}", undo::ident(table));
    let mut lines = db.column::<String>(sql.as_str(), [])?;
    lines.sort();
    Ok(TableSnap {
        ddl,
        cols: cols.to_vec(),
        explicit_pk: false,
        primary: Vec::new(),
        rows: BTreeMap::new(),
        unit,
        unsupported: Some((reason.to_string(), crate::sha256(lines.join("\n")))),
    })
}

fn table_rows(
    db: &Connection,
    table: &str,
    ddl: String,
    unit: Option<String>,
) -> Result<TableSnap> {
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
            return unkeyed(db, table, &cols, ddl, unit, "unsupported primary key collation");
        }
    } else {
        primary.clear();
        if rowid_alias(&cols).is_none() {
            return unkeyed(
                db,
                table,
                &cols,
                ddl,
                unit,
                "every rowid alias is a column name",
            );
        }
    }
    let alias = rowid_alias(&cols).filter(|_| !without);
    let col_list = idents(&cols).join(",");
    let prefix = alias.map_or(String::new(), |alias| format!("{alias},"));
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
                match &vals[*i] {
                    Value::Integer(v) => parts.push(KeyPart::Integer(*v)),
                    Value::Text(v) => parts.push(KeyPart::Text(v.clone())),
                    Value::Blob(v) => parts.push(KeyPart::Blob(v.clone())),
                    _ => {
                        return unkeyed(
                            db,
                            table,
                            &cols,
                            ddl,
                            unit,
                            "unsupported primary key type",
                        );
                    }
                }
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
        unit,
        unsupported: None,
    })
}

fn diff_summary(
    main_db: &Connection,
    branch_db: &Connection,
) -> Result<(Vec<String>, Vec<String>, Vec<String>)> {
    let main_files = snapshot_fs(main_db)?;
    let branch_files = snapshot_fs(branch_db)?;
    let mut fs_changed = Vec::new();
    for (p, entry) in &branch_files {
        if main_files.get(p) != Some(entry) {
            fs_changed.push(p.clone());
        }
    }
    for p in main_files.keys() {
        if !branch_files.contains_key(p) {
            fs_changed.push(format!("-{p}"));
        }
    }
    let main_tabs = snapshot_tables(main_db)?;
    let branch_tabs = snapshot_tables(branch_db)?;
    let changed = diff_keys(&main_tabs, &branch_tabs);
    let same_ddl = |name: &str| match (main_tabs.get(name), branch_tabs.get(name)) {
        (Some(main), Some(branch)) => main.ddl == branch.ddl,
        _ => false,
    };
    let implied = |name: &str| match branch_tabs.get(name).and_then(|t| t.unit.clone()) {
        Some(v) if v != name => {
            same_ddl(name)
                || branch_tabs
                    .get(&v)
                    .is_some_and(|head| main_tabs.get(&v).is_none_or(|main| main.ddl != head.ddl))
        }
        _ => false,
    };
    let sql_tables = changed
        .iter()
        .filter(|name| branch_tabs.contains_key(*name) && !implied(name))
        .cloned()
        .collect();
    let follows = |name: &str| match main_tabs.get(name).and_then(|t| t.unit.clone()) {
        Some(v) if v != name => !branch_tabs.contains_key(&v),
        _ => false,
    };
    let dropped_tables = changed
        .iter()
        .filter(|name| !branch_tabs.contains_key(*name) && !follows(name))
        .cloned()
        .collect();
    Ok((fs_changed, sql_tables, dropped_tables))
}

fn diff_keys<K: Ord + Clone, V: PartialEq>(a: &BTreeMap<K, V>, b: &BTreeMap<K, V>) -> BTreeSet<K> {
    a.keys()
        .chain(b.keys())
        .filter(|k| a.get(*k) != b.get(*k))
        .cloned()
        .collect()
}

pub fn diff_json(main_db: &Connection, branch_id: &str) -> Result<String> {
    let (path, _) = load_active(main_db, branch_id)?;
    let branch_db = store::connect(&path.to_string_lossy())?;
    let base_db = open_base(&path)?;
    let (fs_changed, sql_tables, dropped_tables) = diff_summary(&base_db, &branch_db)?;
    let before = indexes(&base_db)?;
    let after = indexes(&branch_db)?;
    let changed_indexes = diff_keys(&before, &after);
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

pub type Journal<'a> = &'a dyn Fn(&Connection, &str) -> Result<()>;

fn committed_json(branch_id: &str, sql_ops: usize, fs_ops: usize) -> Result<String> {
    Ok(format!(
        "{{\"branch\":{},\"committed\":true,\"sql_ops\":{sql_ops},\"fs_ops\":{fs_ops}}}",
        deser_json::to_string(branch_id)?
    ))
}

pub fn commit(
    main_db: &mut Connection,
    branch_id: &str,
    session: &str,
    turn: i64,
    owner: &str,
) -> Result<String> {
    commit_with(main_db, branch_id, session, turn, owner, None)
}

fn commit_with(
    main_db: &mut Connection,
    branch_id: &str,
    session: &str,
    turn: i64,
    owner: &str,
    journal: Option<Journal<'_>>,
) -> Result<String> {
    if owner != "cli"
        && main_db.scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM _wasm_branches WHERE id=? AND session='reconcile')",
            [branch_id],
        )?
    {
        return Err("only the owner can commit a reconciliation branch from the terminal".into());
    }
    let (path, _) = load_active(main_db, branch_id)?;
    let (sql_ops, fs_ops) = merge_changes(
        main_db,
        branch_id,
        turn,
        &path,
        MergeAccess::Caller(session, owner, journal),
    )?;
    remove_files(&path);
    committed_json(branch_id, sql_ops, fs_ops)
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
    Caller(&'a str, &'a str, Option<Journal<'a>>),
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

fn unsupported<'a>(
    tables: &'a BTreeMap<String, TableSnap>,
    name: &str,
) -> Option<&'a (String, String)> {
    tables
        .get(name)
        .and_then(|table| table.unsupported.as_ref())
}

fn redefine(tx: &Connection, snapshot: &TableSnap, name: &str, turn: i64) -> Result<bool> {
    let ident = undo::ident(name);
    let current: Option<String> = tx.scalar(
        "SELECT (SELECT sql FROM sqlite_schema WHERE type='table' AND name=?)",
        [name],
    )?;
    if current.as_deref() == Some(snapshot.ddl.as_str()) {
        return Ok(false);
    }
    if current.is_some() {
        tx.execute_batch(&format!("DROP TABLE {ident}"))?;
    } else {
        undo::record(tx, turn, &format!("DROP TABLE IF EXISTS {ident}"))?;
    }
    tx.execute_batch(&snapshot.ddl)?;
    Ok(true)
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

    let changed = diff_keys(&base_tables, &branch_tables);
    let changed_paths = diff_keys(&base_fs, &branch_fs);
    let tx = match access {
        MergeAccess::Caller(session, owner, _) if owner != "cli" => {
            runtime::owned(main_db, session, owner)?
        }
        _ => main_db.immediate()?,
    };
    tx.execute_batch("PRAGMA defer_foreign_keys=ON")?;
    let destructive = match access {
        MergeAccess::Caller(session, owner, _) => may_destroy(&tx, session, turn, owner)?,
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

    let unit_of = |name: &str| {
        base_tables
            .get(name)
            .or_else(|| branch_tables.get(name))
            .and_then(|table| table.unit.as_deref())
    };
    let members = |v: &str| {
        [&base_tables, &branch_tables, &main_tables]
            .into_iter()
            .flat_map(|tables| tables.iter())
            .filter(|(name, table)| name.as_str() != v && table.unit.as_deref() == Some(v))
            .map(|(name, _)| name.as_str())
            .collect::<BTreeSet<_>>()
    };
    let units: BTreeSet<&str> = changed.iter().filter_map(|n| unit_of(n)).collect();
    let mut table_row_plans: BTreeMap<String, Vec<RowAction>> = BTreeMap::new();
    let mut table_conflict: Option<String> = None;
    let mut file_conflict: Option<String> = None;
    let mut unit_denied: Vec<&str> = Vec::new();
    for name in &changed {
        if let Some((reason, _)) = unsupported(&branch_tables, name) {
            return Err(format!("cannot merge table {name}: {reason}").into());
        }
        if let Some(v) = unit_of(name) {
            if main_tables.get(name) != base_tables.get(name) {
                table_conflict = Some(format!("table {v}"));
                break;
            }
            let same = matches!(
                (base_tables.get(v), main_tables.get(v), branch_tables.get(v)),
                (Some(b), Some(m), Some(x)) if b.ddl == m.ddl && b.ddl == x.ddl
            );
            let grows = same
                && changed.contains(v)
                && base_tables[v].unsupported.is_none()
                && base_tables[v]
                    .rows
                    .iter()
                    .all(|(key, row)| branch_tables[v].rows.get(key) == Some(row));
            if (name == v || !changed.contains(v))
                && (same || base_tables.contains_key(v))
                && !grows
            {
                unit_denied.push(v);
            }
            continue;
        }
        match (
            base_tables.get(name),
            main_tables.get(name),
            branch_tables.get(name),
        ) {
            (Some(base_t), Some(main_t), Some(branch_t))
                if base_t.ddl == main_t.ddl && base_t.ddl == branch_t.ddl =>
            {
                if let Some((reason, _)) = &base_t.unsupported {
                    return Err(format!("cannot merge table {name}: {reason}").into());
                }
                let main_changed = diff_keys(&base_t.rows, &main_t.rows);
                let branch_changed = diff_keys(&base_t.rows, &branch_t.rows);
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
    if let Some(conflict) = table_conflict.or(file_conflict) {
        drop(tx);
        return Err(format!("branch merge conflict on {conflict}").into());
    }

    let denied = |name: &str| -> Result<()> {
        if destructive {
            Ok(())
        } else {
            Err(format!("branch merge changes or removes data in {name}; this turn needs --allow-destructive permission").into())
        }
    };
    for v in &unit_denied {
        denied(v)?;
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
            changed.contains(table) && !table_row_plans.contains_key(table)
        });
        if before == after && !rebuilt {
            continue;
        }
        if current != before {
            return Err(format!("branch merge conflict on index {name}").into());
        }
        changed_indexes.insert(name);
    }

    let mut u = undo::Undo::new(&tx, turn)?;
    let restructured = |name: &str| {
        main_tables.contains_key(name)
            && unit_of(name).is_none()
            && !table_row_plans.contains_key(name)
    };
    let redefined = |name: &str| {
        restructured(name)
            && matches!((main_tables.get(name), branch_tables.get(name)), (Some(m), Some(b)) if m.ddl != b.ddl)
    };
    let mut cover_list: Vec<String> = changed
        .iter()
        .filter(|name| {
            main_tables.contains_key(*name) && unit_of(name).is_none() && !redefined(name)
        })
        .cloned()
        .collect();
    for name in changed.iter().filter(|name| restructured(name)) {
        cover_list.extend(tx.column::<String>(
            "SELECT DISTINCT m.name FROM sqlite_schema m, pragma_foreign_key_list(m.name) f WHERE m.type='table' AND f.\"table\"=?1 COLLATE NOCASE",
            [name],
        )?);
    }
    if !changed_paths.is_empty() {
        cover_list.push("fs_blobs".into());
        cover_list.push("fs_entries".into());
    }
    u.cover(&tx, &cover_list)?;

    let mut sql_ops = 0usize;
    for name in &changed_indexes {
        if let Some((_, ddl)) = main_indexes.get(*name) {
            tx.execute(&format!("DROP INDEX {}", undo::ident(name)), [])?;
            undo::record(&tx, turn, ddl)?;
            sql_ops += 1;
        }
    }
    for name in changed.iter().filter(|name| unit_of(name).is_none()) {
        let ident = undo::ident(name);
        if let Some(actions) = table_row_plans.get(name) {
            let bt = branch_tables.get(name).unwrap();
            let col_sql = idents(&bt.cols).join(",");
            let base = &base_tables[name];
            let predicate = if base.primary.is_empty() {
                format!("{}=?", base.rowid())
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
                undo::restore(&tx, name)?;
                tx.execute_batch(&format!("DROP TABLE {ident}"))?;
                undo::flush(&tx, turn)?;
                sql_ops += 1;
            }
            (main, Some(bt)) if main.is_none_or(|m| m.ddl != bt.ddl) => {
                if main.is_some() {
                    undo::restore(&tx, name)?;
                }
                redefine(&tx, bt, name, turn)?;
                undo::flush(&tx, turn)?;
                if main.is_some() {
                    undo::record(&tx, turn, &format!("DROP TABLE IF EXISTS {ident}"))?;
                }
                sql_ops += bt.populate(&tx, &ident)?;
                for sql in branch_db.column::<String>(
                    "SELECT sql FROM sqlite_schema WHERE type='trigger' AND tbl_name=?1 COLLATE NOCASE ORDER BY name",
                    [name.as_str()],
                )? {
                    tx.execute_batch(&sql)?;
                }
            }
            _ => {}
        }
    }
    for v in &units {
        if let Some(target) = branch_tables.get(*v) {
            sql_ops += usize::from(redefine(&tx, target, v, turn)?);
        } else {
            tx.execute_batch(&format!("DROP TABLE {}", undo::ident(v)))?;
            sql_ops += 1;
        }
        for name in members(v) {
            if let Some(target) = branch_tables.get(name)
                && changed.contains(name)
            {
                redefine(&tx, target, name, turn)?;
                sql_ops += target.replace(&tx, &undo::ident(name))?;
            }
        }
    }

    for name in changed_indexes {
        if let Some((_, ddl)) = branch_indexes.get(name) {
            tx.execute(ddl, [])?;
            let drop = format!("DROP INDEX IF EXISTS {}", undo::ident(name));
            undo::record(&tx, turn, &drop)?;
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
                .tuple::<(i64, Vec<u8>)>("SELECT size, data FROM fs_blobs WHERE sha256=?", [sha])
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
                    tx.execute(
                        "INSERT INTO fs_entries(path,kind,blob_sha256,mode,size,mtime,target) VALUES(?1,?2,?3,?4,?5,unixepoch(),NULL) ON CONFLICT(path) DO UPDATE SET kind=excluded.kind,blob_sha256=excluded.blob_sha256,mode=excluded.mode,size=excluded.size,mtime=unixepoch()",
                        params![p, kind, sha, mode, size],
                    )?;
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
        for p in &changed_paths {
            if let Some((kind, ..)) = branch_fs.get(p) {
                crate::wasm::vfs::check_place(&tx, p, kind == "dir")
                    .map_err(|e| format!("branch merge conflict on path {p}: {e}"))?;
            }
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
    if let MergeAccess::Caller(_, _, Some(journal)) = &access {
        journal(&tx, &committed_json(branch_id, sql_ops, fs_ops)?)?;
    }
    tx.commit()?;
    Ok((sql_ops, fs_ops))
}

pub fn discard(main_db: &Connection, branch_id: &str) -> Result<String> {
    match close(main_db, branch_id, None)? {
        (_, None) => Err(format!("unknown branch {branch_id}").into()),
        (0, Some(state)) => Err(format!("branch {branch_id} is already {state}").into()),
        _ => Ok(format!(
            "{{\"branch\":{},\"discarded\":true}}",
            deser_json::to_string(branch_id)?
        )),
    }
}

pub fn effect(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    kind: &str,
    args: &str,
    journal: Journal,
) -> Result<String> {
    let quoted = |id: &str| -> Result<String> { Ok(deser_json::to_string(id)?) };
    match kind {
        "branch_fork" => {
            let label = crate::store::json_text(db, args, "$.label")?
                .unwrap_or_else(|| "speculative".into());
            let prepared = prepare(db)?;
            let response = format!("{{\"branch\":{}}}", quoted(&prepared.id)?);
            let result = runtime::owned(db, session, owner).and_then(|tx| {
                register(&tx, &prepared, session, turn, &label)?;
                journal(&tx, &response)?;
                tx.commit()?;
                Ok(response)
            });
            if result.is_err() {
                abandon(prepared);
            }
            result
        }
        "branch_diff" => {
            let id = crate::store::json_text(db, args, "$.branch")?.ok_or("missing branch")?;
            let response = diff_json(db, &id)?;
            let tx = runtime::owned(db, session, owner)?;
            journal(&tx, &response)?;
            tx.commit()?;
            Ok(response)
        }
        "branch_commit" => {
            let id = crate::store::json_text(db, args, "$.branch")?.ok_or("missing branch")?;
            commit_with(db, &id, session, turn, owner, Some(journal))
        }
        "branch_discard" => {
            let id = crate::store::json_text(db, args, "$.branch")?.ok_or("missing branch")?;
            let unknown = || format!("unknown branch {id}");
            let path = branch_file(db, &id).ok_or_else(unknown)?;
            let state: String = db
                .scalar("SELECT state FROM _wasm_branches WHERE id=?", [&id])
                .optional()?
                .ok_or_else(unknown)?;
            if state != "active" {
                return Err(format!("branch {id} is already {state}").into());
            }
            let response = format!("{{\"branch\":{},\"discarded\":true}}", quoted(&id)?);
            let tx = runtime::owned(db, session, owner)?;
            tx.execute(
                "UPDATE _wasm_branches SET state='discarded', finished=unixepoch() WHERE id=? AND state='active'",
                [&id],
            )?;
            journal(&tx, &response)?;
            tx.commit()?;
            remove_files(&path);
            Ok(response)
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
        let forked = fork(main_db, session, turn, &c.label)?;
        handles.push((idx, forked.id, forked.path, c));
    }
    let outcomes: Vec<CandidateOutcome> = std::thread::scope(|scope| {
        let mut jobs = Vec::new();
        for (idx, branch_id, path, cand) in &handles {
            let session_s = session.to_string();
            let call_id = format!("race-{turn}-{idx}");
            jobs.push(scope.spawn(move || {
                let run = (|| -> Result<()> {
                    let mut bdb = store::connect(&path.to_string_lossy())?;
                    exec_on_branch(
                        &mut bdb,
                        &session_s,
                        turn,
                        &call_id,
                        &cand.language,
                        &cand.code,
                        destructive,
                    )?
                    .ok_or_else(|| format!("unsupported race language {}", cand.language))?;
                    sandbox::verify(&mut bdb, turn, &cand.verify_sql)?;
                    Ok(())
                })();
                let (ok, detail) = match run {
                    Ok(()) => (true, "verified".to_owned()),
                    Err(e) => (false, e.to_string()),
                };
                CandidateOutcome {
                    branch_id: branch_id.clone(),
                    label: cand.label.clone(),
                    ok,
                    detail,
                }
            }));
        }
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });

    let winner = outcomes.iter().position(|o| o.ok);
    let mut commit_info = None;
    for (i, outcome) in outcomes.iter().enumerate() {
        if Some(i) == winner {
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

fn exec_on_branch(
    bdb: &mut Connection,
    session: &str,
    turn: i64,
    call_id: &str,
    lang: &str,
    code: &str,
    destructive: bool,
) -> Result<Option<String>> {
    if matches!(lang, "wat" | "wasm" | "wasi" | "python" | "lua") {
        return crate::wasm::runtime::run_in_branch(bdb, session, turn, call_id, lang, code)
            .map(Some);
    }
    if lang != "sql" && lang != "reads" {
        return Ok(None);
    }
    let policy = Policy {
        replay: false,
        destructive,
        delivery: false,
        reads: lang == "reads",
        max_rows: 100,
        max_chars: 16000,
        timeout: Duration::from_secs(5),
    };
    bdb.execute_batch("BEGIN IMMEDIATE")?;
    let out = sandbox::run(bdb, turn, code, policy, None)?;
    bdb.execute_batch("COMMIT")?;
    Ok(Some(out))
}

pub const USAGE: &str = "usage: walnut wasm branch <list|fork|exec|diff|commit|discard|race> ...";

pub fn command(db: &mut Connection, args: &[String]) -> Result<()> {
    let [sub, rest @ ..] = args else {
        return Err(USAGE.into());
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
            println!("{}", fork(db, "cli", 0, &rest[0])?.id);
        }
        "exec" if rest.len() == 3 => {
            let (path, _) = load_active(db, &rest[0])?;
            let lang = &rest[1];
            let code = crate::wasm::read_or_inline(&rest[2])?;
            let mut bdb = store::connect(&path.to_string_lossy())?;
            let call_id: String = bdb.scalar("SELECT 'branch-cli-' || hex(randomblob(16))", [])?;
            let out = match exec_on_branch(&mut bdb, "cli", 0, &call_id, lang, &code, true)? {
                Some(out) => out,
                None => {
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
            let raw = crate::wasm::read_or_inline(&rest[0])?;
            let candidates: Vec<Candidate> = deser_json::from_str(&raw)?;
            println!("{}", race_candidates(db, "cli", 0, "cli", &candidates)?);
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
