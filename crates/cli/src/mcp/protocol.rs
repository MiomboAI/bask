//! The Model Context Protocol, as far as a server with nothing but tools needs it: revision
//! 2026-07-28, where each request tells its version, and those before it, where a client
//! first says `initialize`.

use super::line::{Line, Message};
use super::tools::{Tools, TOOLS};
use crate::json::Json;
use crate::reader::parse;

const VERSION: &str = "2026-07-28";
/// With `initialize`. What a server with tools says is the same in all of them.
const OLD: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// Milliseconds that a client may keep the list of tools: it never changes while this runs.
const KEEP: usize = 3_600_000;

const NO_JSON: i32 = -32700;
const NO_REQUEST: i32 = -32600;
const NO_METHOD: i32 = -32601;
const NO_PARAMS: i32 = -32602;
const NO_VERSION: i32 = -32022;

pub struct Server {
    tools: Tools,
    /// Whether the client has said `initialize`, and so says nothing of versions later.
    old: bool,
}

struct Fault {
    code: i32,
    message: String,
    data: Option<Json>,
}

fn fault(code: i32, message: impl Into<String>) -> Fault {
    Fault { code, message: message.into(), data: None }
}

impl Server {
    pub fn new(tools: Tools) -> Server {
        Server { tools, old: false }
    }

    /// The answer to a message, if it wants one.
    pub fn reply(&mut self, message: Message, line: &Line) -> Option<Json> {
        let (id, done) = match message {
            Err(e) => (None, Err(fault(NO_JSON, format!("this is no JSON: {e}")))),
            Ok(m) => match (m.get("id"), m.get("method").and_then(Json::text)) {
                // News needs no answer, and answers are to nothing that was asked here.
                (None, Some(_)) => return None,
                (Some(_), None) if m.get("result").or(m.get("error")).is_some() => return None,
                (Some(id @ (Json::Text(_) | Json::Number(_))), Some(method)) if m.get("jsonrpc").and_then(Json::text) == Some("2.0") => {
                    (Some(id.clone()), self.result(method, m.get("params").unwrap_or(&Json::Null), line))
                }
                _ => (None, Err(fault(NO_REQUEST, "a request has jsonrpc \"2.0\", an id and a method"))),
            },
        };
        let mut reply = vec![("jsonrpc".into(), "2.0".into())];
        reply.extend(id.map(|id| ("id".into(), id)));
        reply.push(match done {
            Ok(result) => ("result".into(), result),
            Err(f) => {
                let mut error = vec![("code".into(), Json::Number(f.code.into())), ("message".into(), f.message.into())];
                error.extend(f.data.map(|d| ("data".into(), d)));
                ("error".into(), Json::Object(error))
            }
        });
        Some(Json::Object(reply))
    }

    fn result(&mut self, method: &str, params: &Json, line: &Line) -> Result<Json, Fault> {
        let can = || Json::from([("tools", Json::Object(vec![]))]);
        let me = || Json::from([("name", "emulsion".into()), ("version", env!("CARGO_PKG_VERSION").into())]);
        if method == "initialize" {
            self.old = true;
            let asked = params.get("protocolVersion").and_then(Json::text);
            let version = OLD.into_iter().find(|v| asked == Some(v)).unwrap_or(OLD[0]);
            return Ok(Json::from([("protocolVersion", version.into()), ("capabilities", can()), ("serverInfo", me())]));
        }
        if !self.old || params.get("_meta").is_some_and(|m| m.get(&about("protocolVersion")).is_some()) {
            known(params)?;
        }
        let result = match method {
            "server/discover" => vec![("supportedVersions", Json::from_iter([VERSION])), ("capabilities", can()), ("ttlMs", KEEP.into()), ("cacheScope", "public".into())],
            "tools/list" => vec![("tools", parse(TOOLS).unwrap_or_default()), ("ttlMs", KEEP.into()), ("cacheScope", "public".into())],
            "tools/call" => {
                let tool = params.get("name").and_then(Json::text).ok_or_else(|| fault(NO_PARAMS, "a call needs the name of a tool"))?;
                let nothing = Json::Object(vec![]);
                let args = params.get("arguments").unwrap_or(&nothing);
                if !matches!(args, Json::Object(_)) {
                    return Err(fault(NO_PARAMS, "arguments must be an object"));
                }
                let told = self.tools.call(tool, args, line).ok_or_else(|| fault(NO_PARAMS, format!("Unknown tool: {tool}")))?;
                let wrong = told.is_err();
                let content = told.unwrap_or_else(|e| vec![Json::from([("type", "text".into()), ("text", e.into())])]);
                vec![("content", Json::List(content)), ("isError", Json::Bool(wrong))]
            }
            // Clients of that time take nothing more in the answer.
            "ping" if self.old => return Ok(Json::Object(vec![])),
            _ => return Err(fault(NO_METHOD, format!("there is no {method} here"))),
        };
        let all = [("resultType", "complete".into())].into_iter().chain(result);
        let who = ("_meta".into(), Json::Object(vec![(about("serverInfo").into(), me())]));
        Ok(Json::Object(all.map(|(name, v)| (name.into(), v)).chain([who]).collect()))
    }
}

/// How the protocol names what it says about a message.
fn about(what: &str) -> String {
    format!("io.modelcontextprotocol/{what}")
}

/// Whether a request tells what each has to tell, and a version that is known here.
fn known(params: &Json) -> Result<(), Fault> {
    let tells = |what: &str| params.get("_meta").and_then(|m| m.get(&about(what)));
    let missing = |what: &str| fault(NO_PARAMS, format!("_meta lacks {}; this server knows {VERSION}, and older versions after initialize", about(what)));
    let version = tells("protocolVersion").and_then(Json::text).ok_or_else(|| missing("protocolVersion"))?;
    if version != VERSION {
        let data = Json::from([("supported", Json::from_iter([VERSION])), ("requested", version.into())]);
        return Err(Fault { data: Some(data), ..fault(NO_VERSION, "Unsupported protocol version") });
    }
    tells("clientCapabilities").map(|_| ()).ok_or_else(|| missing("clientCapabilities"))
}
