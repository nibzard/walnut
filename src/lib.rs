mod artifact;
mod chat;
mod chat_progress;
pub use chat_progress::ChatProgress;
mod decisions;
mod direct;
mod local;
mod mcp;
mod model;
mod nut_edit;
mod outbox;
mod owner;
mod provider;
mod questions;
mod replay;
mod reply;
mod routine;
mod run;
mod runtime;
mod sandbox;
mod schedule;
mod sources;
mod store;
mod syntax;
mod team;
mod terminal;
mod tls;
mod tools;
mod undo;
mod wasm;
mod workspace;

pub use model::{fetch_latest_models, fetch_latest_models_json, latest_generation_models};
pub use nut_edit::edit_nut;
pub use reply::{Calculator, Layout, ReplyPhoto};
use std::error::Error;
pub use workspace::{
    NutCollection, NutIdentity, NutMessage, NutOverview, NutSession, calculate_nut, chat_nut,
    chat_nut_with_images_json, chat_nut_with_options, export_nut, hatch_nut, inspect_nut,
    nut_overview, nut_overview_json, nut_overview_json_for_session, nut_overview_session,
    prefetch_nut, read_nut_artifact, redraw_nut, set_nut_settings, share_nut,
};

const WHATS_NEW: &str = concat!(
    "Walnut ",
    env!("CARGO_PKG_VERSION"),
    " · What’s new\n\n",
    include_str!("whats-new.txt")
);

fn permission(flag: &str, grants: &mut Vec<String>) -> bool {
    match flag {
        "--allow-destructive" | "--allow-delivery" | "--allow-local" => {
            grants.push(flag[8..].into())
        }
        "--yolo" => grants.extend(["local".into(), "yolo".into()]),
        _ => return false,
    }
    true
}

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn sha256(data: impl AsRef<[u8]>) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

pub mod cli;

#[cfg(feature = "pulley")]
pub fn probe_lua(path: &std::path::Path) -> Result<i64> {
    use crate::store::Query;
    use rusqlite::{Connection, OpenFlags};
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF")?;
    let format: i64 = db.scalar("SELECT format FROM _nut", [])?;
    let code = format!("return 6 * 7 * {}", format);
    let out = crate::wasm::lua::run_replay(
        &mut db,
        &code,
        None,
        1024,
        std::time::Duration::from_secs(5),
        |_, request| Err(format!("probe rejects effect {request}").into()),
    )?;
    Ok(out.trim().parse()?)
}
