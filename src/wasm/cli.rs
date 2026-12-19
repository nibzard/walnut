use crate::Result;
use crate::store::Query;
use crate::terminal::Output;
use crate::undo;
use crate::wasm::{compile_wat_or_wasm, read_or_inline, run_pure_json_cached, vfs};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    io::{self, Read},
    path::Path,
};

fn fs_tx<T>(
    db: &mut Connection,
    action: &str,
    run: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    let tx = db.immediate()?;
    let turn = undo::owner_turn(&tx, action)?;
    let out = undo::track(&tx, turn, true, &undo::FS, run)?;
    tx.commit()?;
    Ok(out)
}

fn fs_command(db: &mut Connection, args: &[String]) -> Result<()> {
    match args {
        [cmd] if cmd == "usage" || cmd == "gc" => {
            let tx = db.immediate()?;
            tx.execute_batch("CREATE TEMP TABLE blob_usage AS
                SELECT b.rowid AS id, b.size, CASE
                WHEN EXISTS(SELECT 1 FROM fs_entries WHERE blob_sha256=b.sha256) THEN 'live'
                WHEN EXISTS(SELECT 1 FROM _undo WHERE instr(sql,'fs_entries') AND instr(sql,b.sha256)) THEN 'undo'
                ELSE 'reclaimable' END AS state FROM fs_blobs b")?;
            Output::Table.show(
                &tx,
                "SELECT state,count(*) AS blobs,sum(size) AS bytes FROM blob_usage GROUP BY state",
                [],
            )?;
            if cmd == "gc" {
                let turn = undo::owner_turn(&tx, "fs gc")?;
                let count = tx.execute("DELETE FROM fs_blobs WHERE rowid IN (SELECT id FROM blob_usage WHERE state='reclaimable')", [])?;
                tx.execute(r#"DELETE FROM _undo WHERE sql IN (SELECT 'DELETE FROM "fs_blobs" WHERE rowid = '||id FROM blob_usage WHERE state='reclaimable')"#, [])?;
                crate::runtime::log(
                    &tx,
                    "owner",
                    turn,
                    "end",
                    &format!(r#"{{"answer":"reclaimed {count} blobs"}}"#),
                )?;
            }
            tx.execute_batch("DROP TABLE temp.blob_usage")?;
            tx.commit()?;
        }
        [cmd] if cmd == "ls" => {
            Output::Table.show(
                db,
                "SELECT path, kind, size, substr(coalesce(blob_sha256,''),1,12) AS sha256 FROM fs_entries ORDER BY path",
                [],
            )?;
        }
        [cmd, path] if cmd == "ls" => {
            let norm = vfs::normalize_path(path)?;
            let like = vfs::below(&norm);
            Output::Table.show(
                db,
                "SELECT path, kind, size, substr(coalesce(blob_sha256,''),1,12) AS sha256 FROM fs_entries WHERE path=?1 OR substr(path,1,length(?2))=?2 ORDER BY path",
                params![norm, like],
            )?;
        }
        [cmd, path] if cmd == "cat" => {
            let bytes = vfs::read_bytes(db, path)?;
            use std::io::Write;
            io::stdout().write_all(&bytes)?;
        }
        [cmd, path, rest @ ..] if cmd == "write" => {
            let data = if rest.is_empty() || rest == ["-"] {
                let mut buf = Vec::new();
                io::stdin().read_to_end(&mut buf)?;
                buf
            } else {
                rest.join(" ").into_bytes()
            };
            let n = fs_tx(db, "fs write", |tx| vfs::write_bytes(tx, path, &data))?;
            println!("wrote {n} bytes to {}", vfs::normalize_path(path)?);
        }
        [cmd, rest @ ..] if cmd == "rm" => {
            let (path, recursive) = match rest {
                [flag, path] if flag == "-r" => (path, true),
                [path] if path != "-r" => (path, false),
                _ => return Err(FS_USAGE.into()),
            };
            let n = fs_tx(db, "fs rm", |tx| vfs::delete_path(tx, path, recursive))?;
            println!("removed {n} entries");
        }
        [cmd, host, rest @ ..] if cmd == "import" => {
            let vfs_path = match rest {
                [] => format!(
                    "/{}",
                    Path::new(host)
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "imported".into())
                ),
                [vfs_path] => vfs_path.clone(),
                _ => return Err(FS_USAGE.into()),
            };
            let n = fs_tx(db, "fs import", |tx| {
                vfs::import_host(tx, Path::new(host), &vfs_path)
            })?;
            println!("imported {n} files to {}", vfs::normalize_path(&vfs_path)?);
        }
        [cmd, vfs_path, host] if cmd == "export" => {
            let n = vfs::export_host(db, vfs_path, Path::new(host))?;
            println!("exported {n} files to {host}");
        }
        _ => {
            return Err(FS_USAGE.into());
        }
    }
    Ok(())
}

fn wasm_command(db: &mut Connection, args: &[String]) -> Result<()> {
    let [sub, rest @ ..] = args else {
        return Err(WASM_USAGE.into());
    };
    match sub.as_str() {
        "list" if rest.is_empty() => {
            Output::Table.show(
                db,
                "SELECT name, abi, source_lang, length(wasm) AS bytes, substr(digest,1,12) AS digest, substr(coalesce(schema_hash,''),1,12) AS schema FROM _wasm_artifacts ORDER BY created DESC, name",
                [],
            )?;
        }
        "load" if matches!(rest.len(), 2 | 3) => {
            let name = &rest[0];
            let file = &rest[1];
            let abi = rest.get(2).map(String::as_str).unwrap_or("udf-json-v1");
            let raw = std::fs::read(file)?;
            let binary = raw.starts_with(b"\0asm");
            let source_lang = if binary { "wasm" } else { "wat" };
            let source = (!binary).then(|| String::from_utf8_lossy(&raw).into_owned());
            let wasm = compile_wat_or_wasm(&raw)?;
            crate::wasm::compile::save_entry(
                db,
                name,
                abi,
                source_lang,
                &crate::sha256(&raw),
                source.as_deref(),
                &crate::replay::schema(db)?,
                &wasm,
            )?;
            println!("loaded {name} ({} bytes, {abi})", wasm.len());
        }
        "run" if matches!(rest.len(), 2 | 3) => {
            let target = &rest[0];
            let func = &rest[1];
            let input = rest.get(2).map(String::as_str).unwrap_or("null");
            let (wasm, pre) = if Path::new(target).exists() {
                (std::fs::read(target)?, None)
            } else {
                let saved: Option<(Vec<u8>, Option<String>, Option<Vec<u8>>)> = db
                    .tuple(
                        "SELECT wasm, precompiled_key, precompiled FROM _wasm_artifacts WHERE name=?",
                        [target],
                    )
                    .optional()?;
                let (w, k, p) = saved.ok_or_else(|| {
                    format!("no saved module named {target}. Load it with walnut wasm load NAME FILE, or pass a module file")
                })?;
                (w, k.zip(p))
            };
            println!(
                "{}",
                run_pure_json_cached(&wasm, pre.as_ref(), func, input)?
            );
        }
        "exec" if rest.len() == 2 => {
            let lang = &rest[0];
            let code_or_file = &rest[1];
            let code = read_or_inline(code_or_file)?;
            let out = crate::wasm::runtime::execute_cli(db, lang, &code)?;
            println!("{out}");
        }
        "replay" if rest.len() == 2 => {
            let turn: i64 = rest[0].parse()?;
            let call_id = &rest[1];
            let (replayed, recorded) = crate::wasm::runtime::replay_logged(db, turn, call_id)?;
            let replayed = replayed.unwrap_or_else(|e| format!("error: {e}"));
            let same = recorded.as_deref() == Some(replayed.as_str());
            if let (false, Some(cause)) = (same, replayed.strip_prefix("error: ")) {
                return Err(cause.into());
            }
            println!("replayed: {replayed}");
            if let Some(rec) = recorded {
                println!("recorded: {rec}");
                if !same {
                    return Err("replay output differed from recorded journal output".into());
                }
            }
        }
        "branch" => crate::wasm::branch::command(db, rest)?,
        "compile" if rest.len() == 1 => {
            let skill = &rest[0];
            let (lang, code): (String, String) = db
                .tuple(
                    "SELECT section, body FROM skills WHERE skill=? AND section IN ('python','wat','reads')
                     ORDER BY CASE section WHEN 'wat' THEN 0 WHEN 'python' THEN 1 ELSE 2 END LIMIT 1",
                    [skill],
                )
                .optional()?
                .ok_or_else(|| {
                    format!(
                        "unknown or ineligible skill {skill} (needs python, wat, or reads section)"
                    )
                })?;
            let schema_hash = crate::replay::schema(db)?;
            match crate::wasm::compile::try_promote(db, skill, &lang, &code, &schema_hash)? {
                Some(digest) => println!("compiled {skill} -> {digest}"),
                None => {
                    return Err(format!(
                        "skill {skill} is not eligible for Tier-2 WASM compilation"
                    )
                    .into());
                }
            }
        }
        "install-cpython" => crate::wasm::cpython::install_cli(rest)?,
        "install-pkg" => crate::wasm::cpython::install_pkg_cli(db, rest)?,
        "daemon" => crate::wasm::cpython::daemon_cli(db, rest)?,
        _ => return Err(WASM_USAGE.into()),
    }
    Ok(())
}

const FS_USAGE: &str = "usage: walnut fs <usage|gc|ls [path]|cat <path>|write <path> [text|-]|rm [-r] <path>|import <host> [vfs]|export <vfs> <host>>";
const WASM_USAGE: &str = "usage: walnut wasm <list|load|run|exec|replay|branch|compile|install-cpython|install-pkg|daemon> ...";

fn usage(cmd: &str, sub: Option<&str>) -> &'static str {
    match (cmd, sub) {
        ("wasm", Some("branch")) => crate::wasm::branch::USAGE,
        ("wasm", Some("daemon")) => crate::wasm::cpython::DAEMON_USAGE,
        ("wasm", Some("install-cpython")) => crate::wasm::cpython::INSTALL_CPYTHON_USAGE,
        ("wasm", Some("install-pkg")) => crate::wasm::cpython::INSTALL_PKG_USAGE,
        ("wasm", _) => WASM_USAGE,
        _ => FS_USAGE,
    }
}

pub fn help(cmd: &str, args: &[String]) -> Option<&'static str> {
    let word = |i: usize| args.get(i).map(String::as_str);
    if !matches!(word(1), Some("-h" | "--help" | "help")) {
        return matches!(word(0), Some("-h" | "--help" | "help")).then(|| usage(cmd, None));
    }
    Some(usage(cmd, word(0)))
}

pub fn command(db: &mut Connection, cmd: &str, args: &[String]) -> Result<()> {
    match cmd {
        "fs" => fs_command(db, args),
        "wasm" => wasm_command(db, args),
        _ => Err(format!("unknown command {cmd}").into()),
    }
}
