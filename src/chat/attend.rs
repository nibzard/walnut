// ABOUTME: Run due schedules while a chat is open.
// ABOUTME: Show reminders and job results above the prompt.
use crate::{schedule, store, terminal};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const PAUSE: Duration = Duration::from_secs(1);
const JOB_PAUSE: Duration = Duration::from_secs(10);
const SHOWN: usize = 5;

pub struct Attendant {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Attendant {
    pub fn start(path: &Path, last: i64) -> Attendant {
        let stop = Arc::new(AtomicBool::new(false));
        let (path, stopped) = (path.to_path_buf(), stop.clone());
        let thread = thread::spawn(move || attend(path, last, &stopped));
        Attendant {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Attendant {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

fn run_jobs(path: &Path) -> std::io::Result<Child> {
    use std::os::unix::process::CommandExt;
    Command::new(std::env::current_exe()?)
        .arg("--db")
        .arg(path)
        .args(["worker", "--jobs"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
}

fn attend(path: PathBuf, mut last: i64, stop: &AtomicBool) {
    let Some(mut db) = path.to_str().and_then(|p| store::connect(p).ok()) else {
        return;
    };
    let mut lines = Vec::new();
    let mut child: Option<Child> = None;
    let mut started: Option<Instant> = None;
    let mut broken = false;
    while !stop.load(Ordering::SeqCst) {
        let _ = schedule::remind(&mut db);
        for (log, line) in schedule::finished(&db, last).unwrap_or_default() {
            last = log;
            lines.push(line);
        }
        if lines.len() > SHOWN {
            let earlier = lines.len() - SHOWN;
            lines.splice(..earlier, [format!("{earlier} earlier results · /tasks")]);
        }
        if !lines.is_empty() && terminal::announce(&lines) {
            lines.clear();
            let _ = schedule::mark_seen(&db, last);
        }
        let running = child
            .as_mut()
            .is_some_and(|c| matches!(c.try_wait(), Ok(None)));
        if !running
            && !broken
            && started.is_none_or(|at| at.elapsed() >= JOB_PAUSE)
            && schedule::has_work(&db).unwrap_or(false)
        {
            started = Some(Instant::now());
            match run_jobs(&path) {
                Ok(process) => child = Some(process),
                Err(e) => {
                    broken = true;
                    lines.push(format!(
                        "Cannot run scheduled work: {e} · run walnut worker"
                    ));
                }
            }
        }
        thread::park_timeout(PAUSE);
    }
}
