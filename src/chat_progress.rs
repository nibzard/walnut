use crate::{
    Result,
    store::{Query, lock},
};
use std::{
    cell::RefCell,
    io::BufRead,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
pub struct ChatProgress {
    text: Mutex<String>,
    activity: Mutex<&'static str>,
    photos: Mutex<String>,
    stopped: AtomicBool,
}

thread_local! {
    static ACTIVE: RefCell<Option<Arc<ChatProgress>>> = const { RefCell::new(None) };
}

impl ChatProgress {
    pub fn track<T>(self: &Arc<Self>, run: impl FnOnce() -> T) -> T {
        struct Reset(Option<Arc<ChatProgress>>);
        impl Drop for Reset {
            fn drop(&mut self) {
                ACTIVE.replace(self.0.take());
            }
        }
        let _reset = Reset(ACTIVE.replace(Some(self.clone())));
        run()
    }

    pub fn text(&self) -> String {
        lock(&self.text).clone()
    }

    pub fn activity(&self) -> &'static str {
        *lock(&self.activity)
    }

    pub fn photos(&self) -> String {
        lock(&self.photos).clone()
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub(crate) fn read(&self, input: impl BufRead, cancel: &AtomicBool) -> Result<String> {
        let db = rusqlite::Connection::open_in_memory()?;
        let mut size = 0;
        let mut visible = true;
        for line in input.lines() {
            if self.stopped() || cancel.load(Ordering::Relaxed) {
                return Err("interrupted".into());
            }
            let line = line?;
            size += line.len();
            if size > 32 * 1024 * 1024 {
                return Err("response stream too large".into());
            }
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            if data.trim() == "[DONE]" {
                break;
            }
            let kind: String = db.scalar("SELECT ?1->>'type'", [data])?;
            match kind.as_str() {
                "response.output_item.added" => {
                    let private: bool = db.scalar("SELECT coalesce(?1->>'$.item.phase'='commentary' OR ?1->>'$.item.type'='function_call',0)", [data])?;
                    if private {
                        visible = false;
                        lock(&self.text).clear();
                    }
                }
                "response.output_text.delta" if visible => {
                    let delta: String = db.scalar("SELECT ?1->>'delta'", [data])?;
                    lock(&self.text).push_str(&delta);
                }
                "response.completed" | "response.incomplete" | "response.failed" => {
                    return Ok(db.scalar("SELECT ?1->'response'", [data])?);
                }
                "error" => return Err("provider reported a stream error".into()),
                _ => {}
            }
        }
        Err("response stream ended before completion".into())
    }
}

pub(crate) fn current() -> Option<Arc<ChatProgress>> {
    ACTIVE.with_borrow(Clone::clone)
}

pub(crate) fn stopped() -> bool {
    ACTIVE.with_borrow(|p| p.as_ref().is_some_and(|p| p.stopped()))
}

pub(crate) fn activity(label: &'static str) {
    ACTIVE.with_borrow(|active| {
        if let Some(progress) = active {
            *lock(&progress.activity) = label;
            lock(&progress.text).clear();
        }
    });
}

pub(crate) fn photos(list: String) {
    ACTIVE.with_borrow(|active| {
        if let Some(progress) = active {
            *lock(&progress.photos) = list;
        }
    });
}
