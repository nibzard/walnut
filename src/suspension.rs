use crate::{Result, runtime};
use hmac::{Hmac, KeyInit, Mac};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::Sha256;
use std::{
    fs::File,
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::PathBuf,
    sync::Mutex,
};

pub struct Checkpoint {
    pub step: i64,
    pub token: String,
    pub request: String,
    pub bytes: Vec<u8>,
    pub result: Option<String>,
}

static KEY_CACHE: Mutex<Option<(PathBuf, [u8; 32])>> = Mutex::new(None);

fn key(create: bool) -> Result<[u8; 32]> {
    let home = std::env::home_dir().ok_or("missing home directory")?;
    let path = home.join(".walnut-snapshot.key");
    if let Some((cached_path, cached_key)) = KEY_CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        && *cached_path == path
    {
        return Ok(*cached_key);
    }
    if create && !path.try_exists()? {
        let mut temp = tempfile::NamedTempFile::new_in(&home)?;
        let mut key = [0u8; 32];
        File::open("/dev/urandom")?.read_exact(&mut key)?;
        temp.write_all(&key)?;
        temp.as_file().sync_all()?;
        if let Err(e) = temp.persist_noclobber(&path)
            && e.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.error.into());
        }
        File::open(&home)?.sync_all()?;
    }
    let mut file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 || meta.len() != 32 {
        return Err("expected a private 32-byte snapshot key".into());
    }
    let mut key = [0; 32];
    file.read_exact(&mut key)?;
    *KEY_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((path, key));
    Ok(key)
}

impl Checkpoint {
    fn mac(
        &self,
        session: &str,
        turn: i64,
        id: &str,
        code: &str,
        create: bool,
    ) -> Result<Hmac<Sha256>> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&key(create)?)?;
        let header = deser_json::to_string(&(
            "walnut-monty-1.7.0",
            monty::DUMP_VERSION,
            session,
            turn,
            id,
            code,
            self.step,
            &self.token,
            &self.request,
        ))?;
        mac.update(header.as_bytes());
        mac.update(&self.bytes);
        Ok(mac)
    }

    pub fn load(
        db: &Connection,
        session: &str,
        turn: i64,
        id: &str,
        code: &str,
    ) -> Result<Option<Self>> {
        let row=db.query_row("SELECT step,request_id,request,snapshot,signature,result FROM _monty WHERE turn=? AND call_id=?",params![turn,id],|r|{
            Ok((Self{step:r.get(0)?,token:r.get(1)?,request:r.get(2)?,bytes:r.get(3)?,result:r.get(5)?},r.get::<_,Vec<u8>>(4)?))
        }).optional()?;
        let Some((checkpoint, tag)) = row else {
            return Ok(None);
        };
        checkpoint
            .mac(session, turn, id, code, false)?
            .verify_slice(&tag)
            .map_err(|_| "Monty checkpoint authentication failed")?;
        Ok(Some(checkpoint))
    }

    pub fn save(
        self,
        db: &mut Connection,
        session: &str,
        turn: i64,
        owner: &str,
        id: &str,
        code: &str,
    ) -> Result<()> {
        let signature = self
            .mac(session, turn, id, code, true)?
            .finalize()
            .into_bytes();
        let tx = runtime::owned(db, session, owner)?;
        tx.execute("INSERT INTO _monty(turn,call_id,step,request_id,request,snapshot,signature) VALUES (?,?,?,?,?,?,?)
          ON CONFLICT(turn,call_id) DO UPDATE SET step=excluded.step, request_id=excluded.request_id,request=excluded.request,snapshot=excluded.snapshot,signature=excluded.signature,result=NULL
          WHERE _monty.step+1=excluded.step AND _monty.result IS NOT NULL",params![turn,id,self.step,self.token,self.request,self.bytes,signature.as_slice()])?;
        if tx.changes() != 1 {
            return Err("Monty checkpoint changed".into());
        }
        tx.commit()?;
        Ok(())
    }
}
