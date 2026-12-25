use crate::Result;
use crate::store::Query;
use crate::undo;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

const MAX_WORKSPACE_BYTES: usize = 64 * 1024 * 1024;

pub fn normalize_path(path: &str) -> Result<String> {
    if path.contains('\0') || path.len() > 512 {
        return Err("invalid virtual path".into());
    }
    let mut parts = Vec::new();
    for seg in path.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err("parent traversal '..' is not allowed".into());
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        Ok("/".into())
    } else {
        Ok(format!("/{}", parts.join("/")))
    }
}

const DIR_ROW: &str = "INSERT OR IGNORE INTO fs_entries(path,kind,blob_sha256,mode,size,mtime,target) VALUES(?1,'dir',NULL,493,0,unixepoch(),NULL)";

fn parents(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/')
        .map(|(i, _)| &path[..i])
        .filter(|parent| !parent.is_empty())
}

pub fn check_place(db: &Connection, path: &str, dir: bool) -> Result<()> {
    let mut kind = db.prepare_cached("SELECT kind FROM fs_entries WHERE path=? AND kind!='dir'")?;
    for place in parents(path).chain(dir.then_some(path)) {
        if kind.exists([place])? {
            return Err(format!("{place} is a file, so {path} cannot be created").into());
        }
    }
    let filled = !dir
        && db
            .prepare_cached(
                "SELECT 1 FROM fs_entries WHERE path=?1 AND kind='dir'
                 UNION ALL SELECT 1 FROM fs_entries WHERE path>?1||'/' AND path<?1||'0' LIMIT 1",
            )?
            .exists([path])?;
    if filled {
        return Err(format!("path is a directory: {path}").into());
    }
    Ok(())
}

fn ensure_parents(db: &Connection, path: &str) -> Result<()> {
    db.execute(DIR_ROW, ["/"])?;
    for parent in parents(path) {
        db.execute(DIR_ROW, [parent])?;
    }
    Ok(())
}

fn make_dir(db: &Connection, path: &str) -> Result<()> {
    check_place(db, path, true)?;
    ensure_parents(db, path)?;
    db.execute(DIR_ROW, [path])?;
    Ok(())
}

fn write_under(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, data)?;
    Ok(())
}

pub fn write_bytes(db: &Connection, raw_path: &str, data: &[u8]) -> Result<usize> {
    let path = normalize_path(raw_path)?;
    if path == "/" {
        return Err("cannot overwrite root directory".into());
    }
    check_place(db, &path, false)?;
    ensure_parents(db, &path)?;
    let digest = crate::sha256(data);
    let size = data.len() as i64;
    db.execute(
        "INSERT OR IGNORE INTO fs_blobs(sha256,size,data) VALUES(?,?,?)",
        params![digest, size, data],
    )?;
    db.execute(
        "INSERT INTO fs_entries(path,kind,blob_sha256,mode,size,mtime,target) VALUES(?,'file',?,420,?,unixepoch(),NULL)
         ON CONFLICT(path) DO UPDATE SET kind='file',blob_sha256=excluded.blob_sha256,mode=420,size=excluded.size,mtime=unixepoch(),target=NULL",
        params![path, digest, size],
    )?;
    Ok(data.len())
}

pub fn read_bytes(db: &Connection, raw_path: &str) -> Result<Vec<u8>> {
    let path = normalize_path(raw_path)?;
    let row: Option<(String, Option<Vec<u8>>)> = db
        .tuple(
            "SELECT e.kind, b.data FROM fs_entries e LEFT JOIN fs_blobs b ON b.sha256=e.blob_sha256 WHERE e.path=?",
            [&path],
        )
        .optional()?;
    match row {
        Some((kind, Some(data))) if kind == "file" => Ok(data),
        Some((kind, _)) if kind == "dir" => Err(format!("path is a directory: {path}").into()),
        None if path == "/" => Err("path is a directory: /".into()),
        _ => Err(format!("file not found: {path}").into()),
    }
}

pub fn read_text(db: &Connection, raw_path: &str) -> Result<String> {
    let bytes = read_bytes(db, raw_path)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn below(norm: &str) -> String {
    if norm == "/" {
        "/".into()
    } else {
        format!("{norm}/")
    }
}

pub fn list_json(db: &Connection, raw_path: &str) -> Result<String> {
    let prefix = normalize_path(raw_path)?;
    let like_pat = below(&prefix);
    Ok(db.scalar(
        "SELECT coalesce(json_group_array(json_object('path',path,'kind',kind,'size',size,'sha256',blob_sha256,'mtime',mtime)),'[]')
         FROM (SELECT path,kind,size,blob_sha256,mtime FROM fs_entries WHERE path=?1 OR substr(path,1,length(?2))=?2 ORDER BY path LIMIT 1000)",
        params![prefix, like_pat],
    )?)
}

pub fn delete_path(db: &Connection, raw_path: &str, recursive: bool) -> Result<usize> {
    let path = normalize_path(raw_path)?;
    if path == "/" {
        return Err("cannot delete root directory".into());
    }
    if recursive {
        let like_pat = below(&path);
        let n = db.execute(
            "DELETE FROM fs_entries WHERE path=?1 OR substr(path,1,length(?2))=?2",
            params![path, like_pat],
        )?;
        Ok(n)
    } else {
        let has_children: bool = db.scalar(
            "SELECT EXISTS(SELECT 1 FROM fs_entries WHERE substr(path,1,length(?1))=?1)",
            [below(&path)],
        )?;
        if has_children {
            return Err("directory not empty".into());
        }
        Ok(db.execute("DELETE FROM fs_entries WHERE path=?", [path])?)
    }
}

pub fn import_host(db: &Connection, host_path: &Path, vfs_path: &str) -> Result<usize> {
    let norm = normalize_path(vfs_path)?;
    let meta = fs::metadata(host_path)?;
    if meta.is_file() {
        let data = fs::read(host_path)?;
        write_bytes(db, &norm, &data)?;
        return Ok(1);
    }
    if !meta.is_dir() {
        return Err("expected a regular file or directory".into());
    }
    let mut count = 0usize;
    let mut stack = vec![(host_path.to_path_buf(), norm)];
    while let Some((src_dir, dst_dir)) = stack.pop() {
        for entry in fs::read_dir(&src_dir)? {
            let entry = entry?;
            let ftype = entry.file_type()?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let child_vfs = if dst_dir == "/" {
                format!("/{name}")
            } else {
                format!("{dst_dir}/{name}")
            };
            if ftype.is_dir() {
                stack.push((entry.path(), child_vfs));
            } else if ftype.is_file() {
                let data = fs::read(entry.path())?;
                write_bytes(db, &child_vfs, &data)?;
                count += 1;
            }
        }
    }
    Ok(count)
}

pub fn export_host(db: &Connection, vfs_path: &str, host_path: &Path) -> Result<usize> {
    let norm = normalize_path(vfs_path)?;
    let kind: Option<String> = db
        .scalar("SELECT kind FROM fs_entries WHERE path=?", [&norm])
        .optional()?;
    let Some(kind) = kind else {
        return Err(format!("virtual path not found: {norm}").into());
    };
    if kind == "file" {
        write_under(host_path, &read_bytes(db, &norm)?)?;
        return Ok(1);
    }
    fs::create_dir_all(host_path)?;
    let like_pat = below(&norm);
    let files = db.tuples::<(String, Vec<u8>)>(
        "SELECT e.path, b.data FROM fs_entries e JOIN fs_blobs b ON b.sha256=e.blob_sha256
         WHERE e.kind='file' AND substr(e.path,1,length(?1))=?1 ORDER BY e.path",
        [like_pat],
    )?;
    let mut count = 0usize;
    for (p, data) in files {
        let rel = if norm == "/" {
            p.trim_start_matches('/')
        } else {
            p.strip_prefix(&norm).unwrap_or(&p).trim_start_matches('/')
        };
        if rel.is_empty() {
            continue;
        }
        write_under(&host_path.join(rel), &data)?;
        count += 1;
    }
    Ok(count)
}

pub struct VfsDiff {
    pub mkdirs: Vec<String>,
    pub writes: Vec<(String, Vec<u8>)>,
    pub deletes: Vec<String>,
}

pub struct VfsSnap {
    files: BTreeMap<String, String>,
    dirs: BTreeSet<String>,
}

pub struct WasiWorkspace {
    dir: tempfile::TempDir,
    snap: VfsSnap,
}

pub fn clear_dir(root: &Path) -> Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

pub fn populate_dir(db: &Connection, root: &Path) -> Result<VfsSnap> {
    clear_dir(root)?;
    let mut initial_files = BTreeMap::new();
    let mut initial_dirs = BTreeSet::new();
    let dirs = db.column::<String>(
        "SELECT path FROM fs_entries WHERE kind='dir' AND path!='/' ORDER BY path",
        [],
    )?;
    for d in dirs {
        let rel = d.trim_start_matches('/');
        if !rel.is_empty() {
            fs::create_dir_all(root.join(rel))?;
            initial_dirs.insert(d);
        }
    }
    let files = db.tuples::<(String, String, Vec<u8>)>(
        "SELECT e.path, e.blob_sha256, b.data FROM fs_entries e JOIN fs_blobs b ON b.sha256=e.blob_sha256 WHERE e.kind='file' ORDER BY e.path",
        [],
    )?;
    let mut total = 0usize;
    for (p, sha, data) in files {
        total += data.len();
        if total > MAX_WORKSPACE_BYTES {
            return Err("virtual workspace exceeds 64 MiB limit".into());
        }
        let rel = p.trim_start_matches('/');
        if rel.is_empty() {
            continue;
        }
        write_under(&root.join(rel), &data)?;
        initial_files.insert(p, sha);
    }
    Ok(VfsSnap {
        files: initial_files,
        dirs: initial_dirs,
    })
}

impl VfsSnap {
    pub fn diff(&self, root: &Path) -> Result<VfsDiff> {
        let mut seen_files = BTreeMap::new();
        let mut seen_dirs = BTreeSet::new();
        let mut total = 0usize;
        let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
        while let Some((host_dir, vfs_prefix)) = stack.pop() {
            for entry in fs::read_dir(&host_dir)? {
                let entry = entry?;
                let ftype = entry.file_type()?;
                if ftype.is_symlink() {
                    return Err("symlinks are not permitted in WASI workspace".into());
                }
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let vfs_path = format!("{vfs_prefix}/{name}");
                if ftype.is_dir() {
                    seen_dirs.insert(vfs_path.clone());
                    stack.push((entry.path(), vfs_path));
                } else if ftype.is_file() {
                    let data = fs::read(entry.path())?;
                    total += data.len();
                    if total > MAX_WORKSPACE_BYTES {
                        return Err("WASI workspace output exceeds 64 MiB limit".into());
                    }
                    let sha = crate::sha256(&data);
                    seen_files.insert(vfs_path, (sha, data));
                }
            }
        }
        let mut writes = Vec::new();
        for (path, (sha, data)) in &seen_files {
            if self.files.get(path) != Some(sha) {
                writes.push((path.clone(), data.clone()));
            }
        }
        let mut deletes = Vec::new();
        for path in self.files.keys() {
            if !seen_files.contains_key(path) {
                deletes.push(path.clone());
            }
        }
        for dir_path in &self.dirs {
            let rel = dir_path.trim_start_matches('/');
            if !rel.is_empty() && !root.join(rel).is_dir() {
                deletes.push(dir_path.clone());
            }
        }
        deletes.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        Ok(VfsDiff {
            mkdirs: seen_dirs.difference(&self.dirs).cloned().collect(),
            writes,
            deletes,
        })
    }
}

impl WasiWorkspace {
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn materialize(db: &Connection) -> Result<Self> {
        let dir = tempfile::TempDir::new()?;
        Ok(Self {
            snap: populate_dir(db, dir.path())?,
            dir,
        })
    }

    pub fn diff(&self) -> Result<VfsDiff> {
        self.snap.diff(self.dir.path())
    }
}

pub fn commit_diff(
    db: &mut Connection,
    session: &str,
    owner: &str,
    turn: i64,
    call_id: &str,
    seq: i64,
    diff: &VfsDiff,
    fuel_used: i64,
) -> Result<()> {
    if diff.mkdirs.is_empty() && diff.writes.is_empty() && diff.deletes.is_empty() {
        return Ok(());
    }
    let tx = crate::runtime::owned(db, session, owner)?;
    let mkdirs = if diff.mkdirs.is_empty() {
        String::new()
    } else {
        format!(",\"mkdirs\":{}", diff.mkdirs.len())
    };
    let summary = format!(
        "{{\"writes\":{},\"deletes\":{}{mkdirs}}}",
        diff.writes.len(),
        diff.deletes.len()
    );
    let hash = crate::sha256(format!("wasi_fs_commit\0{summary}"));
    let inserted = tx.execute(
        "INSERT INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used)
         VALUES(?1,?2,?3,'wasi_fs_commit',?4,?5,?5,1,?6)
         ON CONFLICT(turn,call_id,seq) DO NOTHING",
        params![turn, call_id, seq, hash, summary, fuel_used],
    )?;
    if inserted == 0 {
        let committed: bool = tx.scalar(
            "SELECT kind='wasi_fs_commit' AND ok IS 1 AND response IS NOT NULL
             FROM _wasm_effects WHERE turn=? AND call_id=? AND seq=?",
            params![turn, call_id, seq],
        )?;
        if !committed {
            return Err(format!("filesystem journal mismatch at sequence {seq}").into());
        }
    } else {
        undo::track(&tx, turn, &undo::FS, |db| {
            for path in &diff.deletes {
                delete_path(db, path, true)?;
            }
            for path in &diff.mkdirs {
                make_dir(db, path)?;
            }
            for (path, data) in &diff.writes {
                write_bytes(db, path, data)?;
            }
            Ok(())
        })?;
    }
    Ok(tx.commit()?)
}
