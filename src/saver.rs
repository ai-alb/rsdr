//! Saves on its own thread, so a slow disk never stops the drawing.
//! No `egui` here, so it can be tested on its own.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::history::Snapshot;
use crate::store::{Settings, Store};

/// Wait for this long without a change before writing, but never longer than `LATEST`.
const QUIET: Duration = Duration::from_millis(400);
const LATEST: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(5);

/// Everything that is saved, as it was at one moment.
#[derive(Clone)]
pub struct State {
    pub drawing: Snapshot,
    pub settings: Settings,
}

impl State {
    /// Cheap: a drawing that changed is a new list.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.drawing, &other.drawing) && self.settings == other.settings
    }
}

#[derive(Default)]
struct Shared {
    /// Number of the last state that is on disk.
    saved: u64,
    error: Option<String>,
}

pub struct Saver {
    jobs: Sender<(u64, State)>,
    thread: JoinHandle<Store>,
    shared: Arc<Mutex<Shared>>,
    sent: u64,
}

/// What the status line says.
#[derive(PartialEq, Debug)]
pub enum Status {
    Saved,
    Saving,
    Failed(String),
}

impl Saver {
    /// `changed` is called from the saving thread when `status` has news.
    pub fn new(store: Store, changed: impl Fn() + Send + 'static) -> Self {
        let (jobs, queue) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let theirs = shared.clone();
        let thread = std::thread::spawn(move || run(store, &queue, &theirs, &changed));
        Self { jobs, thread, shared, sent: 0 }
    }

    pub fn save(&mut self, state: State) {
        self.sent += 1;
        // the thread ends only when `jobs` is dropped, or by a panic, which `status` reports
        let _ = self.jobs.send((self.sent, state));
    }

    pub fn status(&self) -> Status {
        let shared = self.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match &shared.error {
            Some(e) => Status::Failed(e.clone()),
            None if self.thread.is_finished() => Status::Failed("Saving stopped unexpectedly".into()),
            None if shared.saved == self.sent => Status::Saved,
            None => Status::Saving,
        }
    }

    /// End the thread and hand back the database, for one last save by the caller. What was
    /// still waiting is dropped: the caller has a newer state. `None`: the thread had died.
    pub fn stop(self) -> Option<Store> {
        drop(self.jobs);
        self.thread.join().ok()
    }
}

fn run(mut store: Store, queue: &Receiver<(u64, State)>, shared: &Mutex<Shared>, changed: &dyn Fn()) -> Store {
    let mut failed: Option<(u64, State)> = None;
    loop {
        let mut next = match &failed {
            None => match queue.recv() {
                Ok(job) => job,
                Err(_) => return store,
            },
            Some(again) => match queue.recv_timeout(RETRY) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => again.clone(),
                Err(RecvTimeoutError::Disconnected) => return store,
            },
        };
        let latest = Instant::now() + LATEST;
        loop {
            let left = latest.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match queue.recv_timeout(QUIET.min(left)) {
                Ok(job) => next = job,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return store,
            }
        }
        let result = store.save(&next.1.drawing, &next.1.settings);
        {
            let mut shared = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match result {
                Ok(()) => {
                    shared.saved = next.0;
                    shared.error = None;
                    failed = None;
                }
                Err(e) => {
                    shared.error = Some(e);
                    failed = Some(next);
                }
            }
        }
        changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_reaches_the_disk() {
        let folder = std::env::temp_dir().join(format!("rsdraw-saver-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let _ = std::fs::remove_file(folder.join(crate::store::FILE));
        let (store, _, settings) = Store::open(&folder).unwrap();
        let mut saver = Saver::new(store, || {});
        saver.save(State { drawing: Snapshot::default(), settings: Settings { grid: true, ..settings } });
        assert_eq!(saver.status(), Status::Saving);
        std::thread::sleep(QUIET * 3);
        assert_eq!(saver.status(), Status::Saved);
        drop(saver.stop().unwrap());
        assert!(Store::open(&folder).unwrap().2.grid);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
