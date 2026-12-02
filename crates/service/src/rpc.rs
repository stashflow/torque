use crate::app::{RpcError, SimApp};
use crate::timeline::{Direction, Timeline};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use torque_api::{
    negotiate, ApiVersion, ErrorCode, ErrorObject, Negotiation, Request, RequestId, Response,
    JSONRPC, SERVER_API_VERSION,
};

const MAX_LINE: usize = 256 * 1024;

/// One client connection.
#[derive(Debug)]
pub struct Session {
    pub app: SimApp,
    token_sha256: [u8; 32],
    negotiated: Option<ApiVersion>,
    pub timeline: Timeline,
}

fn sha(s: &[u8]) -> [u8; 32] {
    let d = Sha256::digest(s);
    let mut o = [0u8; 32];
    o.copy_from_slice(&d);
    o
}

/// Constant-time equality for equal-length digests.
fn ct_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn error_line(id: RequestId, code: ErrorCode, message: &str) -> String {
    serde_json::to_string(&Response {
        jsonrpc: JSONRPC.into(),
        id,
        result: None,
        error: Some(ErrorObject {
            code: code.code(),
            message: message.into(),
            data: None,
        }),
    })
    .unwrap_or_default()
}

impl Session {
    pub fn new(app: SimApp, token: &str) -> Self {
        Self {
            app,
            token_sha256: sha(token.as_bytes()),
            negotiated: None,
            timeline: Timeline::default(),
        }
    }

    /// Handles one request line; returns event notifications then the response.
    pub fn handle_line(&mut self, line: &str) -> Vec<String> {
        self.timeline.push(Direction::Request, line);
        let out = self.dispatch(line);
        for l in &out {
            let dir = if l.contains("\"method\":\"event\"") {
                Direction::Event
            } else {
                Direction::Response
            };
            self.timeline.push(dir, l);
        }
        out
    }

    fn dispatch(&mut self, line: &str) -> Vec<String> {
        let null_id = RequestId::Number(0);
        if line.len() > MAX_LINE {
            return vec![error_line(
                null_id,
                ErrorCode::InvalidRequest,
                "request too large",
            )];
        }
        let req: Request = match serde_json::from_str(line) {
            Ok(r) => r,
            Err(_) => {
                return vec![error_line(
                    null_id,
                    ErrorCode::ParseError,
                    "not a JSON-RPC request",
                )]
            }
        };
        if req.jsonrpc != JSONRPC {
            return vec![error_line(
                req.id,
                ErrorCode::InvalidRequest,
                "jsonrpc must be 2.0",
            )];
        }
        let params = req.params.clone().unwrap_or(Value::Null);
        if req.method == "session.hello" {
            return vec![self.hello(req.id, &params)];
        }
        if self.negotiated.is_none() {
            return vec![error_line(
                req.id,
                ErrorCode::NotAuthorized,
                "session.hello with a valid token is required first",
            )];
        }
        let Some(method) = torque_api::Method::from_name(&req.method) else {
            return vec![error_line(
                req.id,
                ErrorCode::MethodNotFound,
                "unknown method",
            )];
        };
        let result = self.app.call(method, &params);
        let mut out: Vec<String> = self
            .app
            .drain_events()
            .into_iter()
            .map(|e| {
                serde_json::to_string(&json!({"jsonrpc": JSONRPC, "method": "event", "params": e}))
                    .unwrap_or_default()
            })
            .collect();
        out.push(match result {
            Ok(v) => serde_json::to_string(&Response {
                jsonrpc: JSONRPC.into(),
                id: req.id,
                result: Some(v),
                error: None,
            })
            .unwrap_or_default(),
            Err(RpcError { code, message }) => error_line(req.id, code, &message),
        });
        out
    }

    fn hello(&mut self, id: RequestId, params: &Value) -> String {
        let token = params.get("token").and_then(Value::as_str).unwrap_or("");
        if !ct_eq(&sha(token.as_bytes()), &self.token_sha256) {
            return error_line(id, ErrorCode::NotAuthorized, "bad session token");
        }
        let client: Option<ApiVersion> = params
            .get("api_version")
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok());
        let Some(client) = client else {
            return error_line(id, ErrorCode::InvalidParams, "api_version required");
        };
        match negotiate(client, SERVER_API_VERSION) {
            n @ Negotiation::Accepted { .. } => {
                self.negotiated = Some(client);
                serde_json::to_string(&Response {
                    jsonrpc: JSONRPC.into(),
                    id,
                    result: serde_json::to_value(n).ok(),
                    error: None,
                })
                .unwrap_or_default()
            }
            Negotiation::Rejected { reason, .. } => {
                error_line(id, ErrorCode::VersionRejected, &reason)
            }
        }
    }
}
