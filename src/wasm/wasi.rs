use std::{
    collections::{BTreeMap, VecDeque},
    ffi::{CStr, CString},
    fmt,
    fs::File,
    io::{Read, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use wasmtime::{Caller, Extern, Linker, Memory};

const ERRNO_SUCCESS: i32 = 0;
const ERRNO_ACCES: i32 = 2;
const ERRNO_AGAIN: i32 = 6;
const ERRNO_BADF: i32 = 8;
const ERRNO_BUSY: i32 = 10;
const ERRNO_EXIST: i32 = 20;
const ERRNO_FAULT: i32 = 21;
const ERRNO_FBIG: i32 = 22;
const ERRNO_INTR: i32 = 27;
const ERRNO_INVAL: i32 = 28;
const ERRNO_IO: i32 = 29;
const ERRNO_ISDIR: i32 = 31;
const ERRNO_LOOP: i32 = 32;
const ERRNO_MFILE: i32 = 33;
const ERRNO_MLINK: i32 = 34;
const ERRNO_NAMETOOLONG: i32 = 37;
const ERRNO_NODEV: i32 = 43;
const ERRNO_NOENT: i32 = 44;
const ERRNO_NOMEM: i32 = 48;
const ERRNO_NOSPC: i32 = 51;
const ERRNO_NOSYS: i32 = 52;
const ERRNO_NOTDIR: i32 = 54;
const ERRNO_NOTEMPTY: i32 = 55;
const ERRNO_NOTSUP: i32 = 58;
const ERRNO_NOTTY: i32 = 59;
const ERRNO_NXIO: i32 = 60;
const ERRNO_OVERFLOW: i32 = 61;
const ERRNO_PERM: i32 = 63;
const ERRNO_PIPE: i32 = 64;
const ERRNO_RANGE: i32 = 68;
const ERRNO_ROFS: i32 = 69;
const ERRNO_SPIPE: i32 = 70;
const ERRNO_SRCH: i32 = 71;
const ERRNO_TIMEDOUT: i32 = 73;
const ERRNO_TXTBSY: i32 = 74;
const ERRNO_XDEV: i32 = 75;
const ERRNO_NOTCAPABLE: i32 = 76;

const FILETYPE_UNKNOWN: u8 = 0;
const FILETYPE_BLOCK_DEVICE: u8 = 1;
const FILETYPE_CHARACTER_DEVICE: u8 = 2;
const FILETYPE_DIRECTORY: u8 = 3;
const FILETYPE_REGULAR_FILE: u8 = 4;
const FILETYPE_SYMBOLIC_LINK: u8 = 7;

const FDFLAGS_APPEND: u16 = 1 << 0;
const FDFLAGS_DSYNC: u16 = 1 << 1;
const FDFLAGS_NONBLOCK: u16 = 1 << 2;
const FDFLAGS_RSYNC: u16 = 1 << 3;
const FDFLAGS_SYNC: u16 = 1 << 4;

const OFLAGS_CREAT: u16 = 1 << 0;
const OFLAGS_DIRECTORY: u16 = 1 << 1;
const OFLAGS_EXCL: u16 = 1 << 2;
const OFLAGS_TRUNC: u16 = 1 << 3;

const RIGHT_FD_READ: u64 = 1 << 1;
const RIGHT_FD_WRITE: u64 = 1 << 6;
const RIGHT_FD_ALLOCATE: u64 = 1 << 8;
const RIGHT_FD_FILESTAT_SET_SIZE: u64 = 1 << 22;

const RIGHTS_FILE_RO: u64 = (1 << 1) | (1 << 2) | (1 << 5) | (1 << 7) | (1 << 21) | (1 << 27);
const RIGHTS_FILE_RW: u64 =
    RIGHTS_FILE_RO | (1 << 0) | (1 << 3) | (1 << 4) | (1 << 6) | (1 << 8) | (1 << 22) | (1 << 23);
const RIGHTS_DIR_RO: u64 = (1 << 13) | (1 << 14) | (1 << 15) | (1 << 18) | (1 << 21) | (1 << 27);
const RIGHTS_DIR_RW: u64 = RIGHTS_DIR_RO
    | (1 << 9)
    | (1 << 10)
    | (1 << 11)
    | (1 << 12)
    | (1 << 16)
    | (1 << 17)
    | (1 << 19)
    | (1 << 20)
    | (1 << 23)
    | (1 << 24)
    | (1 << 25)
    | (1 << 26);

const LOOKUP_SYMLINK_FOLLOW: u32 = 1;
const FSTFLAGS_ATIM: u16 = 1 << 0;
const FSTFLAGS_ATIM_NOW: u16 = 1 << 1;
const FSTFLAGS_MTIM: u16 = 1 << 2;
const FSTFLAGS_MTIM_NOW: u16 = 1 << 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I32Exit(pub i32);

impl fmt::Display for I32Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Exited with i32 exit status {}", self.0)
    }
}

impl std::error::Error for I32Exit {}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FsPerms {
    ReadOnly,
    ReadWrite,
}

#[derive(Clone)]
pub struct MemoryOutputPipe {
    buf: Arc<Mutex<(Vec<u8>, usize)>>,
}

impl MemoryOutputPipe {
    pub fn new(capacity: usize) -> Self {
        Self {
            buf: Arc::new(Mutex::new((Vec::new(), capacity))),
        }
    }

    pub fn contents(&self) -> Vec<u8> {
        self.buf.lock().unwrap_or_else(|e| e.into_inner()).0.clone()
    }

    fn write_bytes(&self, data: &[u8]) -> usize {
        let mut guard = self.buf.lock().unwrap_or_else(|e| e.into_inner());
        let cap = guard.1;
        let rem = cap.saturating_sub(guard.0.len());
        let take = rem.min(data.len());
        guard.0.extend_from_slice(&data[..take]);
        data.len()
    }
}

pub struct InputFile(File);

impl InputFile {
    pub fn new(file: File) -> Self {
        Self(file)
    }
}

pub struct OutputFile(File);

impl OutputFile {
    pub fn new(file: File) -> Self {
        Self(file)
    }
}

pub enum StdoutSink {
    Memory(MemoryOutputPipe),
    File(File),
    Null,
}

impl From<MemoryOutputPipe> for StdoutSink {
    fn from(pipe: MemoryOutputPipe) -> Self {
        Self::Memory(pipe)
    }
}

impl From<OutputFile> for StdoutSink {
    fn from(file: OutputFile) -> Self {
        Self::File(file.0)
    }
}

enum FdEntry {
    StdinNull,
    StdinPipe(File),
    StdoutNull,
    StdoutPipe(File),
    StdoutMem(MemoryOutputPipe),
    File {
        file: File,
        writable: bool,
        flags: u16,
    },
    Dir {
        fd: OwnedFd,
        guest_path: Option<String>,
        writable: bool,
    },
}

pub struct WasiCtxBuilder {
    args: Vec<Vec<u8>>,
    envs: Vec<Vec<u8>>,
    stdin: Option<File>,
    stdout: StdoutSink,
    stderr: StdoutSink,
    preopens: Vec<(OwnedFd, String, bool)>,
}

impl Default for WasiCtxBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl WasiCtxBuilder {
    pub fn new() -> Self {
        Self {
            args: Vec::new(),
            envs: Vec::new(),
            stdin: None,
            stdout: StdoutSink::Null,
            stderr: StdoutSink::Null,
            preopens: Vec::new(),
        }
    }

    pub fn stdin(&mut self, input: InputFile) -> &mut Self {
        self.stdin = Some(input.0);
        self
    }

    pub fn stdout(&mut self, output: impl Into<StdoutSink>) -> &mut Self {
        self.stdout = output.into();
        self
    }

    pub fn stderr(&mut self, output: impl Into<StdoutSink>) -> &mut Self {
        self.stderr = output.into();
        self
    }

    pub fn args(&mut self, args: &[&str]) -> &mut Self {
        self.args = args.iter().map(|s| s.as_bytes().to_vec()).collect();
        self
    }

    pub fn env(&mut self, k: &str, v: &str) -> &mut Self {
        self.envs.push(format!("{k}={v}").into_bytes());
        self
    }

    pub fn envs(&mut self, pairs: &[(&str, &str)]) -> &mut Self {
        for (k, v) in pairs {
            self.env(k, v);
        }
        self
    }

    pub fn preopened_dir(
        &mut self,
        host_path: impl AsRef<Path>,
        guest_path: &str,
        perms: FsPerms,
    ) -> crate::Result<&mut Self> {
        let cpath = CString::new(host_path.as_ref().as_os_str().as_encoded_bytes())
            .map_err(|_| "invalid preopened directory path")?;
        let raw = unsafe {
            libc::open(
                cpath.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if raw < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        self.preopens
            .push((fd, guest_path.to_string(), perms == FsPerms::ReadWrite));
        Ok(self)
    }

    pub fn build_p1(&mut self) -> WasiP1Ctx {
        let mut fds = BTreeMap::new();
        fds.insert(
            0,
            match self.stdin.take() {
                Some(f) => FdEntry::StdinPipe(f),
                None => FdEntry::StdinNull,
            },
        );
        fds.insert(
            1,
            match std::mem::replace(&mut self.stdout, StdoutSink::Null) {
                StdoutSink::Memory(p) => FdEntry::StdoutMem(p),
                StdoutSink::File(f) => FdEntry::StdoutPipe(f),
                StdoutSink::Null => FdEntry::StdoutNull,
            },
        );
        fds.insert(
            2,
            match std::mem::replace(&mut self.stderr, StdoutSink::Null) {
                StdoutSink::Memory(p) => FdEntry::StdoutMem(p),
                StdoutSink::File(f) => FdEntry::StdoutPipe(f),
                StdoutSink::Null => FdEntry::StdoutNull,
            },
        );
        for (next_fd, (fd, guest_path, writable)) in (3u32..).zip(self.preopens.drain(..)) {
            fds.insert(
                next_fd,
                FdEntry::Dir {
                    fd,
                    guest_path: Some(guest_path),
                    writable,
                },
            );
        }
        WasiP1Ctx {
            args: std::mem::take(&mut self.args),
            envs: std::mem::take(&mut self.envs),
            fds,
        }
    }
}

pub struct WasiP1Ctx {
    args: Vec<Vec<u8>>,
    envs: Vec<Vec<u8>>,
    fds: BTreeMap<u32, FdEntry>,
}

impl WasiP1Ctx {
    fn alloc_fd(&mut self, entry: FdEntry) -> u32 {
        let mut fd = 3u32;
        while self.fds.contains_key(&fd) {
            fd += 1;
        }
        self.fds.insert(fd, entry);
        fd
    }

    fn dir(&self, fd: u32) -> Result<(RawFd, bool), i32> {
        match self.fds.get(&fd) {
            Some(FdEntry::Dir { fd, writable, .. }) => Ok((fd.as_raw_fd(), *writable)),
            Some(_) => Err(ERRNO_NOTDIR),
            None => Err(ERRNO_BADF),
        }
    }
}

fn map_os_errno(code: i32) -> i32 {
    match code {
        0 => ERRNO_SUCCESS,
        libc::EACCES => ERRNO_ACCES,
        libc::EAGAIN => ERRNO_AGAIN,
        libc::EBADF => ERRNO_BADF,
        libc::EBUSY => ERRNO_BUSY,
        libc::EEXIST => ERRNO_EXIST,
        libc::EFAULT => ERRNO_FAULT,
        libc::EFBIG => ERRNO_FBIG,
        libc::EINTR => ERRNO_INTR,
        libc::EINVAL => ERRNO_INVAL,
        libc::EIO => ERRNO_IO,
        libc::EISDIR => ERRNO_ISDIR,
        libc::ELOOP => ERRNO_LOOP,
        libc::EMFILE => ERRNO_MFILE,
        libc::EMLINK => ERRNO_MLINK,
        libc::ENAMETOOLONG => ERRNO_NAMETOOLONG,
        libc::ENODEV => ERRNO_NODEV,
        libc::ENOENT => ERRNO_NOENT,
        libc::ENOMEM => ERRNO_NOMEM,
        libc::ENOSPC => ERRNO_NOSPC,
        libc::ENOSYS => ERRNO_NOSYS,
        libc::ENOTDIR => ERRNO_NOTDIR,
        libc::ENOTEMPTY => ERRNO_NOTEMPTY,
        libc::ENOTSUP => ERRNO_NOTSUP,
        libc::ENOTTY => ERRNO_NOTTY,
        libc::ENXIO => ERRNO_NXIO,
        libc::EOVERFLOW => ERRNO_OVERFLOW,
        libc::EPERM => ERRNO_PERM,
        libc::EPIPE => ERRNO_PIPE,
        libc::ERANGE => ERRNO_RANGE,
        libc::EROFS => ERRNO_ROFS,
        libc::ESPIPE => ERRNO_SPIPE,
        libc::ESRCH => ERRNO_SRCH,
        libc::ETIMEDOUT => ERRNO_TIMEDOUT,
        libc::ETXTBSY => ERRNO_TXTBSY,
        libc::EXDEV => ERRNO_XDEV,
        _ => ERRNO_IO,
    }
}

fn last_errno() -> i32 {
    map_os_errno(
        std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO),
    )
}

fn map_io_err(e: &std::io::Error) -> i32 {
    e.raw_os_error().map_or(ERRNO_IO, map_os_errno)
}

fn mem_of<T>(caller: &mut Caller<'_, T>) -> wasmtime::Result<Memory> {
    caller
        .get_export("memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| wasmtime::Error::msg("WASI module missing exported memory"))
}

fn read_u32(mem: &[u8], ptr: u32) -> Result<u32, i32> {
    let i = ptr as usize;
    let slice = mem.get(i..i + 4).ok_or(ERRNO_FAULT)?;
    Ok(u32::from_le_bytes(slice.try_into().unwrap()))
}

fn read_u64(mem: &[u8], ptr: u32) -> Result<u64, i32> {
    let i = ptr as usize;
    let slice = mem.get(i..i + 8).ok_or(ERRNO_FAULT)?;
    Ok(u64::from_le_bytes(slice.try_into().unwrap()))
}

fn read_u16(mem: &[u8], ptr: u32) -> Result<u16, i32> {
    let i = ptr as usize;
    let slice = mem.get(i..i + 2).ok_or(ERRNO_FAULT)?;
    Ok(u16::from_le_bytes(slice.try_into().unwrap()))
}

fn write_u32(mem: &mut [u8], ptr: u32, val: u32) -> Result<(), i32> {
    let i = ptr as usize;
    let slice = mem.get_mut(i..i + 4).ok_or(ERRNO_FAULT)?;
    slice.copy_from_slice(&val.to_le_bytes());
    Ok(())
}

fn write_u64(mem: &mut [u8], ptr: u32, val: u64) -> Result<(), i32> {
    let i = ptr as usize;
    let slice = mem.get_mut(i..i + 8).ok_or(ERRNO_FAULT)?;
    slice.copy_from_slice(&val.to_le_bytes());
    Ok(())
}

fn write_bytes(mem: &mut [u8], ptr: u32, bytes: &[u8]) -> Result<(), i32> {
    let i = ptr as usize;
    let end = i.checked_add(bytes.len()).ok_or(ERRNO_FAULT)?;
    let slice = mem.get_mut(i..end).ok_or(ERRNO_FAULT)?;
    slice.copy_from_slice(bytes);
    Ok(())
}

fn read_str(mem: &[u8], ptr: u32, len: u32) -> Result<String, i32> {
    let i = ptr as usize;
    let end = i.checked_add(len as usize).ok_or(ERRNO_FAULT)?;
    let slice = mem.get(i..end).ok_or(ERRNO_FAULT)?;
    std::str::from_utf8(slice)
        .map(str::to_string)
        .map_err(|_| ERRNO_INVAL)
}

fn read_iovs(mem: &[u8], iovs_ptr: u32, iovs_len: u32) -> Result<Vec<(usize, usize)>, i32> {
    let count = iovs_len as usize;
    let mut out = Vec::with_capacity(count.min(64));
    for idx in 0..count {
        let base = iovs_ptr
            .checked_add((idx as u32).checked_mul(8).ok_or(ERRNO_FAULT)?)
            .ok_or(ERRNO_FAULT)?;
        let ptr = read_u32(mem, base)? as usize;
        let len = read_u32(mem, base + 4)? as usize;
        let end = ptr.checked_add(len).ok_or(ERRNO_FAULT)?;
        if end > mem.len() {
            return Err(ERRNO_FAULT);
        }
        out.push((ptr, len));
    }
    Ok(out)
}

fn filetype_from_mode(mode: libc::mode_t) -> u8 {
    match mode & libc::S_IFMT {
        libc::S_IFBLK => FILETYPE_BLOCK_DEVICE,
        libc::S_IFCHR => FILETYPE_CHARACTER_DEVICE,
        libc::S_IFDIR => FILETYPE_DIRECTORY,
        libc::S_IFREG => FILETYPE_REGULAR_FILE,
        libc::S_IFLNK => FILETYPE_SYMBOLIC_LINK,
        _ => FILETYPE_UNKNOWN,
    }
}

fn ts_ns(sec: i64, nsec: i64) -> u64 {
    if sec < 0 {
        0
    } else {
        (sec as u64)
            .saturating_mul(1_000_000_000)
            .saturating_add(nsec.max(0) as u64)
    }
}

#[allow(clippy::unnecessary_cast)]
fn write_filestat(mem: &mut [u8], ptr: u32, st: &libc::stat) -> Result<(), i32> {
    let i = ptr as usize;
    let buf = mem.get_mut(i..i + 64).ok_or(ERRNO_FAULT)?;
    buf.fill(0);
    buf[0..8].copy_from_slice(&(st.st_dev as u64).to_le_bytes());
    buf[8..16].copy_from_slice(&(st.st_ino as u64).to_le_bytes());
    buf[16] = filetype_from_mode(st.st_mode);
    buf[24..32].copy_from_slice(&(st.st_nlink as u64).to_le_bytes());
    buf[32..40].copy_from_slice(&(st.st_size.max(0) as u64).to_le_bytes());
    buf[40..48].copy_from_slice(&ts_ns(st.st_atime as i64, st.st_atime_nsec as i64).to_le_bytes());
    buf[48..56].copy_from_slice(&ts_ns(st.st_mtime as i64, st.st_mtime_nsec as i64).to_le_bytes());
    buf[56..64].copy_from_slice(&ts_ns(st.st_ctime as i64, st.st_ctime_nsec as i64).to_le_bytes());
    Ok(())
}

fn write_fdstat(
    mem: &mut [u8],
    ptr: u32,
    filetype: u8,
    flags: u16,
    rights_base: u64,
    rights_inh: u64,
) -> Result<(), i32> {
    let i = ptr as usize;
    let buf = mem.get_mut(i..i + 24).ok_or(ERRNO_FAULT)?;
    buf.fill(0);
    buf[0] = filetype;
    buf[2..4].copy_from_slice(&flags.to_le_bytes());
    buf[8..16].copy_from_slice(&rights_base.to_le_bytes());
    buf[16..24].copy_from_slice(&rights_inh.to_le_bytes());
    Ok(())
}

enum Resolved {
    RootDir(OwnedFd),
    Entry {
        parent: OwnedFd,
        name: CString,
        must_be_dir: bool,
    },
}

fn dup_fd(fd: RawFd) -> Result<OwnedFd, i32> {
    let raw = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
    if raw < 0 {
        Err(last_errno())
    } else {
        Ok(unsafe { OwnedFd::from_raw_fd(raw) })
    }
}

fn readlink_at(dir: RawFd, name: &CStr) -> Result<String, i32> {
    let mut buf = vec![0u8; 4096];
    let n = unsafe { libc::readlinkat(dir, name.as_ptr(), buf.as_mut_ptr() as *mut _, buf.len()) };
    if n < 0 {
        return Err(last_errno());
    }
    buf.truncate(n as usize);
    String::from_utf8(buf).map_err(|_| ERRNO_INVAL)
}

fn resolve_path(root_fd: RawFd, rel_path: &str, follow_last: bool) -> Result<Resolved, i32> {
    if rel_path.contains('\0') {
        return Err(ERRNO_INVAL);
    }
    if rel_path.starts_with('/') {
        return Err(ERRNO_NOTCAPABLE);
    }
    let mut must_be_dir = rel_path.ends_with('/');
    let mut queue: VecDeque<String> = rel_path
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .map(str::to_string)
        .collect();
    let mut stack: Vec<OwnedFd> = Vec::new();
    let mut symlinks = 0usize;

    while let Some(comp) = queue.pop_front() {
        if comp == ".." {
            if stack.pop().is_none() {
                return Err(ERRNO_NOTCAPABLE);
            }
            continue;
        }
        let cur_fd = stack.last().map_or(root_fd, AsRawFd::as_raw_fd);
        let cname = CString::new(comp.as_str()).map_err(|_| ERRNO_INVAL)?;
        let is_last = queue.is_empty();
        if !is_last {
            let opened = unsafe {
                libc::openat(
                    cur_fd,
                    cname.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
            };
            if opened >= 0 {
                stack.push(unsafe { OwnedFd::from_raw_fd(opened) });
                continue;
            }
            let os_err = std::io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or(libc::EIO);
            if (os_err == libc::ELOOP || os_err == libc::ENOTDIR)
                && let Ok(target) = readlink_at(cur_fd, &cname)
            {
                symlinks += 1;
                if symlinks > 40 {
                    return Err(ERRNO_LOOP);
                }
                if target.starts_with('/') {
                    return Err(ERRNO_NOTCAPABLE);
                }
                let mut parts: Vec<String> = target
                    .split('/')
                    .filter(|s| !s.is_empty() && *s != ".")
                    .map(str::to_string)
                    .collect();
                while let Some(p) = parts.pop() {
                    queue.push_front(p);
                }
                continue;
            }
            return Err(map_os_errno(os_err));
        }

        if follow_last {
            match readlink_at(cur_fd, &cname) {
                Ok(target) => {
                    symlinks += 1;
                    if symlinks > 40 {
                        return Err(ERRNO_LOOP);
                    }
                    if target.starts_with('/') {
                        return Err(ERRNO_NOTCAPABLE);
                    }
                    if target.ends_with('/') {
                        must_be_dir = true;
                    }
                    let mut parts: Vec<String> = target
                        .split('/')
                        .filter(|s| !s.is_empty() && *s != ".")
                        .map(str::to_string)
                        .collect();
                    while let Some(p) = parts.pop() {
                        queue.push_front(p);
                    }
                    continue;
                }
                Err(ERRNO_INVAL) | Err(ERRNO_NOENT) => (),
                Err(e) => return Err(e),
            }
        }
        let parent = match stack.pop() {
            Some(fd) => fd,
            None => dup_fd(root_fd)?,
        };
        return Ok(Resolved::Entry {
            parent,
            name: cname,
            must_be_dir,
        });
    }

    let dir = match stack.pop() {
        Some(fd) => fd,
        None => dup_fd(root_fd)?,
    };
    Ok(Resolved::RootDir(dir))
}

fn make_timespecs(atim: u64, mtim: u64, flags: u16) -> [libc::timespec; 2] {
    let at = if flags & FSTFLAGS_ATIM_NOW != 0 {
        libc::timespec {
            tv_sec: 0,
            tv_nsec: libc::UTIME_NOW,
        }
    } else if flags & FSTFLAGS_ATIM != 0 {
        libc::timespec {
            tv_sec: (atim / 1_000_000_000) as libc::time_t,
            tv_nsec: (atim % 1_000_000_000) as libc::c_long,
        }
    } else {
        libc::timespec {
            tv_sec: 0,
            tv_nsec: libc::UTIME_OMIT,
        }
    };
    let mt = if flags & FSTFLAGS_MTIM_NOW != 0 {
        libc::timespec {
            tv_sec: 0,
            tv_nsec: libc::UTIME_NOW,
        }
    } else if flags & FSTFLAGS_MTIM != 0 {
        libc::timespec {
            tv_sec: (mtim / 1_000_000_000) as libc::time_t,
            tv_nsec: (mtim % 1_000_000_000) as libc::c_long,
        }
    } else {
        libc::timespec {
            tv_sec: 0,
            tv_nsec: libc::UTIME_OMIT,
        }
    };
    [at, mt]
}

fn clock_to_posix(id: u32) -> Result<libc::clockid_t, i32> {
    match id {
        0 => Ok(libc::CLOCK_REALTIME),
        1 => Ok(libc::CLOCK_MONOTONIC),
        2 => Ok(libc::CLOCK_PROCESS_CPUTIME_ID),
        3 => Ok(libc::CLOCK_THREAD_CPUTIME_ID),
        _ => Err(ERRNO_INVAL),
    }
}

#[allow(clippy::unnecessary_cast)]
fn clock_now(id: u32) -> Result<u64, i32> {
    let cid = clock_to_posix(id)?;
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if unsafe { libc::clock_gettime(cid, &mut ts) } != 0 {
        return Err(last_errno());
    }
    Ok(ts_ns(ts.tv_sec as i64, ts.tv_nsec as i64))
}

#[cfg(target_os = "linux")]
fn fill_random(buf: &mut [u8]) -> Result<(), i32> {
    let mut done = 0usize;
    while done < buf.len() {
        let n = unsafe {
            libc::getrandom(
                buf[done..].as_mut_ptr() as *mut libc::c_void,
                buf.len() - done,
                0,
            )
        };
        if n < 0 {
            let err = std::io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or(libc::EIO);
            if err == libc::EINTR {
                continue;
            }
            return Err(map_os_errno(err));
        }
        done += n as usize;
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn fill_random(buf: &mut [u8]) -> Result<(), i32> {
    let mut f = File::open("/dev/urandom").map_err(|e| map_io_err(&e))?;
    std::io::Read::read_exact(&mut f, buf).map_err(|e| map_io_err(&e))
}

fn read_dir_entries(dir_fd: RawFd) -> Result<Vec<(u64, u8, Vec<u8>)>, i32> {
    let dot = c".";
    let raw = unsafe {
        libc::openat(
            dir_fd,
            dot.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    if raw < 0 {
        return Err(last_errno());
    }
    let dirp = unsafe { libc::fdopendir(raw) };
    if dirp.is_null() {
        unsafe { libc::close(raw) };
        return Err(last_errno());
    }
    let mut entries = Vec::new();
    loop {
        let ent = unsafe { libc::readdir(dirp) };
        if ent.is_null() {
            break;
        }
        let d = unsafe { &*ent };
        let name = unsafe { CStr::from_ptr(d.d_name.as_ptr()) }
            .to_bytes()
            .to_vec();
        let dtype = match d.d_type {
            libc::DT_BLK => FILETYPE_BLOCK_DEVICE,
            libc::DT_CHR => FILETYPE_CHARACTER_DEVICE,
            libc::DT_DIR => FILETYPE_DIRECTORY,
            libc::DT_REG => FILETYPE_REGULAR_FILE,
            libc::DT_LNK => FILETYPE_SYMBOLIC_LINK,
            _ => {
                let mut st: libc::stat = unsafe { std::mem::zeroed() };
                let ok = unsafe {
                    libc::fstatat(
                        dir_fd,
                        d.d_name.as_ptr(),
                        &mut st,
                        libc::AT_SYMLINK_NOFOLLOW,
                    )
                };
                if ok == 0 {
                    filetype_from_mode(st.st_mode)
                } else {
                    FILETYPE_UNKNOWN
                }
            }
        };
        entries.push((d.d_ino, dtype, name));
    }
    unsafe { libc::closedir(dirp) };
    Ok(entries)
}

pub fn add_to_linker_sync<T: 'static>(
    linker: &mut Linker<T>,
    get: fn(&mut T) -> &mut WasiP1Ctx,
) -> wasmtime::Result<()> {
    let m = "wasi_snapshot_preview1";

    linker.func_wrap(
        m,
        "args_sizes_get",
        move |mut caller: Caller<'_, T>,
              argc_ptr: i32,
              buf_size_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let (argc, total) = {
                let ctx = get(caller.data_mut());
                let total: usize = ctx.args.iter().map(|a| a.len() + 1).sum();
                (ctx.args.len() as u32, total as u32)
            };
            let data = mem.data_mut(&mut caller);
            if write_u32(data, argc_ptr as u32, argc).is_err()
                || write_u32(data, buf_size_ptr as u32, total).is_err()
            {
                return Ok(ERRNO_FAULT);
            }
            Ok(ERRNO_SUCCESS)
        },
    )?;

    linker.func_wrap(
        m,
        "args_get",
        move |mut caller: Caller<'_, T>, argv_ptr: i32, buf_ptr: i32| -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let args = get(caller.data_mut()).args.clone();
            let data = mem.data_mut(&mut caller);
            let mut ptr = argv_ptr as u32;
            let mut buf = buf_ptr as u32;
            for arg in &args {
                if write_u32(data, ptr, buf).is_err()
                    || write_bytes(data, buf, arg).is_err()
                    || write_bytes(data, buf + arg.len() as u32, &[0]).is_err()
                {
                    return Ok(ERRNO_FAULT);
                }
                ptr += 4;
                buf += arg.len() as u32 + 1;
            }
            Ok(ERRNO_SUCCESS)
        },
    )?;

    linker.func_wrap(
        m,
        "environ_sizes_get",
        move |mut caller: Caller<'_, T>,
              count_ptr: i32,
              buf_size_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let (count, total) = {
                let ctx = get(caller.data_mut());
                let total: usize = ctx.envs.iter().map(|e| e.len() + 1).sum();
                (ctx.envs.len() as u32, total as u32)
            };
            let data = mem.data_mut(&mut caller);
            if write_u32(data, count_ptr as u32, count).is_err()
                || write_u32(data, buf_size_ptr as u32, total).is_err()
            {
                return Ok(ERRNO_FAULT);
            }
            Ok(ERRNO_SUCCESS)
        },
    )?;

    linker.func_wrap(
        m,
        "environ_get",
        move |mut caller: Caller<'_, T>, env_ptr: i32, buf_ptr: i32| -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let envs = get(caller.data_mut()).envs.clone();
            let data = mem.data_mut(&mut caller);
            let mut ptr = env_ptr as u32;
            let mut buf = buf_ptr as u32;
            for env in &envs {
                if write_u32(data, ptr, buf).is_err()
                    || write_bytes(data, buf, env).is_err()
                    || write_bytes(data, buf + env.len() as u32, &[0]).is_err()
                {
                    return Ok(ERRNO_FAULT);
                }
                ptr += 4;
                buf += env.len() as u32 + 1;
            }
            Ok(ERRNO_SUCCESS)
        },
    )?;

    linker.func_wrap(
        m,
        "clock_res_get",
        move |mut caller: Caller<'_, T>, id: i32, res_ptr: i32| -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let cid = match clock_to_posix(id as u32) {
                Ok(c) => c,
                Err(e) => return Ok(e),
            };
            let mut ts = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            if unsafe { libc::clock_getres(cid, &mut ts) } != 0 {
                return Ok(last_errno());
            }
            #[allow(clippy::unnecessary_cast)]
            let ns = ts_ns(ts.tv_sec as i64, ts.tv_nsec as i64).max(1);
            Ok(write_u64(mem.data_mut(&mut caller), res_ptr as u32, ns)
                .err()
                .unwrap_or(ERRNO_SUCCESS))
        },
    )?;

    linker.func_wrap(
        m,
        "clock_time_get",
        move |mut caller: Caller<'_, T>,
              id: i32,
              _precision: i64,
              time_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let ns = match clock_now(id as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            Ok(write_u64(mem.data_mut(&mut caller), time_ptr as u32, ns)
                .err()
                .unwrap_or(ERRNO_SUCCESS))
        },
    )?;

    linker.func_wrap(
        m,
        "fd_advise",
        move |mut caller: Caller<'_, T>, fd: i32, _offset: i64, _len: i64, _advice: i32| -> i32 {
            if get(caller.data_mut()).fds.contains_key(&(fd as u32)) {
                ERRNO_SUCCESS
            } else {
                ERRNO_BADF
            }
        },
    )?;

    linker.func_wrap(
        m,
        "fd_allocate",
        move |mut caller: Caller<'_, T>, fd: i32, offset: i64, len: i64| -> i32 {
            let ctx = get(caller.data_mut());
            match ctx.fds.get(&(fd as u32)) {
                Some(FdEntry::File { file, writable, .. }) => {
                    if !*writable {
                        return ERRNO_PERM;
                    }
                    let Some(end) = (offset as u64).checked_add(len as u64) else {
                        return ERRNO_FBIG;
                    };
                    let Ok(meta) = file.metadata() else {
                        return ERRNO_IO;
                    };
                    if end > meta.len()
                        && let Err(e) = file.set_len(end)
                    {
                        return map_io_err(&e);
                    }
                    ERRNO_SUCCESS
                }
                Some(_) => ERRNO_BADF,
                None => ERRNO_BADF,
            }
        },
    )?;

    linker.func_wrap(
        m,
        "fd_close",
        move |mut caller: Caller<'_, T>, fd: i32| -> i32 {
            if get(caller.data_mut()).fds.remove(&(fd as u32)).is_some() {
                ERRNO_SUCCESS
            } else {
                ERRNO_BADF
            }
        },
    )?;

    linker.func_wrap(
        m,
        "fd_datasync",
        move |mut caller: Caller<'_, T>, fd: i32| -> i32 {
            match get(caller.data_mut()).fds.get(&(fd as u32)) {
                Some(FdEntry::File { file, .. }) => file
                    .sync_data()
                    .err()
                    .map_or(ERRNO_SUCCESS, |e| map_io_err(&e)),
                Some(FdEntry::Dir { .. }) => ERRNO_SUCCESS,
                Some(_) => ERRNO_INVAL,
                None => ERRNO_BADF,
            }
        },
    )?;

    linker.func_wrap(
        m,
        "fd_sync",
        move |mut caller: Caller<'_, T>, fd: i32| -> i32 {
            match get(caller.data_mut()).fds.get(&(fd as u32)) {
                Some(FdEntry::File { file, .. }) => file
                    .sync_all()
                    .err()
                    .map_or(ERRNO_SUCCESS, |e| map_io_err(&e)),
                Some(FdEntry::Dir { .. }) => ERRNO_SUCCESS,
                Some(_) => ERRNO_INVAL,
                None => ERRNO_BADF,
            }
        },
    )?;

    linker.func_wrap(
        m,
        "fd_fdstat_get",
        move |mut caller: Caller<'_, T>, fd: i32, stat_ptr: i32| -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let info = match get(caller.data_mut()).fds.get(&(fd as u32)) {
                Some(FdEntry::StdinNull | FdEntry::StdinPipe(_)) => (
                    FILETYPE_CHARACTER_DEVICE,
                    0u16,
                    RIGHT_FD_READ | (1 << 27),
                    0u64,
                ),
                Some(FdEntry::StdoutNull | FdEntry::StdoutPipe(_) | FdEntry::StdoutMem(_)) => (
                    FILETYPE_CHARACTER_DEVICE,
                    0u16,
                    RIGHT_FD_WRITE | (1 << 27),
                    0u64,
                ),
                Some(FdEntry::File {
                    writable, flags, ..
                }) => {
                    let r = if *writable {
                        RIGHTS_FILE_RW
                    } else {
                        RIGHTS_FILE_RO
                    };
                    (FILETYPE_REGULAR_FILE, *flags, r, 0u64)
                }
                Some(FdEntry::Dir { writable, .. }) => {
                    let base = if *writable {
                        RIGHTS_DIR_RW
                    } else {
                        RIGHTS_DIR_RO
                    };
                    let inh = if *writable {
                        RIGHTS_DIR_RW | RIGHTS_FILE_RW
                    } else {
                        RIGHTS_DIR_RO | RIGHTS_FILE_RO
                    };
                    (FILETYPE_DIRECTORY, 0u16, base, inh)
                }
                None => return Ok(ERRNO_BADF),
            };
            Ok(write_fdstat(
                mem.data_mut(&mut caller),
                stat_ptr as u32,
                info.0,
                info.1,
                info.2,
                info.3,
            )
            .err()
            .unwrap_or(ERRNO_SUCCESS))
        },
    )?;

    linker.func_wrap(
        m,
        "fd_fdstat_set_flags",
        move |mut caller: Caller<'_, T>, fd: i32, flags: i32| -> i32 {
            let new_flags = flags as u16;
            match get(caller.data_mut()).fds.get_mut(&(fd as u32)) {
                Some(FdEntry::File { file, flags: f, .. }) => {
                    let cur = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
                    if cur < 0 {
                        return last_errno();
                    }
                    let mut next = cur & !(libc::O_APPEND | libc::O_NONBLOCK);
                    if new_flags & FDFLAGS_APPEND != 0 {
                        next |= libc::O_APPEND;
                    }
                    if new_flags & FDFLAGS_NONBLOCK != 0 {
                        next |= libc::O_NONBLOCK;
                    }
                    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, next) } < 0 {
                        return last_errno();
                    }
                    *f = new_flags;
                    ERRNO_SUCCESS
                }
                Some(FdEntry::Dir { .. }) => ERRNO_SUCCESS,
                Some(_) => ERRNO_SUCCESS,
                None => ERRNO_BADF,
            }
        },
    )?;

    linker.func_wrap(
        m,
        "fd_fdstat_set_rights",
        move |mut caller: Caller<'_, T>, fd: i32, _base: i64, _inh: i64| -> i32 {
            if get(caller.data_mut()).fds.contains_key(&(fd as u32)) {
                ERRNO_SUCCESS
            } else {
                ERRNO_BADF
            }
        },
    )?;

    linker.func_wrap(
        m,
        "fd_filestat_get",
        move |mut caller: Caller<'_, T>, fd: i32, buf_ptr: i32| -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            let rc = match get(caller.data_mut()).fds.get(&(fd as u32)) {
                Some(FdEntry::File { file, .. }) => unsafe {
                    libc::fstat(file.as_raw_fd(), &mut st)
                },
                Some(FdEntry::Dir { fd, .. }) => unsafe { libc::fstat(fd.as_raw_fd(), &mut st) },
                Some(FdEntry::StdinPipe(f) | FdEntry::StdoutPipe(f)) => unsafe {
                    libc::fstat(f.as_raw_fd(), &mut st)
                },
                Some(FdEntry::StdinNull | FdEntry::StdoutNull | FdEntry::StdoutMem(_)) => {
                    st.st_mode = libc::S_IFCHR;
                    0
                }
                None => return Ok(ERRNO_BADF),
            };
            if rc != 0 {
                return Ok(last_errno());
            }
            Ok(
                write_filestat(mem.data_mut(&mut caller), buf_ptr as u32, &st)
                    .err()
                    .unwrap_or(ERRNO_SUCCESS),
            )
        },
    )?;

    linker.func_wrap(
        m,
        "fd_filestat_set_size",
        move |mut caller: Caller<'_, T>, fd: i32, size: i64| -> i32 {
            match get(caller.data_mut()).fds.get(&(fd as u32)) {
                Some(FdEntry::File { file, writable, .. }) => {
                    if !*writable {
                        return ERRNO_PERM;
                    }
                    file.set_len(size as u64)
                        .err()
                        .map_or(ERRNO_SUCCESS, |e| map_io_err(&e))
                }
                Some(_) => ERRNO_INVAL,
                None => ERRNO_BADF,
            }
        },
    )?;

    linker.func_wrap(
        m,
        "fd_filestat_set_times",
        move |mut caller: Caller<'_, T>, fd: i32, atim: i64, mtim: i64, flags: i32| -> i32 {
            let raw = match get(caller.data_mut()).fds.get(&(fd as u32)) {
                Some(FdEntry::File { file, writable, .. }) => {
                    if !*writable {
                        return ERRNO_PERM;
                    }
                    file.as_raw_fd()
                }
                Some(FdEntry::Dir { fd, writable, .. }) => {
                    if !*writable {
                        return ERRNO_PERM;
                    }
                    fd.as_raw_fd()
                }
                Some(_) => return ERRNO_INVAL,
                None => return ERRNO_BADF,
            };
            let times = make_timespecs(atim as u64, mtim as u64, flags as u16);
            if unsafe { libc::futimens(raw, times.as_ptr()) } != 0 {
                last_errno()
            } else {
                ERRNO_SUCCESS
            }
        },
    )?;

    linker.func_wrap(
        m,
        "fd_prestat_get",
        move |mut caller: Caller<'_, T>, fd: i32, buf_ptr: i32| -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let len = match get(caller.data_mut()).fds.get(&(fd as u32)) {
                Some(FdEntry::Dir {
                    guest_path: Some(path),
                    ..
                }) => path.len() as u32,
                _ => return Ok(ERRNO_BADF),
            };
            let data = mem.data_mut(&mut caller);
            let i = buf_ptr as usize;
            let Some(buf) = data.get_mut(i..i + 8) else {
                return Ok(ERRNO_FAULT);
            };
            buf.fill(0);
            buf[0] = 0;
            buf[4..8].copy_from_slice(&len.to_le_bytes());
            Ok(ERRNO_SUCCESS)
        },
    )?;

    linker.func_wrap(
        m,
        "fd_prestat_dir_name",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              path_ptr: i32,
              path_len: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let name = match get(caller.data_mut()).fds.get(&(fd as u32)) {
                Some(FdEntry::Dir {
                    guest_path: Some(path),
                    ..
                }) => path.as_bytes().to_vec(),
                _ => return Ok(ERRNO_BADF),
            };
            if (path_len as usize) < name.len() {
                return Ok(ERRNO_NAMETOOLONG);
            }
            Ok(
                write_bytes(mem.data_mut(&mut caller), path_ptr as u32, &name)
                    .err()
                    .unwrap_or(ERRNO_SUCCESS),
            )
        },
    )?;

    linker.func_wrap(
        m,
        "fd_read",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              iovs_ptr: i32,
              iovs_len: i32,
              nread_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let iovs = match read_iovs(mem.data(&caller), iovs_ptr as u32, iovs_len as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let mut total = 0usize;
            let err = {
                let (data, store_data) = mem.data_and_store_mut(&mut caller);
                let ctx = get(store_data);
                match ctx.fds.get_mut(&(fd as u32)) {
                    Some(FdEntry::StdinNull) => ERRNO_SUCCESS,
                    Some(FdEntry::StdinPipe(f) | FdEntry::File { file: f, .. }) => {
                        let mut code = ERRNO_SUCCESS;
                        for (ptr, len) in iovs {
                            if len == 0 {
                                continue;
                            }
                            match f.read(&mut data[ptr..ptr + len]) {
                                Ok(0) => break,
                                Ok(n) => {
                                    total += n;
                                    if n < len {
                                        break;
                                    }
                                }
                                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                                Err(e) => {
                                    if total == 0 {
                                        code = map_io_err(&e);
                                    }
                                    break;
                                }
                            }
                        }
                        code
                    }
                    Some(FdEntry::Dir { .. }) => ERRNO_ISDIR,
                    Some(_) => ERRNO_BADF,
                    None => ERRNO_BADF,
                }
            };
            if err != ERRNO_SUCCESS {
                return Ok(err);
            }
            Ok(
                write_u32(mem.data_mut(&mut caller), nread_ptr as u32, total as u32)
                    .err()
                    .unwrap_or(ERRNO_SUCCESS),
            )
        },
    )?;

    linker.func_wrap(
        m,
        "fd_pread",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              iovs_ptr: i32,
              iovs_len: i32,
              offset: i64,
              nread_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let iovs = match read_iovs(mem.data(&caller), iovs_ptr as u32, iovs_len as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let mut total = 0usize;
            let err = {
                let (data, store_data) = mem.data_and_store_mut(&mut caller);
                let ctx = get(store_data);
                match ctx.fds.get(&(fd as u32)) {
                    Some(FdEntry::File { file, .. }) => {
                        let raw = file.as_raw_fd();
                        let mut cur = offset;
                        let mut code = ERRNO_SUCCESS;
                        for (ptr, len) in iovs {
                            if len == 0 {
                                continue;
                            }
                            let n = unsafe {
                                libc::pread(
                                    raw,
                                    data[ptr..ptr + len].as_mut_ptr() as *mut _,
                                    len,
                                    cur,
                                )
                            };
                            if n < 0 {
                                if total == 0 {
                                    code = last_errno();
                                }
                                break;
                            }
                            let n = n as usize;
                            total += n;
                            cur += n as i64;
                            if n < len {
                                break;
                            }
                        }
                        code
                    }
                    Some(FdEntry::Dir { .. }) => ERRNO_ISDIR,
                    Some(_) => ERRNO_SPIPE,
                    None => ERRNO_BADF,
                }
            };
            if err != ERRNO_SUCCESS {
                return Ok(err);
            }
            Ok(
                write_u32(mem.data_mut(&mut caller), nread_ptr as u32, total as u32)
                    .err()
                    .unwrap_or(ERRNO_SUCCESS),
            )
        },
    )?;

    linker.func_wrap(
        m,
        "fd_write",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              iovs_ptr: i32,
              iovs_len: i32,
              nwritten_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let iovs = match read_iovs(mem.data(&caller), iovs_ptr as u32, iovs_len as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let mut total = 0usize;
            let err = {
                let (data, store_data) = mem.data_and_store_mut(&mut caller);
                let ctx = get(store_data);
                match ctx.fds.get_mut(&(fd as u32)) {
                    Some(FdEntry::StdoutNull) => {
                        for (_, len) in iovs {
                            total += len;
                        }
                        ERRNO_SUCCESS
                    }
                    Some(FdEntry::StdoutMem(pipe)) => {
                        for (ptr, len) in iovs {
                            total += pipe.write_bytes(&data[ptr..ptr + len]);
                        }
                        ERRNO_SUCCESS
                    }
                    Some(FdEntry::StdoutPipe(f)) => {
                        let mut code = ERRNO_SUCCESS;
                        for (ptr, len) in iovs {
                            if len == 0 {
                                continue;
                            }
                            match f.write(&data[ptr..ptr + len]) {
                                Ok(n) => {
                                    total += n;
                                    if n < len {
                                        break;
                                    }
                                }
                                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                                Err(e) => {
                                    if total == 0 {
                                        code = map_io_err(&e);
                                    }
                                    break;
                                }
                            }
                        }
                        code
                    }
                    Some(FdEntry::File { file, writable, .. }) => {
                        if !*writable {
                            ERRNO_PERM
                        } else {
                            let mut code = ERRNO_SUCCESS;
                            for (ptr, len) in iovs {
                                if len == 0 {
                                    continue;
                                }
                                match file.write(&data[ptr..ptr + len]) {
                                    Ok(n) => {
                                        total += n;
                                        if n < len {
                                            break;
                                        }
                                    }
                                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                                        continue;
                                    }
                                    Err(e) => {
                                        if total == 0 {
                                            code = map_io_err(&e);
                                        }
                                        break;
                                    }
                                }
                            }
                            code
                        }
                    }
                    Some(FdEntry::Dir { .. }) => ERRNO_ISDIR,
                    Some(_) => ERRNO_BADF,
                    None => ERRNO_BADF,
                }
            };
            if err != ERRNO_SUCCESS {
                return Ok(err);
            }
            Ok(
                write_u32(mem.data_mut(&mut caller), nwritten_ptr as u32, total as u32)
                    .err()
                    .unwrap_or(ERRNO_SUCCESS),
            )
        },
    )?;

    linker.func_wrap(
        m,
        "fd_pwrite",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              iovs_ptr: i32,
              iovs_len: i32,
              offset: i64,
              nwritten_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let iovs = match read_iovs(mem.data(&caller), iovs_ptr as u32, iovs_len as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let mut total = 0usize;
            let err = {
                let (data, store_data) = mem.data_and_store_mut(&mut caller);
                let ctx = get(store_data);
                match ctx.fds.get(&(fd as u32)) {
                    Some(FdEntry::File { file, writable, .. }) => {
                        if !*writable {
                            ERRNO_PERM
                        } else {
                            let raw = file.as_raw_fd();
                            let mut cur = offset;
                            let mut code = ERRNO_SUCCESS;
                            for (ptr, len) in iovs {
                                if len == 0 {
                                    continue;
                                }
                                let n = unsafe {
                                    libc::pwrite(
                                        raw,
                                        data[ptr..ptr + len].as_ptr() as *const _,
                                        len,
                                        cur,
                                    )
                                };
                                if n < 0 {
                                    if total == 0 {
                                        code = last_errno();
                                    }
                                    break;
                                }
                                let n = n as usize;
                                total += n;
                                cur += n as i64;
                                if n < len {
                                    break;
                                }
                            }
                            code
                        }
                    }
                    Some(FdEntry::Dir { .. }) => ERRNO_ISDIR,
                    Some(_) => ERRNO_SPIPE,
                    None => ERRNO_BADF,
                }
            };
            if err != ERRNO_SUCCESS {
                return Ok(err);
            }
            Ok(
                write_u32(mem.data_mut(&mut caller), nwritten_ptr as u32, total as u32)
                    .err()
                    .unwrap_or(ERRNO_SUCCESS),
            )
        },
    )?;

    linker.func_wrap(
        m,
        "fd_readdir",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              buf_ptr: i32,
              buf_len: i32,
              cookie: i64,
              bufused_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let dir_fd = match get(caller.data_mut()).dir(fd as u32) {
                Ok((d, _)) => d,
                Err(e) => return Ok(e),
            };
            let entries = match read_dir_entries(dir_fd) {
                Ok(e) => e,
                Err(e) => return Ok(e),
            };
            let data = mem.data_mut(&mut caller);
            let start = buf_ptr as usize;
            let cap = buf_len as usize;
            let Some(out) = data.get_mut(start..start.saturating_add(cap)) else {
                return Ok(ERRNO_FAULT);
            };
            let mut written = 0usize;
            for (idx, (ino, dtype, name)) in entries.iter().enumerate().skip(cookie as usize) {
                let mut hdr = [0u8; 24];
                hdr[0..8].copy_from_slice(&((idx + 1) as u64).to_le_bytes());
                hdr[8..16].copy_from_slice(&ino.to_le_bytes());
                hdr[16..20].copy_from_slice(&(name.len() as u32).to_le_bytes());
                hdr[20] = *dtype;
                let htake = (cap - written).min(24);
                out[written..written + htake].copy_from_slice(&hdr[..htake]);
                written += htake;
                if written == cap {
                    break;
                }
                let ntake = (cap - written).min(name.len());
                out[written..written + ntake].copy_from_slice(&name[..ntake]);
                written += ntake;
                if written == cap {
                    break;
                }
            }
            Ok(write_u32(data, bufused_ptr as u32, written as u32)
                .err()
                .unwrap_or(ERRNO_SUCCESS))
        },
    )?;

    linker.func_wrap(
        m,
        "fd_renumber",
        move |mut caller: Caller<'_, T>, from: i32, to: i32| -> i32 {
            let ctx = get(caller.data_mut());
            let from = from as u32;
            let to = to as u32;
            if from == to {
                return if ctx.fds.contains_key(&from) {
                    ERRNO_SUCCESS
                } else {
                    ERRNO_BADF
                };
            }
            let Some(entry) = ctx.fds.remove(&from) else {
                return ERRNO_BADF;
            };
            ctx.fds.insert(to, entry);
            ERRNO_SUCCESS
        },
    )?;

    linker.func_wrap(
        m,
        "fd_seek",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              offset: i64,
              whence: i32,
              newoffset_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let w = match whence {
                0 => libc::SEEK_SET,
                1 => libc::SEEK_CUR,
                2 => libc::SEEK_END,
                _ => return Ok(ERRNO_INVAL),
            };
            let pos = match get(caller.data_mut()).fds.get(&(fd as u32)) {
                Some(FdEntry::File { file, .. }) => {
                    let p = unsafe { libc::lseek(file.as_raw_fd(), offset, w) };
                    if p < 0 {
                        return Ok(last_errno());
                    }
                    p as u64
                }
                Some(FdEntry::Dir { .. }) => return Ok(ERRNO_ISDIR),
                Some(_) => return Ok(ERRNO_SPIPE),
                None => return Ok(ERRNO_BADF),
            };
            Ok(
                write_u64(mem.data_mut(&mut caller), newoffset_ptr as u32, pos)
                    .err()
                    .unwrap_or(ERRNO_SUCCESS),
            )
        },
    )?;

    linker.func_wrap(
        m,
        "fd_tell",
        move |mut caller: Caller<'_, T>, fd: i32, offset_ptr: i32| -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let pos = match get(caller.data_mut()).fds.get(&(fd as u32)) {
                Some(FdEntry::File { file, .. }) => {
                    let p = unsafe { libc::lseek(file.as_raw_fd(), 0, libc::SEEK_CUR) };
                    if p < 0 {
                        return Ok(last_errno());
                    }
                    p as u64
                }
                Some(FdEntry::Dir { .. }) => return Ok(ERRNO_ISDIR),
                Some(_) => return Ok(ERRNO_SPIPE),
                None => return Ok(ERRNO_BADF),
            };
            Ok(write_u64(mem.data_mut(&mut caller), offset_ptr as u32, pos)
                .err()
                .unwrap_or(ERRNO_SUCCESS))
        },
    )?;

    linker.func_wrap(
        m,
        "path_create_directory",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              path_ptr: i32,
              path_len: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let rel = match read_str(mem.data(&caller), path_ptr as u32, path_len as u32) {
                Ok(s) => s,
                Err(e) => return Ok(e),
            };
            let (dir_fd, writable) = match get(caller.data_mut()).dir(fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            if !writable {
                return Ok(ERRNO_PERM);
            }
            match resolve_path(dir_fd, &rel, false) {
                Ok(Resolved::Entry { parent, name, .. }) => {
                    if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o777) } != 0 {
                        Ok(last_errno())
                    } else {
                        Ok(ERRNO_SUCCESS)
                    }
                }
                Ok(Resolved::RootDir(_)) => Ok(ERRNO_EXIST),
                Err(e) => Ok(e),
            }
        },
    )?;

    linker.func_wrap(
        m,
        "path_filestat_get",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              flags: i32,
              path_ptr: i32,
              path_len: i32,
              buf_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let rel = match read_str(mem.data(&caller), path_ptr as u32, path_len as u32) {
                Ok(s) => s,
                Err(e) => return Ok(e),
            };
            let (dir_fd, _) = match get(caller.data_mut()).dir(fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let follow = (flags as u32 & LOOKUP_SYMLINK_FOLLOW) != 0;
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            match resolve_path(dir_fd, &rel, follow) {
                Ok(Resolved::RootDir(dir)) => {
                    if unsafe { libc::fstat(dir.as_raw_fd(), &mut st) } != 0 {
                        return Ok(last_errno());
                    }
                }
                Ok(Resolved::Entry {
                    parent,
                    name,
                    must_be_dir,
                }) => {
                    if unsafe {
                        libc::fstatat(
                            parent.as_raw_fd(),
                            name.as_ptr(),
                            &mut st,
                            libc::AT_SYMLINK_NOFOLLOW,
                        )
                    } != 0
                    {
                        return Ok(last_errno());
                    }
                    if must_be_dir && (st.st_mode & libc::S_IFMT) != libc::S_IFDIR {
                        return Ok(ERRNO_NOTDIR);
                    }
                }
                Err(e) => return Ok(e),
            }
            Ok(
                write_filestat(mem.data_mut(&mut caller), buf_ptr as u32, &st)
                    .err()
                    .unwrap_or(ERRNO_SUCCESS),
            )
        },
    )?;

    linker.func_wrap(
        m,
        "path_filestat_set_times",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              flags: i32,
              path_ptr: i32,
              path_len: i32,
              atim: i64,
              mtim: i64,
              fst_flags: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let rel = match read_str(mem.data(&caller), path_ptr as u32, path_len as u32) {
                Ok(s) => s,
                Err(e) => return Ok(e),
            };
            let (dir_fd, writable) = match get(caller.data_mut()).dir(fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            if !writable {
                return Ok(ERRNO_PERM);
            }
            let follow = (flags as u32 & LOOKUP_SYMLINK_FOLLOW) != 0;
            let times = make_timespecs(atim as u64, mtim as u64, fst_flags as u16);
            match resolve_path(dir_fd, &rel, follow) {
                Ok(Resolved::RootDir(dir)) => {
                    if unsafe { libc::futimens(dir.as_raw_fd(), times.as_ptr()) } != 0 {
                        Ok(last_errno())
                    } else {
                        Ok(ERRNO_SUCCESS)
                    }
                }
                Ok(Resolved::Entry { parent, name, .. }) => {
                    if unsafe {
                        libc::utimensat(
                            parent.as_raw_fd(),
                            name.as_ptr(),
                            times.as_ptr(),
                            libc::AT_SYMLINK_NOFOLLOW,
                        )
                    } != 0
                    {
                        Ok(last_errno())
                    } else {
                        Ok(ERRNO_SUCCESS)
                    }
                }
                Err(e) => Ok(e),
            }
        },
    )?;

    linker.func_wrap(
        m,
        "path_link",
        move |mut caller: Caller<'_, T>,
              old_fd: i32,
              old_flags: i32,
              old_ptr: i32,
              old_len: i32,
              new_fd: i32,
              new_ptr: i32,
              new_len: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let (old_rel, new_rel) = {
                let d = mem.data(&caller);
                let a = match read_str(d, old_ptr as u32, old_len as u32) {
                    Ok(s) => s,
                    Err(e) => return Ok(e),
                };
                let b = match read_str(d, new_ptr as u32, new_len as u32) {
                    Ok(s) => s,
                    Err(e) => return Ok(e),
                };
                (a, b)
            };
            let ctx = get(caller.data_mut());
            let (old_dir, _) = match ctx.dir(old_fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let (new_dir, new_writable) = match ctx.dir(new_fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            if !new_writable {
                return Ok(ERRNO_PERM);
            }
            let follow = (old_flags as u32 & LOOKUP_SYMLINK_FOLLOW) != 0;
            let Ok(Resolved::Entry {
                parent: op,
                name: on,
                ..
            }) = resolve_path(old_dir, &old_rel, follow)
            else {
                return Ok(ERRNO_NOENT);
            };
            let Ok(Resolved::Entry {
                parent: np,
                name: nn,
                ..
            }) = resolve_path(new_dir, &new_rel, false)
            else {
                return Ok(ERRNO_INVAL);
            };
            if unsafe { libc::linkat(op.as_raw_fd(), on.as_ptr(), np.as_raw_fd(), nn.as_ptr(), 0) }
                != 0
            {
                Ok(last_errno())
            } else {
                Ok(ERRNO_SUCCESS)
            }
        },
    )?;

    linker.func_wrap(
        m,
        "path_open",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              dirflags: i32,
              path_ptr: i32,
              path_len: i32,
              oflags: i32,
              rights_base: i64,
              _rights_inh: i64,
              fdflags: i32,
              opened_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let rel = match read_str(mem.data(&caller), path_ptr as u32, path_len as u32) {
                Ok(s) => s,
                Err(e) => return Ok(e),
            };
            let (dir_fd, dir_writable) = match get(caller.data_mut()).dir(fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let of = oflags as u16;
            let ff = fdflags as u16;
            let rb = rights_base as u64;
            let follow = (dirflags as u32 & LOOKUP_SYMLINK_FOLLOW) != 0;
            let wants_dir = (of & OFLAGS_DIRECTORY) != 0;
            let wants_mut = (of & (OFLAGS_CREAT | OFLAGS_EXCL | OFLAGS_TRUNC)) != 0;
            let wants_write =
                (rb & (RIGHT_FD_WRITE | RIGHT_FD_ALLOCATE | RIGHT_FD_FILESTAT_SET_SIZE)) != 0;
            let wants_read = (rb & RIGHT_FD_READ) != 0;
            if !dir_writable && wants_mut {
                return Ok(ERRNO_PERM);
            }
            let entry = match resolve_path(dir_fd, &rel, follow) {
                Ok(Resolved::RootDir(dir)) => {
                    if wants_mut {
                        return Ok(ERRNO_ISDIR);
                    }
                    FdEntry::Dir {
                        fd: dir,
                        guest_path: None,
                        writable: dir_writable,
                    }
                }
                Ok(Resolved::Entry {
                    parent,
                    name,
                    must_be_dir,
                }) => {
                    let is_dir_req = wants_dir || must_be_dir;
                    if is_dir_req {
                        if wants_mut {
                            return Ok(ERRNO_ISDIR);
                        }
                        let raw = unsafe {
                            libc::openat(
                                parent.as_raw_fd(),
                                name.as_ptr(),
                                libc::O_RDONLY
                                    | libc::O_DIRECTORY
                                    | libc::O_NOFOLLOW
                                    | libc::O_CLOEXEC,
                            )
                        };
                        if raw < 0 {
                            return Ok(last_errno());
                        }
                        FdEntry::Dir {
                            fd: unsafe { OwnedFd::from_raw_fd(raw) },
                            guest_path: None,
                            writable: dir_writable,
                        }
                    } else {
                        let mut open_write = wants_write && dir_writable;
                        if wants_write && !dir_writable {
                            let mut st: libc::stat = unsafe { std::mem::zeroed() };
                            let is_existing_dir = unsafe {
                                libc::fstatat(
                                    parent.as_raw_fd(),
                                    name.as_ptr(),
                                    &mut st,
                                    libc::AT_SYMLINK_NOFOLLOW,
                                )
                            } == 0
                                && (st.st_mode & libc::S_IFMT) == libc::S_IFDIR;
                            if !is_existing_dir {
                                return Ok(ERRNO_PERM);
                            }
                            open_write = false;
                        }
                        let mut flags = libc::O_NOFOLLOW | libc::O_CLOEXEC;
                        flags |= match (wants_read, open_write) {
                            (true, true) => libc::O_RDWR,
                            (false, true) => libc::O_WRONLY,
                            _ => libc::O_RDONLY,
                        };
                        if of & OFLAGS_CREAT != 0 {
                            flags |= libc::O_CREAT;
                        }
                        if of & OFLAGS_EXCL != 0 {
                            flags |= libc::O_EXCL;
                        }
                        if of & OFLAGS_TRUNC != 0 {
                            flags |= libc::O_TRUNC;
                        }
                        if ff & FDFLAGS_APPEND != 0 {
                            flags |= libc::O_APPEND;
                        }
                        if ff & FDFLAGS_NONBLOCK != 0 {
                            flags |= libc::O_NONBLOCK;
                        }
                        if ff & FDFLAGS_DSYNC != 0 {
                            flags |= libc::O_DSYNC;
                        }
                        if ff & (FDFLAGS_SYNC | FDFLAGS_RSYNC) != 0 {
                            flags |= libc::O_SYNC;
                        }
                        let mut raw = unsafe {
                            libc::openat(parent.as_raw_fd(), name.as_ptr(), flags, 0o666)
                        };
                        if raw < 0
                            && std::io::Error::last_os_error().raw_os_error() == Some(libc::EISDIR)
                            && !wants_mut
                        {
                            raw = unsafe {
                                libc::openat(
                                    parent.as_raw_fd(),
                                    name.as_ptr(),
                                    libc::O_RDONLY
                                        | libc::O_DIRECTORY
                                        | libc::O_NOFOLLOW
                                        | libc::O_CLOEXEC,
                                )
                            };
                        }
                        if raw < 0 {
                            return Ok(last_errno());
                        }
                        let mut st: libc::stat = unsafe { std::mem::zeroed() };
                        if unsafe { libc::fstat(raw, &mut st) } != 0 {
                            let err = last_errno();
                            unsafe { libc::close(raw) };
                            return Ok(err);
                        }
                        if (st.st_mode & libc::S_IFMT) == libc::S_IFDIR {
                            FdEntry::Dir {
                                fd: unsafe { OwnedFd::from_raw_fd(raw) },
                                guest_path: None,
                                writable: dir_writable,
                            }
                        } else {
                            FdEntry::File {
                                file: unsafe { File::from_raw_fd(raw) },
                                writable: open_write,
                                flags: ff,
                            }
                        }
                    }
                }
                Err(e) => return Ok(e),
            };
            let new_fd = get(caller.data_mut()).alloc_fd(entry);
            Ok(
                write_u32(mem.data_mut(&mut caller), opened_ptr as u32, new_fd)
                    .err()
                    .unwrap_or(ERRNO_SUCCESS),
            )
        },
    )?;

    linker.func_wrap(
        m,
        "path_readlink",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              path_ptr: i32,
              path_len: i32,
              buf_ptr: i32,
              buf_len: i32,
              bufused_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let rel = match read_str(mem.data(&caller), path_ptr as u32, path_len as u32) {
                Ok(s) => s,
                Err(e) => return Ok(e),
            };
            let (dir_fd, _) = match get(caller.data_mut()).dir(fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let target = match resolve_path(dir_fd, &rel, false) {
                Ok(Resolved::Entry { parent, name, .. }) => {
                    match readlink_at(parent.as_raw_fd(), &name) {
                        Ok(t) => t,
                        Err(e) => return Ok(e),
                    }
                }
                Ok(Resolved::RootDir(_)) => return Ok(ERRNO_INVAL),
                Err(e) => return Ok(e),
            };
            let bytes = target.as_bytes();
            let take = bytes.len().min(buf_len as usize);
            let data = mem.data_mut(&mut caller);
            if write_bytes(data, buf_ptr as u32, &bytes[..take]).is_err()
                || write_u32(data, bufused_ptr as u32, take as u32).is_err()
            {
                return Ok(ERRNO_FAULT);
            }
            Ok(ERRNO_SUCCESS)
        },
    )?;

    linker.func_wrap(
        m,
        "path_remove_directory",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              path_ptr: i32,
              path_len: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let rel = match read_str(mem.data(&caller), path_ptr as u32, path_len as u32) {
                Ok(s) => s,
                Err(e) => return Ok(e),
            };
            let (dir_fd, writable) = match get(caller.data_mut()).dir(fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            if !writable {
                return Ok(ERRNO_PERM);
            }
            match resolve_path(dir_fd, &rel, false) {
                Ok(Resolved::Entry { parent, name, .. }) => {
                    if unsafe {
                        libc::unlinkat(parent.as_raw_fd(), name.as_ptr(), libc::AT_REMOVEDIR)
                    } != 0
                    {
                        Ok(last_errno())
                    } else {
                        Ok(ERRNO_SUCCESS)
                    }
                }
                Ok(Resolved::RootDir(_)) => Ok(ERRNO_BUSY),
                Err(e) => Ok(e),
            }
        },
    )?;

    linker.func_wrap(
        m,
        "path_rename",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              old_ptr: i32,
              old_len: i32,
              new_fd: i32,
              new_ptr: i32,
              new_len: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let (old_rel, new_rel) = {
                let d = mem.data(&caller);
                let a = match read_str(d, old_ptr as u32, old_len as u32) {
                    Ok(s) => s,
                    Err(e) => return Ok(e),
                };
                let b = match read_str(d, new_ptr as u32, new_len as u32) {
                    Ok(s) => s,
                    Err(e) => return Ok(e),
                };
                (a, b)
            };
            let ctx = get(caller.data_mut());
            let (old_dir, old_w) = match ctx.dir(fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let (new_dir, new_w) = match ctx.dir(new_fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            if !old_w || !new_w {
                return Ok(ERRNO_PERM);
            }
            let (op, on) = match resolve_path(old_dir, &old_rel, false) {
                Ok(Resolved::Entry { parent, name, .. }) => (parent, name),
                Ok(Resolved::RootDir(_)) => return Ok(ERRNO_BUSY),
                Err(e) => return Ok(e),
            };
            let (np, nn) = match resolve_path(new_dir, &new_rel, false) {
                Ok(Resolved::Entry { parent, name, .. }) => (parent, name),
                Ok(Resolved::RootDir(_)) => return Ok(ERRNO_BUSY),
                Err(e) => return Ok(e),
            };
            if unsafe { libc::renameat(op.as_raw_fd(), on.as_ptr(), np.as_raw_fd(), nn.as_ptr()) }
                != 0
            {
                Ok(last_errno())
            } else {
                Ok(ERRNO_SUCCESS)
            }
        },
    )?;

    linker.func_wrap(
        m,
        "path_symlink",
        move |mut caller: Caller<'_, T>,
              old_ptr: i32,
              old_len: i32,
              fd: i32,
              new_ptr: i32,
              new_len: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let (target, new_rel) = {
                let d = mem.data(&caller);
                let a = match read_str(d, old_ptr as u32, old_len as u32) {
                    Ok(s) => s,
                    Err(e) => return Ok(e),
                };
                let b = match read_str(d, new_ptr as u32, new_len as u32) {
                    Ok(s) => s,
                    Err(e) => return Ok(e),
                };
                (a, b)
            };
            if target.starts_with('/') || target.contains('\0') {
                return Ok(ERRNO_PERM);
            }
            let (dir_fd, writable) = match get(caller.data_mut()).dir(fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            if !writable {
                return Ok(ERRNO_PERM);
            }
            let Ok(ctarget) = CString::new(target) else {
                return Ok(ERRNO_INVAL);
            };
            match resolve_path(dir_fd, &new_rel, false) {
                Ok(Resolved::Entry { parent, name, .. }) => {
                    if unsafe {
                        libc::symlinkat(ctarget.as_ptr(), parent.as_raw_fd(), name.as_ptr())
                    } != 0
                    {
                        Ok(last_errno())
                    } else {
                        Ok(ERRNO_SUCCESS)
                    }
                }
                Ok(Resolved::RootDir(_)) => Ok(ERRNO_EXIST),
                Err(e) => Ok(e),
            }
        },
    )?;

    linker.func_wrap(
        m,
        "path_unlink_file",
        move |mut caller: Caller<'_, T>,
              fd: i32,
              path_ptr: i32,
              path_len: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let rel = match read_str(mem.data(&caller), path_ptr as u32, path_len as u32) {
                Ok(s) => s,
                Err(e) => return Ok(e),
            };
            let (dir_fd, writable) = match get(caller.data_mut()).dir(fd as u32) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            if !writable {
                return Ok(ERRNO_PERM);
            }
            match resolve_path(dir_fd, &rel, false) {
                Ok(Resolved::Entry { parent, name, .. }) => {
                    if unsafe { libc::unlinkat(parent.as_raw_fd(), name.as_ptr(), 0) } != 0 {
                        Ok(last_errno())
                    } else {
                        Ok(ERRNO_SUCCESS)
                    }
                }
                Ok(Resolved::RootDir(_)) => Ok(ERRNO_ISDIR),
                Err(e) => Ok(e),
            }
        },
    )?;

    linker.func_wrap(
        m,
        "poll_oneoff",
        move |mut caller: Caller<'_, T>,
              in_ptr: i32,
              out_ptr: i32,
              nsubs: i32,
              nevents_ptr: i32|
              -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let count = nsubs as usize;
            if count == 0 {
                return Ok(ERRNO_INVAL);
            }
            enum Sub {
                Clock { userdata: u64, wait: Duration },
                Fd { userdata: u64, fd: u32, kind: u8 },
            }
            let mut subs = Vec::with_capacity(count);
            {
                let d = mem.data(&caller);
                for idx in 0..count {
                    let base = (in_ptr as u32).wrapping_add((idx * 48) as u32);
                    let userdata = match read_u64(d, base) {
                        Ok(v) => v,
                        Err(e) => return Ok(e),
                    };
                    let tag = match d.get(base as usize + 8).copied() {
                        Some(v) => v,
                        None => return Ok(ERRNO_FAULT),
                    };
                    match tag {
                        0 => {
                            let clock_id = match read_u32(d, base + 16) {
                                Ok(v) => v,
                                Err(e) => return Ok(e),
                            };
                            let timeout = match read_u64(d, base + 24) {
                                Ok(v) => v,
                                Err(e) => return Ok(e),
                            };
                            let flags = match read_u16(d, base + 40) {
                                Ok(v) => v,
                                Err(e) => return Ok(e),
                            };
                            let wait = if flags & 1 != 0 {
                                let now = match clock_now(clock_id) {
                                    Ok(v) => v,
                                    Err(e) => return Ok(e),
                                };
                                Duration::from_nanos(timeout.saturating_sub(now))
                            } else {
                                Duration::from_nanos(timeout)
                            };
                            subs.push(Sub::Clock { userdata, wait });
                        }
                        1 | 2 => {
                            let fd = match read_u32(d, base + 16) {
                                Ok(v) => v,
                                Err(e) => return Ok(e),
                            };
                            subs.push(Sub::Fd {
                                userdata,
                                fd,
                                kind: tag,
                            });
                        }
                        _ => return Ok(ERRNO_INVAL),
                    }
                }
            }

            let mut ready: Vec<(u64, u16, u8, u64, u16)> = Vec::new();
            let mut poll_fds: Vec<(usize, libc::pollfd)> = Vec::new();
            let mut min_clock: Option<(u64, Duration)> = None;

            {
                let ctx = get(caller.data_mut());
                for (i, sub) in subs.iter().enumerate() {
                    match sub {
                        Sub::Clock { userdata, wait } => {
                            if min_clock.is_none_or(|(_, best)| *wait < best) {
                                min_clock = Some((*userdata, *wait));
                            }
                        }
                        Sub::Fd { userdata, fd, kind } => match ctx.fds.get(fd) {
                            Some(FdEntry::StdinPipe(f)) if *kind == 1 => {
                                poll_fds.push((
                                    i,
                                    libc::pollfd {
                                        fd: f.as_raw_fd(),
                                        events: libc::POLLIN,
                                        revents: 0,
                                    },
                                ));
                            }
                            Some(FdEntry::StdoutPipe(f)) if *kind == 2 => {
                                poll_fds.push((
                                    i,
                                    libc::pollfd {
                                        fd: f.as_raw_fd(),
                                        events: libc::POLLOUT,
                                        revents: 0,
                                    },
                                ));
                            }
                            Some(_) => ready.push((*userdata, 0, *kind, 1, 0)),
                            None => ready.push((*userdata, ERRNO_BADF as u16, *kind, 0, 0)),
                        },
                    }
                }
            }

            if ready.is_empty() {
                if !poll_fds.is_empty() {
                    let timeout_ms = match min_clock {
                        Some((_, d)) => d.as_millis().min(i32::MAX as u128) as i32,
                        None => -1,
                    };
                    let mut raw_pfds: Vec<libc::pollfd> =
                        poll_fds.iter().map(|(_, p)| *p).collect();
                    let rc = unsafe {
                        libc::poll(
                            raw_pfds.as_mut_ptr(),
                            raw_pfds.len() as libc::nfds_t,
                            timeout_ms,
                        )
                    };
                    if rc < 0 {
                        return Ok(last_errno());
                    }
                    for ((sub_idx, _), pfd) in poll_fds.iter().zip(raw_pfds.iter()) {
                        if pfd.revents != 0
                            && let Sub::Fd { userdata, kind, .. } = subs[*sub_idx]
                        {
                            let flags = if pfd.revents & libc::POLLHUP != 0 {
                                1
                            } else {
                                0
                            };
                            ready.push((userdata, 0, kind, 1, flags));
                        }
                    }
                } else if let Some((userdata, wait)) = min_clock {
                    let start = Instant::now();
                    while start.elapsed() < wait {
                        let rem = wait.saturating_sub(start.elapsed());
                        std::thread::sleep(rem.min(Duration::from_millis(25)));
                    }
                    ready.push((userdata, 0, 0, 0, 0));
                }
                if ready.is_empty()
                    && let Some((userdata, _)) = min_clock
                {
                    ready.push((userdata, 0, 0, 0, 0));
                }
            }

            let data = mem.data_mut(&mut caller);
            for (idx, (userdata, err, kind, nbytes, rwflags)) in ready.iter().enumerate() {
                let base = (out_ptr as u32).wrapping_add((idx * 32) as u32);
                let i = base as usize;
                let Some(slot) = data.get_mut(i..i + 32) else {
                    return Ok(ERRNO_FAULT);
                };
                slot.fill(0);
                slot[0..8].copy_from_slice(&userdata.to_le_bytes());
                slot[8..10].copy_from_slice(&err.to_le_bytes());
                slot[10] = *kind;
                slot[16..24].copy_from_slice(&nbytes.to_le_bytes());
                slot[24..26].copy_from_slice(&rwflags.to_le_bytes());
            }
            Ok(write_u32(data, nevents_ptr as u32, ready.len() as u32)
                .err()
                .unwrap_or(ERRNO_SUCCESS))
        },
    )?;

    linker.func_wrap(
        m,
        "proc_exit",
        move |_caller: Caller<'_, T>, rval: i32| -> wasmtime::Result<()> {
            Err(wasmtime::Error::new(I32Exit(rval)))
        },
    )?;

    linker.func_wrap(
        m,
        "proc_raise",
        move |_caller: Caller<'_, T>, _sig: i32| -> i32 { ERRNO_NOSYS },
    )?;

    linker.func_wrap(m, "sched_yield", move |_caller: Caller<'_, T>| -> i32 {
        std::thread::yield_now();
        ERRNO_SUCCESS
    })?;

    linker.func_wrap(
        m,
        "random_get",
        move |mut caller: Caller<'_, T>, buf_ptr: i32, buf_len: i32| -> wasmtime::Result<i32> {
            let mem = mem_of(&mut caller)?;
            let data = mem.data_mut(&mut caller);
            let start = buf_ptr as usize;
            let end = start.saturating_add(buf_len as usize);
            let Some(slice) = data.get_mut(start..end) else {
                return Ok(ERRNO_FAULT);
            };
            Ok(fill_random(slice).err().unwrap_or(ERRNO_SUCCESS))
        },
    )?;

    linker.func_wrap(
        m,
        "sock_accept",
        move |_caller: Caller<'_, T>, _fd: i32, _flags: i32, _out: i32| -> i32 { ERRNO_NOSYS },
    )?;

    linker.func_wrap(
        m,
        "sock_recv",
        move |_caller: Caller<'_, T>,
              _fd: i32,
              _ri: i32,
              _ri_len: i32,
              _rf: i32,
              _n: i32,
              _rof: i32|
              -> i32 { ERRNO_NOSYS },
    )?;

    linker.func_wrap(
        m,
        "sock_send",
        move |_caller: Caller<'_, T>, _fd: i32, _si: i32, _si_len: i32, _sf: i32, _n: i32| -> i32 {
            ERRNO_NOSYS
        },
    )?;

    linker.func_wrap(
        m,
        "sock_shutdown",
        move |_caller: Caller<'_, T>, _fd: i32, _how: i32| -> i32 { ERRNO_NOSYS },
    )?;

    Ok(())
}
