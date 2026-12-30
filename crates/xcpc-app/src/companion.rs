//! Phase 11C: the desktop's Competitive Companion receiver.
//!
//! Off by default. When enabled it binds every configured port on `127.0.0.1` only, one
//! listener thread per port, and ingests each task into the practice root (`meta.toml`,
//! `samples/`, `main.cpp` from the skeleton, never overwriting) plus a 「待补」 entry in
//! `training/logs.jsonl`. A whole contest sent as one batch comes out as one event once every
//! problem has arrived (or the batch goes quiet), so the GUI shows one summary instead of one
//! toast per problem.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use xcpc_storage::{CompanionListener, CompanionTask, PracticeProblemEntry};

use crate::state::State;

/// How long a batch waits for its remaining problems before it is reported as is.
const BATCH_QUIET: Duration = Duration::from_secs(4);

/// One bound (or failed) port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompanionPortStatus {
    pub port: u16,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The receiver as the GUI shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CompanionStatus {
    pub running: bool,
    pub ports: Vec<CompanionPortStatus>,
}

/// One received problem, as listed in an event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompanionProblem {
    pub dir: PathBuf,
    pub rel_path: String,
    pub title: String,
    pub problem_key: String,
    pub group: String,
    /// `main.cpp` was created from the skeleton (a first receipt).
    pub created: bool,
}

impl From<&PracticeProblemEntry> for CompanionProblem {
    fn from(e: &PracticeProblemEntry) -> Self {
        Self {
            dir: e.dir.clone(),
            rel_path: e.rel_path.clone(),
            title: e.meta.title.clone(),
            problem_key: e.meta.problem_key.clone(),
            group: e.group.clone(),
            created: e.main_cpp_created,
        }
    }
}

/// What the receiver reports to the GUI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CompanionEvent {
    /// One problem, or a whole batch (`batch: true`) at once.
    Received {
        problems: Vec<CompanionProblem>,
        batch: bool,
        /// The contest name Competitive Companion sent (`group`), for the batch summary.
        group: String,
    },
    /// A task arrived but could not be saved.
    Failed { title: String, message: String },
}

struct PendingBatch {
    size: usize,
    group: String,
    problems: Vec<CompanionProblem>,
    failed: usize,
    last: Instant,
}

#[derive(Default)]
struct Inner {
    stop: Option<Arc<AtomicBool>>,
    threads: Vec<JoinHandle<()>>,
    ports: Vec<CompanionPortStatus>,
    events: VecDeque<CompanionEvent>,
    batches: HashMap<String, PendingBatch>,
}

/// The receiver's threads, pending batches and event queue.
#[derive(Default)]
pub struct CompanionService {
    inner: Mutex<Inner>,
    cv: Condvar,
}

impl CompanionService {
    /// Current running state and per-port bind results.
    pub fn status(&self) -> CompanionStatus {
        let inner = self.inner.lock().unwrap();
        CompanionStatus {
            running: inner.stop.is_some(),
            ports: inner.ports.clone(),
        }
    }

    /// Stops every listener thread (they notice within a poll interval) and drops pending
    /// batches. Joins nothing: threads exit by themselves and only hold a `Weak<State>`.
    pub fn stop(&self) {
        let mut inner = self.inner.lock().unwrap();
        if let Some(stop) = inner.stop.take() {
            stop.store(true, Ordering::Release);
        }
        inner.threads.clear();
        inner.ports.clear();
        inner.batches.clear();
        self.cv.notify_all();
    }

    /// (Re)binds `ports`, stopping any previous listeners first. Ports that fail to bind (for
    /// example taken by another receiver) are reported in the status; the rest keep running.
    pub(crate) fn start(&self, state: Weak<State>, ports: &[u16]) -> CompanionStatus {
        self.stop();
        // Give the previous threads' sockets a moment to close before rebinding the same ports.
        std::thread::sleep(Duration::from_millis(60));
        let stop = Arc::new(AtomicBool::new(false));
        let mut statuses = Vec::with_capacity(ports.len());
        let mut threads = Vec::new();
        for &port in ports {
            match CompanionListener::bind(port) {
                Ok(listener) => {
                    statuses.push(CompanionPortStatus {
                        port,
                        ok: true,
                        error: None,
                    });
                    let stop = Arc::clone(&stop);
                    let weak = state.clone();
                    let handle = std::thread::Builder::new()
                        .name(format!("xcpc-companion-{port}"))
                        .spawn(move || {
                            let _ = listener.serve_until(&stop, |task| {
                                let Some(state) = weak.upgrade() else {
                                    return false;
                                };
                                state.companion_receive(&task);
                                !stop.load(Ordering::Acquire)
                            });
                        });
                    if let Ok(h) = handle {
                        threads.push(h);
                    }
                }
                Err(e) => statuses.push(CompanionPortStatus {
                    port,
                    ok: false,
                    error: Some(port_error_message(port, &e)),
                }),
            }
        }
        let mut inner = self.inner.lock().unwrap();
        if threads.is_empty() {
            stop.store(true, Ordering::Release);
        } else {
            inner.stop = Some(stop);
        }
        inner.threads = threads;
        inner.ports = statuses;
        CompanionStatus {
            running: inner.stop.is_some(),
            ports: inner.ports.clone(),
        }
    }

    /// Queues the outcome of one task, holding batch members until the batch completes.
    pub(crate) fn push(&self, task: &CompanionTask, outcome: Result<CompanionProblem, String>) {
        let mut inner = self.inner.lock().unwrap();
        let batch = task.batch.as_ref().filter(|b| b.size > 1);
        match batch {
            None => {
                let event = match outcome {
                    Ok(p) => CompanionEvent::Received {
                        problems: vec![p],
                        batch: false,
                        group: task.group.trim().to_owned(),
                    },
                    Err(message) => CompanionEvent::Failed {
                        title: task.name.trim().to_owned(),
                        message,
                    },
                };
                inner.events.push_back(event);
            }
            Some(b) => {
                let entry = inner
                    .batches
                    .entry(b.id.clone())
                    .or_insert_with(|| PendingBatch {
                        size: b.size,
                        group: task.group.trim().to_owned(),
                        problems: Vec::new(),
                        failed: 0,
                        last: Instant::now(),
                    });
                entry.last = Instant::now();
                match outcome {
                    Ok(p) => entry.problems.push(p),
                    Err(_) => entry.failed += 1,
                }
                if entry.problems.len() + entry.failed >= entry.size
                    && let Some(done) = inner.batches.remove(&b.id)
                {
                    inner.events.push_back(batch_event(done));
                }
            }
        }
        self.cv.notify_all();
    }

    /// Waits up to `timeout` for the next event; flushes batches that went quiet.
    pub fn next_event(&self, timeout: Duration) -> Option<CompanionEvent> {
        let deadline = Instant::now() + timeout;
        let mut inner = self.inner.lock().unwrap();
        loop {
            flush_quiet_batches(&mut inner);
            if let Some(ev) = inner.events.pop_front() {
                return Some(ev);
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let wait = (deadline - now).min(Duration::from_millis(250));
            inner = self.cv.wait_timeout(inner, wait).unwrap().0;
        }
    }
}

fn batch_event(done: PendingBatch) -> CompanionEvent {
    if done.problems.is_empty() {
        return CompanionEvent::Failed {
            title: done.group,
            message: format!("{} 道题都没能保存", done.failed),
        };
    }
    let mut problems = done.problems;
    problems.sort_by(|a, b| xcpc_judge::natural_cmp(&a.rel_path, &b.rel_path));
    CompanionEvent::Received {
        problems,
        batch: true,
        group: done.group,
    }
}

fn flush_quiet_batches(inner: &mut Inner) {
    let quiet: Vec<String> = inner
        .batches
        .iter()
        .filter(|(_, b)| b.last.elapsed() >= BATCH_QUIET)
        .map(|(id, _)| id.clone())
        .collect();
    for id in quiet {
        if let Some(done) = inner.batches.remove(&id) {
            inner.events.push_back(batch_event(done));
        }
    }
}

fn port_error_message(port: u16, err: &xcpc_storage::Error) -> String {
    let text = err.to_string();
    if text.contains("in use") || text.contains("AddrInUse") || text.contains("被占用") {
        format!("端口 {port} 已被占用")
    } else {
        format!("端口 {port} 无法监听：{text}")
    }
}

impl State {
    /// Ingests one task into the practice root and queues the event. Never panics; failures
    /// become `Failed` events.
    pub(crate) fn companion_receive(&self, task: &CompanionTask) {
        let outcome = self.practice_ingest_companion(task);
        self.services.companion.push(task, outcome);
    }

    /// Waits up to `timeout` for the receiver's next event.
    pub fn companion_next_event(
        &self,
        timeout: Duration,
    ) -> Option<crate::practice_types::CompanionEventJs> {
        self.services
            .companion
            .next_event(timeout)
            .map(crate::practice_types::CompanionEventJs::from)
    }

    /// Starts or stops the receiver to match the saved practice settings.
    pub fn companion_sync(self: &Arc<Self>) -> CompanionStatus {
        let config = self.practice_config();
        if !config.companion_enabled {
            self.services.companion.stop();
            return self.services.companion.status();
        }
        let wanted = config.effective_companion_ports();
        let current = self.services.companion.status();
        let same = current.running
            && current.ports.len() == wanted.len()
            && current.ports.iter().all(|p| p.ok)
            && current.ports.iter().zip(&wanted).all(|(p, w)| p.port == *w);
        if same {
            return current;
        }
        self.services.companion.start(Arc::downgrade(self), &wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xcpc_storage::CompanionBatch;

    fn task(name: &str, batch: Option<(&str, usize)>) -> CompanionTask {
        CompanionTask {
            name: name.to_owned(),
            group: "Codeforces Round 1".to_owned(),
            url: format!("https://codeforces.com/contest/1/problem/{name}"),
            time_limit: 1000,
            memory_limit: 256,
            tests: Vec::new(),
            batch: batch.map(|(id, size)| CompanionBatch {
                id: id.to_owned(),
                size,
            }),
        }
    }

    fn problem(rel: &str) -> CompanionProblem {
        CompanionProblem {
            dir: PathBuf::from(rel),
            rel_path: rel.to_owned(),
            title: rel.to_owned(),
            problem_key: rel.to_owned(),
            group: "cf".to_owned(),
            created: true,
        }
    }

    #[test]
    fn single_task_emits_immediately() {
        let svc = CompanionService::default();
        svc.push(&task("A", None), Ok(problem("cf/1/A")));
        match svc.next_event(Duration::from_millis(10)) {
            Some(CompanionEvent::Received {
                problems, batch, ..
            }) => {
                assert!(!batch);
                assert_eq!(problems.len(), 1);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(svc.next_event(Duration::from_millis(10)).is_none());
    }

    #[test]
    fn batch_waits_for_every_member_then_reports_once() {
        let svc = CompanionService::default();
        svc.push(&task("B", Some(("x", 3))), Ok(problem("cf/1/B")));
        svc.push(&task("A", Some(("x", 3))), Ok(problem("cf/1/A")));
        assert!(svc.next_event(Duration::from_millis(10)).is_none());
        svc.push(&task("C", Some(("x", 3))), Err("boom".into()));
        match svc.next_event(Duration::from_millis(10)) {
            Some(CompanionEvent::Received {
                problems,
                batch,
                group,
            }) => {
                assert!(batch);
                assert_eq!(group, "Codeforces Round 1");
                let rels: Vec<_> = problems.iter().map(|p| p.rel_path.as_str()).collect();
                assert_eq!(rels, ["cf/1/A", "cf/1/B"]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn single_failure_is_reported() {
        let svc = CompanionService::default();
        svc.push(&task("A", None), Err("disk full".into()));
        assert!(matches!(
            svc.next_event(Duration::from_millis(10)),
            Some(CompanionEvent::Failed { .. })
        ));
    }
}
