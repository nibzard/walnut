mod artifact;
mod chat;
mod decisions;
mod direct;
mod local;
mod mcp;
mod model;
mod outbox;
mod owner;
mod provider;
mod questions;
mod replay;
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

use std::error::Error;
pub use workspace::{NutIdentity, export_nut, hatch_nut, inspect_nut};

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
