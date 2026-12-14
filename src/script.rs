use crate::Result;
use monty::{Dump, MontyRun, RunProgress, Session, SessionRef, dump};
use monty_types::{MontyObject, ObjectRef, PrintWriter, ResourceLimits, ResourceTracker};
use std::os::{
    fd::OwnedFd,
    unix::{io::AsRawFd, net::UnixStream, process::CommandExt},
};
use std::{
    io::{self, Read, Write},
    process::{Child, ChildStderr, Command, Stdio},
    time::{Duration, Instant},
};

const MAX_SNAPSHOT: usize = 4_194_304;
const PRELUDE: &str = "def request(operation, arguments=None):\n    return {'operation': operation, 'arguments': arguments}\ndef read(path, offset=0, size=None):\n    import base64\n    args = {'path': path, 'offset': offset}\n    if size is not None:\n        args['size'] = size\n    data = host('read_bytes', args)\n    if not data.startswith('bytes:'):\n        raise ValueError(data)\n    return base64.b64decode(data[6:])\n";

fn lines(error: &str) -> String {
    static LINE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r#"File "walnut\.py", line (\d+)"#).unwrap());
    let offset = PRELUDE.matches('\n').count();
    LINE.replace_all(error, |c: &regex::Captures| match c[1].parse::<usize>() {
        Ok(n) if n > offset => format!("File \"walnut.py\", line {}", n - offset),
        _ => "File \"walnut.py\", helper".to_string(),
    })
    .into_owned()
}

pub enum Step {
    Finished(String),
    Call(String, Vec<u8>),
}

fn frame(writer: &mut impl Write, body: &[u8]) -> Result<()> {
    writer.write_all(&u32::try_from(body.len())?.to_le_bytes())?;
    writer.write_all(body)?;
    Ok(())
}

fn read_frame(reader: &mut impl Read, max: usize) -> Result<Vec<u8>> {
    let mut size = [0; 4];
    reader.read_exact(&mut size)?;
    let len = u32::from_le_bytes(size) as usize;
    if len > max {
        return Err("sandbox frame too large".into());
    }
    let mut body = vec![0; len];
    reader.read_exact(&mut body)?;
    Ok(body)
}

fn read_frame_opt(reader: &mut impl Read, max: usize) -> Result<Option<Vec<u8>>> {
    let mut size = [0; 4];
    let mut filled = 0;
    while filled < 4 {
        match reader.read(&mut size[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => return Err("unexpected sandbox EOF".into()),
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
    let len = u32::from_le_bytes(size) as usize;
    if len > max {
        return Err("sandbox frame too large".into());
    }
    let mut body = vec![0; len];
    reader.read_exact(&mut body)?;
    Ok(Some(body))
}

pub fn child(resuming: bool, snap: bool) -> Result<()> {
    let limit = libc::rlimit {
        rlim_cur: 256 << 20,
        rlim_max: 256 << 20,
    };
    if unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut progress = if resuming {
        let bytes = read_frame(&mut input, MAX_SNAPSHOT)?;
        let result = String::from_utf8(read_frame(&mut input, 256000)?)?;
        let Session::Running(state) = Dump::load(&bytes)?.state else {
            return Err("expected a running script".into());
        };
        let call = state.into_function_call().ok_or("expected a host call")?;
        call.resume(MontyObject::string(result), PrintWriter::Disabled)
            .map_err(|e| lines(&e.to_string()))?
    } else {
        let code = String::from_utf8(read_frame(&mut input, 128001)?)?;
        if code.chars().count() > 32000 {
            return Err("Sandbox code exceeds 32000 characters".into());
        }
        let source = format!("{PRELUDE}{code}");
        let runner = MontyRun::new(source, "walnut.py", vec!["host".into()], Default::default())
            .map_err(|e| lines(&e.to_string()))?;
        let limits = ResourceLimits {
            max_feed_duration: Some(Duration::from_secs(2)),
            max_recursion_depth: 128,
            ..Default::default()
        };
        runner
            .start(
                vec![MontyObject::function("host", None)],
                ResourceTracker::new(limits),
                PrintWriter::Disabled,
            )
            .map_err(|e| lines(&e.to_string()))?
    };
    loop {
        let mut json = String::new();
        match &progress {
            RunProgress::Complete(value) => encode(value.as_ref(), 0, &mut json)?,
            RunProgress::FunctionCall(call)
                if call.function_name == "host" && call.object_id.is_none() =>
            {
                if call.args.args().len() != 2 || call.args.kwargs().len() != 0 {
                    return Err("use host(operation, arguments)".into());
                }
                let op = call
                    .args
                    .arg(0)
                    .and_then(|v| v.as_str())
                    .ok_or("expected an operation name")?;
                let args = call.args.arg(1).ok_or("missing arguments")?;
                if args.type_name() != "dict" {
                    return Err("expected a dictionary of host arguments".into());
                }
                json = format!(
                    "{{\"operation\":{},\"arguments\":",
                    deser_json::to_string(&op)?
                );
                encode(args, 0, &mut json)?;
                json.push('}');
            }
            RunProgress::NameLookup(lookup) => {
                return Err(format!("unknown name {}", lookup.name).into());
            }
            _ => {
                return Err(
                    "direct operating system access, external modules and async calls are disabled"
                        .into(),
                );
            }
        }
        if json.len() > 256000 {
            return Err("Sandbox result exceeds 256000 bytes".into());
        }
        if matches!(progress, RunProgress::FunctionCall(_)) {
            let bytes = if snap {
                let bytes = dump("walnut.py", None, &[], SessionRef::Running(&progress))?;
                if bytes.len() > MAX_SNAPSHOT {
                    return Err("Monty snapshot exceeds 4 MiB".into());
                }
                bytes
            } else {
                Vec::new()
            };
            out.write_all(&[0])?;
            frame(&mut out, json.as_bytes())?;
            frame(&mut out, &bytes)?;
            out.flush()?;
            let Some(next) = read_frame_opt(&mut input, 256000)? else {
                return Ok(());
            };
            let result = String::from_utf8(next)?;
            let RunProgress::FunctionCall(call) = progress else {
                return Err("expected a host call".into());
            };
            progress = call
                .resume(MontyObject::string(result), PrintWriter::Disabled)
                .map_err(|e| lines(&e.to_string()))?;
        } else {
            out.write_all(&[1])?;
            frame(&mut out, json.as_bytes())?;
            out.flush()?;
            return Ok(());
        }
    }
}

fn send_all(sock: &UnixStream, mut data: &[u8]) -> io::Result<()> {
    let fd = sock.as_raw_fd();
    while !data.is_empty() {
        let n = unsafe { libc::send(fd, data.as_ptr().cast(), data.len(), libc::MSG_NOSIGNAL) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        data = &data[n as usize..];
    }
    Ok(())
}

fn send_frame(sock: &UnixStream, body: &[u8]) -> Result<()> {
    let len = u32::try_from(body.len())?.to_le_bytes();
    send_all(sock, &len)?;
    send_all(sock, body)?;
    Ok(())
}

pub struct Worker {
    child: Child,
    sock: Option<UnixStream>,
    stderr: Option<ChildStderr>,
    reaped: bool,
}

impl Worker {
    fn spawn(flag: &str) -> Result<Self> {
        let (parent, child_sock) = UnixStream::pair()?;
        #[cfg(target_os = "linux")]
        let executable = "/proc/self/exe";
        #[cfg(not(target_os = "linux"))]
        let executable = std::env::current_exe()?;
        let mut child = Command::new(executable)
            .arg(flag)
            .env_clear()
            .process_group(0)
            .stdin(Stdio::from(OwnedFd::from(child_sock.try_clone()?)))
            .stdout(Stdio::from(OwnedFd::from(child_sock)))
            .stderr(Stdio::piped())
            .spawn()?;
        let stderr = child.stderr.take();
        Ok(Self {
            child,
            sock: Some(parent),
            stderr,
            reaped: false,
        })
    }

    pub fn start(code: &str, snap: bool) -> Result<(Self, Step)> {
        if code.chars().count() > 32000 {
            return Err("Sandbox code exceeds 32000 characters".into());
        }
        let mut worker = Self::spawn(if snap {
            "--monty-child"
        } else {
            "--monty-child-nosnap"
        })?;
        let sock = worker.sock.as_ref().ok_or("sandbox closed")?;
        if send_frame(sock, code.as_bytes()).is_err() {
            return Err(worker.fail());
        }
        let step = worker.read_step()?;
        Ok((worker, step))
    }

    pub fn resume_snapshot(bytes: &[u8], result: &str) -> Result<(Self, Step)> {
        let mut worker = Self::spawn("--monty-resume")?;
        let sock = worker.sock.as_ref().ok_or("sandbox closed")?;
        if send_frame(sock, bytes).is_err() || send_frame(sock, result.as_bytes()).is_err() {
            return Err(worker.fail());
        }
        let step = worker.read_step()?;
        Ok((worker, step))
    }

    pub fn resume(&mut self, result: &str) -> Result<Step> {
        let sock = self.sock.as_ref().ok_or("sandbox closed")?;
        if send_frame(sock, result.as_bytes()).is_err() {
            return Err(self.fail());
        }
        self.read_step()
    }

    fn kill_and_reap(&mut self) {
        self.sock.take();
        if !self.reaped {
            unsafe {
                libc::kill(-(self.child.id() as i32), libc::SIGKILL);
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.reaped = true;
        }
    }

    fn fail(&mut self) -> Box<dyn std::error::Error> {
        self.sock.take();
        if !self.reaped {
            let status = crate::runtime::wait_child(&mut self.child, 4, "sandbox");
            self.reaped = true;
            if let Err(e) = status {
                return e;
            }
        }
        let mut bytes = Vec::new();
        if let Some(err) = self.stderr.take() {
            let _ = err.take(500).read_to_end(&mut bytes);
        }
        let msg = String::from_utf8_lossy(&bytes);
        format!("Sandbox failed: {}", msg.trim()).into()
    }

    fn read_exact_until(&mut self, buf: &mut [u8], deadline: Instant) -> Result<bool> {
        let mut filled = 0;
        while filled < buf.len() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let cancel = crate::runtime::interrupted();
            if cancel || remaining.is_zero() {
                self.kill_and_reap();
                if cancel {
                    return Err("sandbox interrupted".into());
                }
                return Err("sandbox timed out after 4 seconds".into());
            }
            let fd = self.sock.as_ref().ok_or("sandbox closed")?.as_raw_fd();
            let timeout = remaining
                .min(Duration::from_millis(50))
                .as_millis()
                .max(1) as libc::c_int;
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let ready = unsafe { libc::poll(&mut pfd, 1, timeout) };
            if ready < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err.into());
            }
            if ready == 0 {
                continue;
            }
            let sock = self.sock.as_mut().ok_or("sandbox closed")?;
            match sock.read(&mut buf[filled..]) {
                Ok(0) => return Ok(false),
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(true)
    }

    fn read_frame_until(&mut self, max: usize, deadline: Instant) -> Result<Option<Vec<u8>>> {
        let mut size = [0; 4];
        if !self.read_exact_until(&mut size, deadline)? {
            return Ok(None);
        }
        let len = u32::from_le_bytes(size) as usize;
        if len > max {
            self.kill_and_reap();
            return Err("sandbox frame too large".into());
        }
        let mut body = vec![0; len];
        if !self.read_exact_until(&mut body, deadline)? {
            return Ok(None);
        }
        Ok(Some(body))
    }

    fn read_step(&mut self) -> Result<Step> {
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut tag = [0; 1];
        if !self.read_exact_until(&mut tag, deadline)? {
            return Err(self.fail());
        }
        match tag[0] {
            0 => {
                let Some(req) = self.read_frame_until(256000, deadline)? else {
                    return Err(self.fail());
                };
                let Some(snap) = self.read_frame_until(MAX_SNAPSHOT, deadline)? else {
                    return Err(self.fail());
                };
                Ok(Step::Call(String::from_utf8(req)?, snap))
            }
            1 => {
                let Some(json) = self.read_frame_until(256000, deadline)? else {
                    return Err(self.fail());
                };
                self.sock.take();
                let status = crate::runtime::wait_child(&mut self.child, 4, "sandbox")?;
                self.reaped = true;
                if !status.success() {
                    return Err(self.fail());
                }
                Ok(Step::Finished(String::from_utf8(json)?))
            }
            _ => Err(self.fail()),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.sock.take();
        if !self.reaped {
            if let Ok(Some(_)) = self.child.try_wait() {
                self.reaped = true;
                return;
            }
            self.kill_and_reap();
        }
    }
}
fn encode(value: ObjectRef<'_>, depth: usize, out: &mut String) -> Result<()> {
    if depth > 12 || out.len() > 256000 {
        return Err("Python result exceeds output limits".into());
    }
    match value.type_name() {
        "NoneType" => out.push_str("null"),
        "bool" => out.push_str(if value.as_bool() == Some(true) {
            "true"
        } else {
            "false"
        }),
        "int" => out.push_str(
            &value
                .as_int()
                .ok_or("integer exceeds SQLite range")?
                .to_string(),
        ),
        "float" => out.push_str(&deser_json::to_string(
            &value
                .as_float()
                .filter(|n| n.is_finite())
                .ok_or("expected a finite number")?,
        )?),
        "str" => {
            let s = value.as_str().ok_or("expected a string")?;
            if s.len() > 256000 {
                return Err("string exceeds output limit".into());
            }
            out.push_str(&deser_json::to_string(&s)?);
        }
        "list" | "tuple" => {
            let items = value.items().ok_or("expected a sequence")?;
            if items.len() > 4000 {
                return Err("sequence exceeds 4000 entries".into());
            }
            out.push('[');
            for (i, item) in items.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                encode(item, depth + 1, out)?;
            }
            out.push(']');
        }
        "dict" => {
            let pairs = value.pairs().ok_or("expected a dictionary")?;
            if pairs.len() > 4000 {
                return Err("dictionary exceeds 4000 entries".into());
            }
            out.push('{');
            for (i, (k, v)) in pairs.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if k.as_str().is_none() {
                    return Err("use string keys".into());
                }
                encode(k, depth + 1, out)?;
                out.push(':');
                encode(v, depth + 1, out)?;
            }
            out.push('}');
        }
        _ => return Err("use a JSON-compatible final expression".into()),
    }
    Ok(())
}
