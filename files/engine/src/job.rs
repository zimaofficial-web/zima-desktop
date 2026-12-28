//! Long work: progress, pause, stop, and questions ("this file exists, replace it?"). One mechanism for copying,
//! hashing, archives, duplicate search and storage analysis, so each behaves the same in the interface.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Kind, Result};
use crate::undo::Undo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Choice {
    Replace,
    /// Two folders with one name become one.
    Merge,
    KeepBoth,
    Skip,
    Retry,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AskKind {
    FileExists,
    FolderExists,
    /// A file where a folder should go, or the other way round.
    DifferentType,
    Problem,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub size: u64,
    pub modified: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub kind: AskKind,
    pub path: String,
    pub name: String,
    pub message: String,
    pub error: Option<Kind>,
    pub incoming: Option<Side>,
    pub existing: Option<Side>,
    pub choices: Vec<Choice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Running,
    Paused,
    /// Waiting for an answer.
    Asking,
    Done,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub path: String,
    pub message: String,
}

/// What a finished job reports.
#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// Problems the person chose to skip. Non-empty means the job is only partly done, and the interface says so.
    pub problems: Vec<Problem>,
    pub skipped: u64,
    /// New top-level items, to select in the window.
    pub created: Vec<String>,
    /// Folders whose content changed, for windows on drives that send no change notices.
    pub touched: Vec<String>,
    pub result: serde_json::Value,
    #[serde(skip)]
    pub undo: Option<Undo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: u64,
    pub kind: String,
    pub title: String,
    pub state: State,
    pub items: u64,
    pub items_total: u64,
    pub bytes: u64,
    pub bytes_total: u64,
    /// Bytes per second over the last few seconds.
    pub speed: u64,
    pub current: String,
    pub elapsed_ms: u64,
    pub question: Option<Question>,
    pub error: Option<Error>,
    pub outcome: Option<Outcome>,
}

#[derive(Default)]
struct Dialog {
    question: Option<Question>,
    answer: Option<Choice>,
    /// "Do this for all": remembered per kind of question.
    sticky: HashMap<AskKind, Choice>,
}

/// The job's side of the conversation: workers report here and call `check` often.
pub struct Ctl {
    stop: AtomicBool,
    paused: Mutex<bool>,
    wake: Condvar,
    dialog: Mutex<Dialog>,
    answered: Condvar,
    pub items: AtomicU64,
    pub items_total: AtomicU64,
    pub bytes: AtomicU64,
    pub bytes_total: AtomicU64,
    current: Mutex<String>,
    /// Nobody is there to answer (tests, scripts): a question becomes its error.
    unattended: bool,
}

impl Default for Ctl {
    fn default() -> Self {
        Ctl {
            stop: AtomicBool::new(false),
            paused: Mutex::new(false),
            wake: Condvar::new(),
            dialog: Mutex::default(),
            answered: Condvar::new(),
            items: AtomicU64::new(0),
            items_total: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            bytes_total: AtomicU64::new(0),
            current: Mutex::default(),
            unattended: false,
        }
    }
}

impl Ctl {
    /// For tests and scripts: answers every question of a kind the same way, and fails on the others.
    pub fn unattended(answers: &[(AskKind, Choice)]) -> Ctl {
        let c = Ctl { unattended: true, ..Default::default() };
        c.dialog.lock().sticky.extend(answers.iter().copied());
        c
    }

    /// Call between steps: returns the "stopped" error, or waits while paused.
    pub fn check(&self) -> Result<()> {
        if self.stop.load(Relaxed) {
            return Err(Error::cancelled());
        }
        let mut p = self.paused.lock();
        while *p && !self.stop.load(Relaxed) {
            self.wake.wait(&mut p);
        }
        if self.stop.load(Relaxed) { Err(Error::cancelled()) } else { Ok(()) }
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }

    pub fn now(&self, path: &Path) {
        // Best effort: the label is for people, a busy lock must not slow the copy.
        if let Some(mut c) = self.current.try_lock() {
            *c = crate::paths::display(path);
        }
    }
    pub fn add_bytes(&self, n: u64) {
        self.bytes.fetch_add(n, Relaxed);
    }
    pub fn take_back(&self, n: u64) {
        self.bytes.fetch_sub(n, Relaxed);
    }
    pub fn add_item(&self) {
        self.items.fetch_add(1, Relaxed);
    }

    pub fn ask(&self, q: Question) -> Result<Choice> {
        let mut d = self.dialog.lock();
        if let Some(c) = d.sticky.get(&q.kind).filter(|c| q.choices.contains(c)) {
            return if *c == Choice::Stop { Err(Error::cancelled()) } else { Ok(*c) };
        }
        if self.unattended {
            return Err(Error { kind: q.error.unwrap_or(Kind::Exists), message: q.message, path: Some(q.path) });
        }
        d.answer = None;
        d.question = Some(q);
        while d.answer.is_none() && !self.stop.load(Relaxed) {
            self.answered.wait(&mut d);
        }
        d.question = None;
        match d.answer.take() {
            None | Some(Choice::Stop) => Err(Error::cancelled()),
            Some(c) => Ok(c),
        }
    }

    fn set_paused(&self, v: bool) {
        *self.paused.lock() = v;
        self.wake.notify_all();
    }
    fn cancel(&self) {
        self.stop.store(true, Relaxed);
        // Taking each lock first: a worker about to wait can't miss the wake-up.
        drop(self.paused.lock());
        self.wake.notify_all();
        drop(self.dialog.lock());
        self.answered.notify_all();
    }
    fn answer(&self, c: Choice, for_all: bool) -> Result<()> {
        let mut d = self.dialog.lock();
        let Some(q) = &d.question else { return Err(Error::invalid("This question was already answered")) };
        if !q.choices.contains(&c) {
            return Err(Error::invalid("That isn't one of the choices"));
        }
        let kind = q.kind;
        if for_all && c != Choice::Retry {
            d.sticky.insert(kind, c);
        }
        d.answer = Some(c);
        self.answered.notify_all();
        Ok(())
    }
}

struct End {
    state: State,
    error: Option<Error>,
    outcome: Option<Outcome>,
    at: Instant,
}

struct Job {
    id: u64,
    kind: String,
    title: String,
    ctl: Ctl,
    started: Instant,
    end: Mutex<Option<End>>,
    /// Recent (time, bytes) samples for the speed.
    samples: Mutex<Vec<(Instant, u64)>>,
}

impl Job {
    fn snapshot(&self) -> Snapshot {
        let bytes = self.ctl.bytes.load(Relaxed);
        let end = self.end.lock();
        let question = self.ctl.dialog.lock().question.clone();
        let state = match &*end {
            Some(e) => e.state,
            None if question.is_some() => State::Asking,
            None if *self.ctl.paused.lock() => State::Paused,
            None => State::Running,
        };
        let now = Instant::now();
        let speed = {
            let mut s = self.samples.lock();
            if s.last().is_none_or(|(t, _)| now - *t >= Duration::from_millis(200)) {
                s.push((now, bytes));
            }
            s.retain(|(t, _)| now - *t < Duration::from_secs(4));
            match s.first() {
                Some((t, b)) if now - *t > Duration::from_millis(150) => (bytes.saturating_sub(*b) as f64 / (now - *t).as_secs_f64()) as u64,
                _ => 0,
            }
        };
        Snapshot {
            id: self.id,
            kind: self.kind.clone(),
            title: self.title.clone(),
            state,
            items: self.ctl.items.load(Relaxed),
            items_total: self.ctl.items_total.load(Relaxed),
            bytes,
            bytes_total: self.ctl.bytes_total.load(Relaxed),
            speed,
            current: self.ctl.current.lock().clone(),
            elapsed_ms: end.as_ref().map_or(now, |e| e.at).duration_since(self.started).as_millis() as u64,
            question,
            error: end.as_ref().and_then(|e| e.error.clone()),
            outcome: end.as_ref().and_then(|e| e.outcome.clone()),
        }
    }
}

type Notify = dyn Fn(&Snapshot) + Send + Sync;

/// Every running and recently finished job.
pub struct Jobs {
    list: Mutex<Vec<Arc<Job>>>,
    next: AtomicU64,
    notify: Box<Notify>,
    pub undo: crate::undo::History,
}

impl Jobs {
    /// `notify` is called when a job starts and ends, from the job's own thread.
    pub fn new(notify: impl Fn(&Snapshot) + Send + Sync + 'static) -> Arc<Jobs> {
        Arc::new(Jobs { list: Mutex::default(), next: AtomicU64::new(1), notify: Box::new(notify), undo: Default::default() })
    }

    pub fn start(self: &Arc<Self>, kind: &str, title: String, work: impl FnOnce(&Ctl) -> Result<Outcome> + Send + 'static) -> u64 {
        let id = self.next.fetch_add(1, Relaxed);
        let job = Arc::new(Job { id, kind: kind.into(), title, ctl: Ctl::default(), started: Instant::now(), end: Mutex::new(None), samples: Mutex::default() });
        {
            let mut list = self.list.lock();
            // Finished jobs stay a while for the interface to read; the oldest go first.
            while list.len() > 60 {
                match list.iter().position(|j| j.end.lock().is_some()) {
                    Some(i) => drop(list.remove(i)),
                    None => break,
                }
            }
            list.push(job.clone());
        }
        (self.notify)(&job.snapshot());
        let me = self.clone();
        // Folder trees are walked recursively: a deep one needs more than the default 2 MB of stack.
        let spawned = std::thread::Builder::new().name(format!("job-{id}")).stack_size(64 << 20).spawn({
            let job = job.clone();
            move || {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&job.ctl)))
                    .unwrap_or_else(|_| Err(Error::new(Kind::Other, "Something went wrong inside Zima Files. Files already finished are fine.")));
                let (state, error, outcome) = match r {
                    Ok(mut o) => {
                        if let Some(u) = o.undo.take() {
                            me.undo.push(u);
                        }
                        (State::Done, None, Some(o))
                    }
                    Err(e) if e.is_cancelled() => (State::Stopped, None, None),
                    Err(e) => (State::Failed, Some(e), None),
                };
                *job.end.lock() = Some(End { state, error, outcome, at: Instant::now() });
                (me.notify)(&job.snapshot());
            }
        });
        if let Err(e) = spawned {
            *job.end.lock() = Some(End { state: State::Failed, error: Some(e.into()), outcome: None, at: Instant::now() });
            (self.notify)(&job.snapshot());
        }
        id
    }

    fn get(&self, id: u64) -> Result<Arc<Job>> {
        self.list.lock().iter().find(|j| j.id == id).cloned().ok_or_else(|| Error::new(Kind::NotFound, "That task has ended"))
    }
    pub fn snapshot(&self, id: u64) -> Result<Snapshot> {
        Ok(self.get(id)?.snapshot())
    }
    pub fn active(&self) -> Vec<Snapshot> {
        let list = self.list.lock().clone();
        list.iter().filter(|j| j.end.lock().is_none()).map(|j| j.snapshot()).collect()
    }
    pub fn pause(&self, id: u64, paused: bool) -> Result<()> {
        self.get(id)?.ctl.set_paused(paused);
        Ok(())
    }
    pub fn cancel(&self, id: u64) -> Result<()> {
        self.get(id)?.ctl.cancel();
        Ok(())
    }
    pub fn answer(&self, id: u64, c: Choice, for_all: bool) -> Result<()> {
        self.get(id)?.ctl.answer(c, for_all)
    }
}

/// Runs `step` until it works, the person skips it (`Ok(None)`, noted in `out`) or stops the job.
pub fn with_retry<T>(ctl: &Ctl, path: &Path, out: &mut Outcome, mut step: impl FnMut(&mut Outcome) -> Result<T>) -> Result<Option<T>> {
    loop {
        match step(out) {
            Ok(v) => return Ok(Some(v)),
            Err(e) if e.is_cancelled() => return Err(e),
            Err(e) => {
                let shown = e.path.clone().unwrap_or_else(|| crate::paths::display(path));
                let q = Question {
                    kind: AskKind::Problem,
                    name: Path::new(&shown).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    path: shown.clone(),
                    message: e.message.clone(),
                    error: Some(e.kind),
                    incoming: None,
                    existing: None,
                    choices: vec![Choice::Retry, Choice::Skip, Choice::Stop],
                };
                match ctl.ask(q)? {
                    Choice::Retry => continue,
                    _ => {
                        out.problems.push(Problem { path: shown, message: e.message });
                        out.skipped += 1;
                        return Ok(None);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(jobs: &Jobs, id: u64, want: State) -> Snapshot {
        for _ in 0..500 {
            let s = jobs.snapshot(id).unwrap();
            if s.state == want {
                return s;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("job never became {want:?}: {:?}", jobs.snapshot(id));
    }

    fn question() -> Question {
        Question { kind: AskKind::FileExists, path: "/x".into(), name: "x".into(), message: "exists".into(), error: None, incoming: None, existing: None, choices: vec![Choice::Replace, Choice::Skip, Choice::Stop] }
    }

    #[test]
    fn asks_and_remembers() {
        let jobs = Jobs::new(|_| {});
        let id = jobs.start("t", "t".into(), |c| {
            let a = c.ask(question())?;
            let b = c.ask(question())?;
            Ok(Outcome { result: serde_json::json!([a, b]), ..Default::default() })
        });
        wait(&jobs, id, State::Asking);
        assert!(jobs.answer(id, Choice::Merge, false).is_err(), "not offered");
        jobs.answer(id, Choice::Skip, true).unwrap();
        assert_eq!(wait(&jobs, id, State::Done).outcome.unwrap().result, serde_json::json!(["skip", "skip"]));
    }

    #[test]
    fn pause_stop_and_panic() {
        let jobs = Jobs::new(|_| {});
        let spin = |c: &Ctl| loop {
            c.check()?;
            c.add_item();
            std::thread::sleep(Duration::from_millis(1));
        };
        let id = jobs.start("t", "t".into(), spin);
        jobs.pause(id, true).unwrap();
        wait(&jobs, id, State::Paused);
        std::thread::sleep(Duration::from_millis(20));
        let a = jobs.snapshot(id).unwrap().items;
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(a, jobs.snapshot(id).unwrap().items, "a paused job does nothing");
        jobs.cancel(id).unwrap();
        wait(&jobs, id, State::Stopped);
        // Stopping also ends a job that waits for an answer.
        let id = jobs.start("t", "t".into(), |c| c.ask(question()).map(|_| Outcome::default()));
        wait(&jobs, id, State::Asking);
        jobs.cancel(id).unwrap();
        wait(&jobs, id, State::Stopped);
        let id = jobs.start("t", "t".into(), |_| panic!("boom"));
        assert!(wait(&jobs, id, State::Failed).error.is_some());
        assert!(jobs.active().is_empty());
    }
}
