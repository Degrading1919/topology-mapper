//! JSON protocol for an out-of-process backend.
//!
//! The frontend starts the backend executable once and keeps it running.
//! Communication is **newline-delimited JSON** (one object per line, UTF-8):
//!
//! * frontend → backend on **stdin**: [`Request`]
//! * backend → frontend on **stdout**: zero or more [`Response::Progress`]
//!   lines, then exactly one final response for that request id
//!   ([`Response::Ok`] or [`Response::Error`]).
//! * stderr is captured into the app's Console tab.
//!
//! Requests are sent one at a time (no pipelining). To cancel, the frontend
//! sends `{"id":N,"method":"cancel"}`; the backend should answer the pending
//! request with `Error(Cancelled)`.
//!
//! Example (see `contract/examples/` for complete payloads):
//! ```text
//! > {"id":1,"method":"info"}
//! < {"id":1,"status":"ok","result":{"name":"tm-backend","version":"0.1.0",...}}
//! > {"id":2,"method":"import","params":{"files":[...],"options":{...}}}
//! < {"id":2,"status":"progress","fraction":0.4,"message":"parsing dc1-wan-r1.conf"}
//! < {"id":2,"status":"ok","result":{"model":{...},"log":[...]}}
//! ```

use crate::api::*;
use crate::net::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub call: Call,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    Info,
    Import(ImportRequest),
    Analyze { model: NetworkModel },
    PathTrace { model: NetworkModel, request: PathTraceRequest },
    WhatIf { model: NetworkModel, request: WhatIfRequest },
    Diff(DiffRequest),
    Cancel,
    Shutdown,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Progress { id: u64, fraction: f32, message: String },
    Ok { id: u64, result: serde_json::Value },
    Error { id: u64, error: BackendError },
}

/// Serve the protocol on stdin/stdout with any in-process [`Backend`].
/// A backend crate can expose itself as an executable with:
/// ```ignore
/// fn main() { tm_model::wire::serve_stdio(MyBackend::new()) }
/// ```
pub fn serve_stdio<B: Backend>(mut backend: B) {
    use std::io::{BufRead, Write};
    let stdin = std::io::stdin();
    let stdout = std::sync::Arc::new(std::sync::Mutex::new(std::io::stdout()));
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let req: Request = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                let resp = Response::Error { id: 0, error: BackendError::InvalidRequest(e.to_string()) };
                let mut o = stdout.lock().unwrap();
                let _ = writeln!(o, "{}", serde_json::to_string(&resp).unwrap());
                let _ = o.flush();
                continue;
            }
        };
        let id = req.id;
        struct P {
            id: u64,
            out: std::sync::Arc<std::sync::Mutex<std::io::Stdout>>,
        }
        impl Progress for P {
            fn report(&self, fraction: f32, message: &str) {
                let r = Response::Progress { id: self.id, fraction, message: message.to_string() };
                let mut o = self.out.lock().unwrap();
                let _ = writeln!(o, "{}", serde_json::to_string(&r).unwrap());
                let _ = o.flush();
            }
            fn cancelled(&self) -> bool {
                false
            }
        }
        let p = P { id, out: stdout.clone() };
        let to_json = |v: Result<serde_json::Value, BackendError>| match v {
            Ok(result) => Response::Ok { id, result },
            Err(error) => Response::Error { id, error },
        };
        fn j<T: Serialize>(r: BackendResult<T>) -> Result<serde_json::Value, BackendError> {
            r.and_then(|v| serde_json::to_value(v).map_err(|e| BackendError::Internal(e.to_string())))
        }
        let resp = match req.call {
            Call::Info => to_json(j(Ok(backend.info()))),
            Call::Import(r) => to_json(j(backend.import(&r, &p))),
            Call::Analyze { model } => to_json(j(backend.analyze(&model, &p))),
            Call::PathTrace { model, request } => to_json(j(backend.path_trace(&model, &request))),
            Call::WhatIf { model, request } => to_json(j(backend.what_if(&model, &request))),
            Call::Diff(r) => to_json(j(backend.diff(&r))),
            Call::Cancel => continue,
            Call::Shutdown => break,
        };
        let mut o = stdout.lock().unwrap();
        let _ = writeln!(o, "{}", serde_json::to_string(&resp).unwrap());
        let _ = o.flush();
    }
}
