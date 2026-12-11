//! Backend wiring. **This is the file the backend integrator edits** (see
//! `docs/INTEGRATION.md`). Everything else in the frontend talks to the
//! backend only through [`BackendHandle`].
//!
//! * [`create_backends`] decides which implementation serves each capability.
//!   Today: the real engine (`tm-engine-adapter`) serves **import**; the
//!   temporary fixture serves path trace, what-if, diff and analyze, and every
//!   result produced by it is labelled FIXTURE in the UI.
//! * Calls run on one worker thread; results come back over a channel and are
//!   polled once per frame (no blocking on the UI thread).
//! * `--backend <exe>` / `TM_BACKEND` selects an out-of-process backend that
//!   speaks `tm_model::wire` (newline-delimited JSON over stdio).

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use tm_model::api::*;
use tm_model::wire;
use tm_model::*;

/// Which implementation answered — shown next to every result.
#[derive(Clone, Debug, PartialEq)]
pub struct Served {
    pub by: String,
    pub fixture: bool,
}

pub enum Job {
    Import(ImportRequest),
    Analyze(NetworkModel),
    PathTrace(NetworkModel, PathTraceRequest),
    WhatIf(NetworkModel, WhatIfRequest),
    Diff(DiffRequest),
}

pub enum Reply {
    Progress(f32, String),
    Import(Served, BackendResult<ImportResult>),
    Analyze(Served, BackendResult<Vec<Finding>>),
    PathTrace(Served, BackendResult<PathTraceResult>),
    WhatIf(Served, BackendResult<WhatIfResult>),
    Diff(Served, BackendResult<SnapshotDiff>),
}

/// One backend per capability. The same instance may serve several.
pub struct Backends {
    pub import: Box<dyn Backend>,
    pub analyze: Box<dyn Backend>,
    pub path_trace: Box<dyn Backend>,
    pub what_if: Box<dyn Backend>,
    pub diff: Box<dyn Backend>,
}

/// INTEGRATION POINT: choose implementations here.
pub fn create_backends(external: Option<String>) -> Backends {
    if let Some(path) = external {
        match ProcessBackend::spawn(&path) {
            Ok(p) => {
                let shared = Arc::new(Mutex::new(p));
                let mk = || -> Box<dyn Backend> { Box::new(SharedProcess(shared.clone())) };
                return Backends { import: mk(), analyze: mk(), path_trace: mk(), what_if: mk(), diff: mk() };
            }
            Err(e) => eprintln!("could not start backend {path}: {e}; falling back to built-in"),
        }
    }
    Backends {
        // REAL: Sol's reconstruction engine (in-process).
        import: Box::new(tm_engine_adapter::EngineBackend::default()),
        // TEMPORARY FIXTURES until the engine exposes these capabilities.
        analyze: Box::new(tm_fixtures::FixtureBackend),
        path_trace: Box::new(tm_fixtures::FixtureBackend),
        what_if: Box::new(tm_fixtures::FixtureBackend),
        diff: Box::new(tm_fixtures::FixtureBackend),
    }
}

pub struct BackendHandle {
    tx: Sender<Job>,
    pub rx: Receiver<Reply>,
    pub cancel: Arc<AtomicBool>,
    pub busy: bool,
    pub infos: Vec<(String, BackendInfo)>,
}

struct Prog {
    tx: Sender<Reply>,
    cancel: Arc<AtomicBool>,
    ctx: eframe::egui::Context,
}
impl Progress for Prog {
    fn report(&self, fraction: f32, message: &str) {
        let _ = self.tx.send(Reply::Progress(fraction, message.to_string()));
        self.ctx.request_repaint();
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

impl BackendHandle {
    pub fn start(b: Backends, ctx: eframe::egui::Context) -> Self {
        let infos = vec![
            ("import".to_string(), b.import.info()),
            ("analyze".to_string(), b.analyze.info()),
            ("path trace".to_string(), b.path_trace.info()),
            ("what-if".to_string(), b.what_if.info()),
            ("diff".to_string(), b.diff.info()),
        ];
        let (tx, jrx) = channel::<Job>();
        let (rtx, rx) = channel::<Reply>();
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        std::thread::Builder::new()
            .name("tm-backend".into())
            .spawn(move || {
                let mut b = b;
                let served = |x: &dyn Backend| {
                    let i = x.info();
                    Served { by: format!("{} {}", i.name, i.version), fixture: i.is_fixture }
                };
                for job in jrx {
                    c2.store(false, Ordering::Relaxed);
                    let p = Prog { tx: rtx.clone(), cancel: c2.clone(), ctx: ctx.clone() };
                    let reply = match job {
                        Job::Import(r) => Reply::Import(served(&*b.import), b.import.import(&r, &p)),
                        Job::Analyze(m) => Reply::Analyze(served(&*b.analyze), b.analyze.analyze(&m, &p)),
                        Job::PathTrace(m, r) => Reply::PathTrace(served(&*b.path_trace), b.path_trace.path_trace(&m, &r)),
                        Job::WhatIf(m, r) => Reply::WhatIf(served(&*b.what_if), b.what_if.what_if(&m, &r)),
                        Job::Diff(r) => Reply::Diff(served(&*b.diff), b.diff.diff(&r)),
                    };
                    let _ = rtx.send(reply);
                    ctx.request_repaint();
                }
            })
            .expect("spawn backend worker");
        Self { tx, rx, cancel, busy: false, infos }
    }
    pub fn submit(&mut self, job: Job) {
        self.busy = true;
        let _ = self.tx.send(job);
    }
    pub fn info(&self, cap: &str) -> Option<&BackendInfo> {
        self.infos.iter().find(|(c, _)| c == cap).map(|(_, i)| i)
    }
}

// --------------------------------------------------- out-of-process backend

pub struct ProcessBackend {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u64,
    info: BackendInfo,
}

impl ProcessBackend {
    pub fn spawn(path: &str) -> Result<Self, String> {
        let mut child = Command::new(path).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().map_err(|e| e.to_string())?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("no stdout")?);
        let mut p = Self { _child: child, stdin, stdout, next: 1, info: BackendInfo::default() };
        let v = p.call(wire::Call::Info, &tm_model::api::NoProgress).map_err(|e| e.to_string())?;
        p.info = serde_json::from_value(v).map_err(|e| e.to_string())?;
        Ok(p)
    }
    fn call(&mut self, call: wire::Call, progress: &dyn Progress) -> BackendResult<serde_json::Value> {
        let id = self.next;
        self.next += 1;
        let line = serde_json::to_string(&wire::Request { id, call }).map_err(|e| BackendError::Internal(e.to_string()))?;
        writeln!(self.stdin, "{line}").and_then(|_| self.stdin.flush()).map_err(|e| BackendError::Internal(format!("backend write: {e}")))?;
        loop {
            let mut buf = String::new();
            let n = self.stdout.read_line(&mut buf).map_err(|e| BackendError::Internal(e.to_string()))?;
            if n == 0 {
                return Err(BackendError::Internal("backend exited".into()));
            }
            match serde_json::from_str::<wire::Response>(&buf) {
                Ok(wire::Response::Progress { fraction, message, .. }) => progress.report(fraction, &message),
                Ok(wire::Response::Ok { id: rid, result }) if rid == id => return Ok(result),
                Ok(wire::Response::Error { id: rid, error }) if rid == id || rid == 0 => return Err(error),
                Ok(_) => continue,
                Err(e) => return Err(BackendError::Internal(format!("bad backend output: {e}: {buf}"))),
            }
        }
    }
}

struct SharedProcess(Arc<Mutex<ProcessBackend>>);

fn de<T: serde::de::DeserializeOwned>(v: BackendResult<serde_json::Value>) -> BackendResult<T> {
    v.and_then(|v| serde_json::from_value(v).map_err(|e| BackendError::Internal(e.to_string())))
}

impl Backend for SharedProcess {
    fn info(&self) -> BackendInfo {
        self.0.lock().unwrap().info.clone()
    }
    fn import(&mut self, req: &ImportRequest, p: &dyn Progress) -> BackendResult<ImportResult> {
        de(self.0.lock().unwrap().call(wire::Call::Import(req.clone()), p))
    }
    fn analyze(&mut self, model: &NetworkModel, p: &dyn Progress) -> BackendResult<Vec<Finding>> {
        de(self.0.lock().unwrap().call(wire::Call::Analyze { model: model.clone() }, p))
    }
    fn path_trace(&mut self, model: &NetworkModel, req: &PathTraceRequest) -> BackendResult<PathTraceResult> {
        de(self.0.lock().unwrap().call(wire::Call::PathTrace { model: model.clone(), request: req.clone() }, &NoProgress))
    }
    fn what_if(&mut self, model: &NetworkModel, req: &WhatIfRequest) -> BackendResult<WhatIfResult> {
        de(self.0.lock().unwrap().call(wire::Call::WhatIf { model: model.clone(), request: req.clone() }, &NoProgress))
    }
    fn diff(&mut self, req: &DiffRequest) -> BackendResult<SnapshotDiff> {
        de(self.0.lock().unwrap().call(wire::Call::Diff(req.clone()), &NoProgress))
    }
}
