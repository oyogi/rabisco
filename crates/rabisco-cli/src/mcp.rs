//! `rabisco mcp`: a Model Context Protocol server on stdin/stdout, so that
//! agents can search the index. Read-only, it speaks 2026-07-28 (stateless, a
//! version in every request's `_meta`) and the earlier `initialize` revisions.

use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use anyhow::{Context, bail};
use rabisco_library::Request;
use rabisco_model::Model;
use serde_json::{Map, Value, json};

/// the stateless revision, answered without a handshake.
const MODERN: &str = "2026-07-28";
/// revisions negotiated with `initialize`, newest first.
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";

const TOOL: &str = "search_pictures";
const LOCAL_PATH: &str = "^(/|file:///)";
const DEFAULT_RESULTS: usize = 10;
const MAX_RESULTS: usize = 100;
const INSTRUCTIONS: &str = "Searches the pictures Rabisco has indexed on this computer, offline. \
    Describe a picture in words, give an example picture, or both; results are file paths, best first.";

/// quiet time after which the encoders' memory goes back to the system.
const UNLOAD_AFTER: Duration = Duration::from_secs(90);

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const UNSUPPORTED_VERSION: i64 = -32022;

/// what an agent asked for, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub text: Option<String>,
    pub example: Option<PathBuf>,
    pub folder: Option<PathBuf>,
    pub n: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub score: f32,
    pub similarity: Option<f32>,
}

pub trait Searcher {
    /// the best `query.n` pictures, or a message for the agent.
    fn search(&mut self, query: &Query) -> Result<Vec<Hit>, String>;
    /// nobody has searched for a while.
    fn rest(&mut self) {}
}

#[derive(Debug)]
pub struct Server<S> {
    searcher: S,
    /// the revision an `initialize` chose, which requests without `_meta` follow.
    legacy: Option<&'static str>,
    unload_after: Duration,
}

#[derive(Debug)]
struct Error {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl Error {
    fn new(code: i64, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), data: None }
    }
}

impl<S: Searcher> Server<S> {
    pub fn new(searcher: S) -> Self {
        Self { searcher, legacy: None, unload_after: UNLOAD_AFTER }
    }

    /// answers one message per line until the input ends.
    pub fn serve<R: BufRead>(
        &mut self,
        open_input: impl FnOnce() -> R + Send + 'static,
        mut output: impl Write,
    ) -> std::io::Result<()> {
        // read on another thread, so that this one notices the silence
        let (lines, next) = mpsc::sync_channel(1);
        std::thread::spawn(move || open_input().split(b'\n').try_for_each(|line| lines.send(line)));
        loop {
            let line = match next.recv_timeout(self.unload_after) {
                Err(RecvTimeoutError::Timeout) => {
                    self.searcher.rest();
                    next.recv().ok()
                }
                line => line.ok(),
            };
            let Some(line) = line.transpose()? else { return Ok(()) };
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            if let Some(reply) = self.handle(&line) {
                writeln!(output, "{reply}")?;
                output.flush()?;
            }
        }
    }

    /// the reply to one message, if it needs one.
    pub fn handle(&mut self, line: &[u8]) -> Option<String> {
        // Lossy UTF-8 conversion could silently select a different file or
        // change a request ID. Reject only the malformed JSON line.
        let message: Value = match serde_json::from_slice(line) {
            Ok(message) => message,
            Err(e) => return Some(reply(&Value::Null, Err(Error::new(PARSE_ERROR, format!("Parse error: {e}"))))),
        };
        let Some(object) = message.as_object() else {
            return Some(reply(&Value::Null, Err(Error::new(INVALID_REQUEST, "Expected one JSON-RPC message object"))));
        };
        let id = object.get("id").filter(|id| id.is_string() || id.is_number());
        match (object.get("method").and_then(Value::as_str), id) {
            // notifications (initialized, cancelled) need nothing from a synchronous server.
            (Some(_), None) if !object.contains_key("id") => None,
            // replies: this server never sends requests.
            (None, _) if object.contains_key("result") || object.contains_key("error") => None,
            (Some(method), Some(id)) if object.get("jsonrpc").and_then(Value::as_str) == Some("2.0") => {
                Some(reply(id, self.request(method, object.get("params"))))
            }
            (_, id) => Some(reply(id.unwrap_or(&Value::Null), Err(Error::new(INVALID_REQUEST, "Invalid Request")))),
        }
    }

    fn request(&mut self, method: &str, params: Option<&Value>) -> Result<Value, Error> {
        let empty = Map::new();
        let params = match params {
            None => &empty,
            Some(Value::Object(params)) => params,
            Some(_) => return Err(Error::new(INVALID_PARAMS, "params must be an object")),
        };
        match method {
            "initialize" => Ok(self.initialize(params)),
            "ping" => Ok(json!({})),
            "server/discover" => self.check_version(params).map(|()| discover()),
            "tools/list" => {
                self.check_version(params)?;
                if params.contains_key("cursor") {
                    return Err(Error::new(INVALID_PARAMS, "Invalid cursor"));
                }
                Ok(json!({ "tools": [tool()], "ttlMs": 3_600_000, "cacheScope": "public" }))
            }
            "tools/call" => {
                self.check_version(params)?;
                self.call(params)
            }
            _ => Err(Error::new(METHOD_NOT_FOUND, format!("Method not found: {method}"))),
        }
    }

    /// the handshake of revisions before 2026-07-28.
    fn initialize(&mut self, params: &Map<String, Value>) -> Value {
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        let version = LEGACY.iter().copied().find(|v| Some(*v) == requested).unwrap_or(LEGACY[0]);
        self.legacy = Some(version);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": {} },
            "serverInfo": server_info(),
            "instructions": INSTRUCTIONS,
        })
    }

    fn check_version(&self, params: &Map<String, Value>) -> Result<(), Error> {
        let meta = params.get("_meta").and_then(Value::as_object);
        match meta.and_then(|m| m.get(META_VERSION)) {
            Some(Value::String(v)) if v == MODERN => {
                if meta.is_some_and(|m| m.get(META_CAPABILITIES).is_some_and(Value::is_object)) {
                    Ok(())
                } else {
                    Err(Error::new(INVALID_PARAMS, format!("_meta lacks {META_CAPABILITIES}")))
                }
            }
            Some(requested) => Err(Error {
                code: UNSUPPORTED_VERSION,
                message: "Unsupported protocol version".into(),
                data: Some(json!({ "supported": supported(), "requested": requested })),
            }),
            None if self.legacy.is_some() => Ok(()),
            None => {
                Err(Error::new(INVALID_PARAMS, format!("_meta lacks {META_VERSION}; send it, or initialize first")))
            }
        }
    }

    fn call(&mut self, params: &Map<String, Value>) -> Result<Value, Error> {
        let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
        if name != TOOL {
            return Err(Error::new(INVALID_PARAMS, format!("Unknown tool: {name}")));
        }
        let hits =
            parse_query(params.get("arguments").unwrap_or(&json!({}))).and_then(|query| self.searcher.search(&query));
        Ok(match hits {
            Ok(hits) => {
                let results: Vec<Value> = hits.iter().map(hit_json).collect();
                let structured = json!({ "results": results });
                json!({
                    "content": [{ "type": "text", "text": structured.to_string() }],
                    "structuredContent": structured,
                    "isError": false,
                })
            }
            Err(message) => json!({ "content": [{ "type": "text", "text": message }], "isError": true }),
        })
    }
}

impl Default for Query {
    fn default() -> Self {
        Self { text: None, example: None, folder: None, n: DEFAULT_RESULTS }
    }
}

fn parse_query(arguments: &Value) -> Result<Query, String> {
    let Some(arguments) = arguments.as_object() else { return Err("arguments must be an object".into()) };
    let mut query = Query::default();
    for (key, value) in arguments {
        match key.as_str() {
            "text" => {
                let text = value.as_str().ok_or("text must be a string")?.trim();
                query.text = rabisco_library::has_text_terms(text).then(|| text.to_owned());
            }
            "example" => query.example = Some(absolute_path(key, value)?),
            "folder" => query.folder = Some(absolute_path(key, value)?),
            "n" => {
                query.n = value
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|n| (1..=MAX_RESULTS).contains(n))
                    .ok_or(format!("n must be a whole number from 1 to {MAX_RESULTS}"))?;
            }
            _ => return Err(format!("unknown argument {key:?}; use text, example, folder and n")),
        }
    }
    if query.text.is_none() && query.example.is_none() {
        return Err("give text, example or both".into());
    }
    Ok(query)
}

fn absolute_path(key: &str, value: &Value) -> Result<PathBuf, String> {
    value.as_str().and_then(local_path).ok_or_else(|| format!("{key} must be an absolute path or a local file:/// URI"))
}

/// A result whose name is not Unicode can only be passed back by its URI.
/// Decode bytes exactly once, leaving ordinary absolute paths untouched.
fn local_path(value: &str) -> Option<PathBuf> {
    if value.contains('\0') {
        return None;
    }
    if value.starts_with('/') {
        return Some(value.into());
    }
    let path = value.strip_prefix("file://")?;
    if !path.starts_with('/') || path.contains(['?', '#']) {
        return None;
    }
    let mut bytes = path.bytes();
    let mut decoded = Vec::with_capacity(path.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            let escaped = (high * 16 + low) as u8;
            if matches!(escaped, 0 | b'/') {
                return None;
            }
            decoded.push(escaped);
        } else {
            decoded.push(byte);
        }
    }
    Some(OsString::from_vec(decoded).into())
}

fn hit_json(hit: &Hit) -> Value {
    let mut value = crate::result_json(&hit.path, hit.score);
    if let Some(similarity) = hit.similarity {
        value["similarity"] = json!(similarity);
    }
    value
}

fn reply(id: &Value, result: Result<Value, Error>) -> String {
    let message = match result {
        Ok(mut result) => {
            if let Some(result) = result.as_object_mut() {
                result.insert("resultType".into(), "complete".into());
                result.insert("_meta".into(), json!({ META_SERVER: server_info() }));
            }
            json!({ "jsonrpc": "2.0", "id": id, "result": result })
        }
        Err(Error { code, message, data }) => {
            let mut error = json!({ "code": code, "message": message });
            if let Some(data) = data {
                error["data"] = data;
            }
            json!({ "jsonrpc": "2.0", "id": id, "error": error })
        }
    };
    message.to_string()
}

fn supported() -> Vec<&'static str> {
    std::iter::once(MODERN).chain(LEGACY).collect()
}

fn server_info() -> Value {
    json!({ "name": "rabisco", "title": "Rabisco", "version": env!("CARGO_PKG_VERSION") })
}

fn discover() -> Value {
    json!({
        "supportedVersions": supported(),
        "capabilities": { "tools": {} },
        "instructions": INSTRUCTIONS,
        "ttlMs": 3_600_000,
        "cacheScope": "public",
    })
}

fn tool() -> Value {
    json!({
        "name": TOOL,
        "title": "Search pictures",
        "description": "Find pictures on this computer by what they show, described in any language, \
            or by their likeness to an example picture, or both. Searches the entire local index unless a folder is given \
            and returns file paths, best match first.",
        "inputSchema": {
            "type": "object",
            "anyOf": [
                { "required": ["text"], "properties": { "text": { "pattern": r"\S" } } },
                { "required": ["example"] }
            ],
            "properties": {
                "text": { "type": "string", "description": "What the picture shows, e.g. \"a red bicycle by the sea\"." },
                "example": { "type": "string", "pattern": LOCAL_PATH, "description": "Absolute path or local file URI of an example picture. Use a result's uri when present." },
                "folder": { "type": "string", "pattern": LOCAL_PATH, "description": "Only search under this folder (absolute path or local file URI)." },
                "n": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_RESULTS,
                    "default": DEFAULT_RESULTS,
                    "description": "How many results to return.",
                },
            },
            "additionalProperties": false,
        },
        "outputSchema": {
            "type": "object",
            "properties": {
                "results": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "path": { "type": "string" },
                            "uri": { "type": "string", "description": "Opens the file; only when its name is not valid Unicode." },
                            "score": { "type": "number", "description": "Higher is better; compare within one search only." },
                            "similarity": {
                                "type": "number",
                                "description": "0 to 1, likeness to the example; only when one was given.",
                            },
                        },
                        "required": ["path", "score"],
                    },
                },
            },
            "required": ["results"],
        },
        "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
    })
}

/// searches the index in `cache`, loading the model on the first search.
#[derive(Debug)]
pub struct LibrarySearcher {
    pub cache: PathBuf,
    pub model_dir: PathBuf,
    pub threads: usize,
    pub model: Option<Model>,
    pub desktop: crate::Desktop,
}

impl LibrarySearcher {
    fn run(&mut self, query: &Query) -> anyhow::Result<Vec<Hit>> {
        // reopened per search, so pictures indexed meanwhile are found.
        let library = self.desktop.open(&self.cache)?;
        if library.is_empty() {
            bail!(crate::NOTHING_INDEXED);
        }
        let scope = query.folder.as_deref().map(|p| crate::indexed_folder(&library, p)).transpose()?;
        let example = query.example.as_deref().map(|p| crate::preview(&library, p)).transpose()?;
        let model = match &mut self.model {
            Some(model) => model,
            slot @ None => slot.insert(
                Model::open(&self.model_dir, self.threads)
                    .with_context(|| format!("loading {}", self.model_dir.display()))?,
            ),
        };
        let request = Request {
            example,
            example_path: query.example.as_deref().map(|p| crate::as_indexed(&library, p)).transpose()?,
            text: query.text.clone(),
            scope,
            ..Request::default()
        };
        let found = library.search(model, &request, query.n)?;
        Ok(found.into_iter().map(|f| Hit { path: f.path, score: f.score, similarity: f.similarity }).collect())
    }
}

impl Searcher for LibrarySearcher {
    fn search(&mut self, query: &Query) -> Result<Vec<Hit>, String> {
        self.run(query).map_err(|e| format!("{e:#}"))
    }

    fn rest(&mut self) {
        if let Some(model) = &self.model {
            model.unload();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    use super::*;

    /// remembers queries and answers with fixed hits, or fails.
    #[derive(Default)]
    struct Fake {
        queries: Vec<Query>,
        fail: bool,
        rests: usize,
    }

    impl Searcher for Fake {
        fn search(&mut self, query: &Query) -> Result<Vec<Hit>, String> {
            self.queries.push(query.clone());
            if self.fail {
                return Err("no pictures are indexed yet".into());
            }
            Ok(vec![
                Hit { path: "/p/beach.jpg".into(), score: 2.5, similarity: Some(0.75) },
                Hit { path: "/p/cat.png".into(), score: 1.0, similarity: None },
                Hit { path: OsStr::from_bytes(b"/p/caf\xe9.jpg").into(), score: 0.5, similarity: None },
            ])
        }

        fn rest(&mut self) {
            self.rests += 1;
        }
    }

    fn meta() -> Value {
        json!({ META_VERSION: MODERN, META_CAPABILITIES: {}, "io.modelcontextprotocol/clientInfo": { "name": "t", "version": "1" } })
    }

    fn send(server: &mut Server<Fake>, message: &Value) -> Value {
        let line = server.handle(message.to_string().as_bytes()).expect("a reply");
        assert!(!line.contains('\n'), "stdio messages are single lines");
        serde_json::from_str(&line).unwrap()
    }

    fn call(server: &mut Server<Fake>, arguments: &Value) -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": TOOL, "arguments": arguments, "_meta": meta() } });
        send(server, &request)["result"].take()
    }

    #[test]
    fn punctuation_alone_never_starts_a_text_search() {
        assert!(parse_query(&json!({"text": "!!!"})).is_err());
        let query = parse_query(&json!({"text": "...", "example": "/picture.jpg"})).unwrap();
        assert!(query.text.is_none() && query.example.is_some());
    }

    #[test]
    fn discovers_without_a_handshake() {
        let mut server = Server::new(Fake::default());
        let reply = send(
            &mut server,
            &json!({ "jsonrpc": "2.0", "id": "d", "method": "server/discover", "params": { "_meta": meta() } }),
        );
        assert_eq!(reply["id"], "d");
        let result = &reply["result"];
        assert_eq!(result["resultType"], "complete");
        assert_eq!(result["supportedVersions"][0], MODERN);
        assert!(result["capabilities"]["tools"].is_object());
        assert_eq!(result["_meta"][META_SERVER]["name"], "rabisco");
    }

    #[test]
    fn lists_one_read_only_tool() {
        let mut server = Server::new(Fake::default());
        let reply = send(
            &mut server,
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": { "_meta": meta() } }),
        );
        let result = &reply["result"];
        assert_eq!(result["tools"].as_array().unwrap().len(), 1);
        let tool = &result["tools"][0];
        assert_eq!(tool["name"], TOOL);
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["annotations"]["openWorldHint"], false);
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(result["ttlMs"].is_u64());
        assert_eq!(result["cacheScope"], "public");
    }

    #[test]
    fn requires_a_version_without_a_handshake() {
        let mut server = Server::new(Fake::default());
        let reply = send(&mut server, &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
        assert_eq!(reply["error"]["code"], INVALID_PARAMS);
        let no_capabilities = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list",
            "params": { "_meta": { META_VERSION: MODERN } } });
        assert_eq!(send(&mut server, &no_capabilities)["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn rejects_unknown_versions_naming_the_supported_ones() {
        let mut server = Server::new(Fake::default());
        let reply = send(
            &mut server,
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list",
            "params": { "_meta": { META_VERSION: "1900-01-01", META_CAPABILITIES: {} } } }),
        );
        assert_eq!(reply["error"]["code"], UNSUPPORTED_VERSION);
        assert_eq!(reply["error"]["data"]["requested"], "1900-01-01");
        assert_eq!(reply["error"]["data"]["supported"][0], MODERN);
    }

    #[test]
    fn serves_older_clients_after_initialize() {
        let mut server = Server::new(Fake::default());
        let init = |version: &str| {
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
                "protocolVersion": version, "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } })
        };
        assert_eq!(send(&mut server, &init("2025-06-18"))["result"]["protocolVersion"], "2025-06-18");
        let reply = send(&mut server, &init("2099-01-01"));
        assert_eq!(reply["result"]["protocolVersion"], LEGACY[0]);
        assert!(reply["result"]["capabilities"]["tools"].is_object());
        assert_eq!(reply["result"]["serverInfo"]["name"], "rabisco");
        assert_eq!(server.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#), None);
        let listed = send(&mut server, &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
        assert_eq!(listed["result"]["tools"][0]["name"], TOOL);
        assert_eq!(send(&mut server, &json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }))["id"], 2);
    }

    #[test]
    fn searches_and_returns_structured_results() {
        let mut server = Server::new(Fake::default());
        let result = call(&mut server, &json!({ "text": " at the beach ", "folder": "/p", "n": 2 }));
        assert_eq!(result["isError"], false);
        let structured = &result["structuredContent"];
        assert_eq!(structured["results"][0]["path"], "/p/beach.jpg");
        assert_eq!(structured["results"][0]["similarity"], 0.75);
        assert!(structured["results"][1].get("similarity").is_none());
        let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(&text, structured);
        let expected = Query { text: Some("at the beach".into()), folder: Some("/p".into()), n: 2, ..Query::default() };
        assert_eq!(server.searcher.queries, [expected]);
    }

    #[test]
    fn a_name_that_is_not_unicode_comes_back_with_its_address() {
        let mut server = Server::new(Fake::default());
        let result = call(&mut server, &json!({ "text": "coffee" }));
        let results = &result["structuredContent"]["results"];
        assert_eq!(results[2]["path"], "/p/caf\u{fffd}.jpg");
        assert_eq!(results[2]["uri"], "file:///p/caf%E9.jpg");
        assert!(results[0].get("uri").is_none());

        let next = call(&mut server, &json!({ "example": results[2]["uri"], "folder": "file:///p" }));
        assert_eq!(next["isError"], false);
        let query = &server.searcher.queries[1];
        assert_eq!(query.example.as_ref().unwrap().as_os_str().as_bytes(), b"/p/caf\xe9.jpg");
        assert_eq!(query.folder, Some("/p".into()));
    }

    #[test]
    fn local_file_uris_round_trip_bytes_and_never_decode_a_plain_path() {
        let folder = PathBuf::from(OsStr::from_bytes(b"/caf\xe9 #?%20"));
        let example = "/literal/%2F?#.jpg";
        let query = parse_query(&json!({"folder": crate::file_uri(&folder), "example": example})).unwrap();
        assert_eq!(query.folder, Some(folder));
        assert_eq!(query.example, Some(example.into()));
        assert_eq!(local_path("file:///"), Some("/".into()));
        for invalid in [
            "/a\0b",
            "https://host/p",
            "file://host/p",
            "file:relative",
            "file:///a?b",
            "file:///a#b",
            "file:///%",
            "file:///%f",
            "file:///%XY",
            "file:///%00",
            "file:///%2f",
        ] {
            assert!(parse_query(&json!({ "text": "cat", "folder": invalid })).is_err(), "{invalid}");
        }
    }

    #[test]
    fn omitted_arguments_are_validated_like_an_empty_object() {
        let mut server = Server::new(Fake::default());
        let message = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": TOOL, "_meta": meta() } });
        let reply = send(&mut server, &message);
        assert_eq!(reply["result"]["isError"], true);
        assert_eq!(reply["result"], call(&mut server, &json!({})));
        assert_eq!(server.searcher.queries, []);
        assert_eq!(tool()["inputSchema"]["anyOf"][0]["required"], json!(["text"]));
        assert_eq!(tool()["inputSchema"]["anyOf"][1]["required"], json!(["example"]));
    }

    #[test]
    fn reports_bad_arguments_to_the_agent() {
        let mut server = Server::new(Fake::default());
        for arguments in [
            json!({}),
            json!({ "text": "  " }),
            json!({ "example": "relative.jpg" }),
            json!({ "text": "cat", "n": 0 }),
            json!({ "text": "cat", "n": 101 }),
            json!({ "text": "cat", "n": 2.5 }),
            json!({ "text": "cat", "limit": 3 }),
            json!(["cat"]),
        ] {
            let result = call(&mut server, &arguments);
            assert_eq!(result["isError"], true, "{arguments}");
            assert!(result["content"][0]["text"].as_str().is_some_and(|t| !t.is_empty()));
        }
        assert_eq!(server.searcher.queries, []);
    }

    #[test]
    fn reports_search_failures_to_the_agent() {
        let mut server = Server::new(Fake { fail: true, ..Fake::default() });
        let result = call(&mut server, &json!({ "example": "/p/cat.png" }));
        assert_eq!(result["isError"], true);
        assert_eq!(result["content"][0]["text"], "no pictures are indexed yet");
    }

    #[test]
    fn answers_protocol_errors() {
        let mut server = Server::new(Fake::default());
        let unknown_tool = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "delete_pictures", "_meta": meta() } });
        assert_eq!(send(&mut server, &unknown_tool)["error"]["code"], INVALID_PARAMS);
        let unknown_method =
            json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/list", "params": { "_meta": meta() } });
        assert_eq!(send(&mut server, &unknown_method)["error"]["code"], METHOD_NOT_FOUND);
        let cursor =
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": { "cursor": "x", "_meta": meta() } });
        assert_eq!(send(&mut server, &cursor)["error"]["code"], INVALID_PARAMS);

        let parse: Value = serde_json::from_str(&server.handle(b"{not json").unwrap()).unwrap();
        assert_eq!(parse["error"]["code"], PARSE_ERROR);
        assert_eq!(parse["id"], Value::Null);
        let batch = send(&mut server, &json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }]));
        assert_eq!(batch["error"]["code"], INVALID_REQUEST);
        let old = send(&mut server, &json!({ "jsonrpc": "1.0", "id": 4, "method": "ping" }));
        assert_eq!((old["id"].as_u64(), old["error"]["code"].as_i64()), (Some(4), Some(INVALID_REQUEST)));
    }

    #[test]
    fn stays_silent_for_notifications_and_replies() {
        let mut server = Server::new(Fake::default());
        assert_eq!(
            server.handle(br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#),
            None
        );
        assert_eq!(server.handle(br#"{"jsonrpc":"2.0","id":9,"result":{}}"#), None);
    }

    #[test]
    fn serves_lines_until_the_input_ends() {
        let mut server = Server::new(Fake::default());
        let input = format!(
            "{}\n\n{}\n{}\n",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": { "_meta": meta() } }),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": { "name": TOOL, "arguments": { "text": "cat" }, "_meta": meta() } }),
        );
        let replies = serve(&mut server, std::io::Cursor::new(input));
        assert_eq!(replies.len(), 2);
        assert_eq!((replies[0]["id"].as_u64(), replies[1]["id"].as_u64()), (Some(1), Some(2)));
        assert_eq!(replies[1]["result"]["structuredContent"]["results"][1]["path"], "/p/cat.png");
    }

    fn serve(server: &mut Server<Fake>, input: impl BufRead + Send + 'static) -> Vec<Value> {
        let mut output = Vec::new();
        server.serve(move || input, &mut output).unwrap();
        String::from_utf8(output).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    #[test]
    fn a_stray_byte_does_not_end_the_session() {
        let mut server = Server::new(Fake::default());
        let input = b"\xff\n{\"jsonrpc\":\"2.0\",\"id\":\"caf\xe9\",\"method\":\"ping\"}\n\
            {\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n";
        let replies = serve(&mut server, &input[..]);
        for reply in &replies[..2] {
            assert_eq!(reply["error"]["code"], PARSE_ERROR);
            assert_eq!(reply["id"], Value::Null);
        }
        assert_eq!(replies[2]["id"], 3);
        assert!(replies[2]["result"].is_object());
    }

    #[test]
    fn malformed_bytes_cannot_turn_into_another_example_path() {
        let mut server = Server::new(Fake::default());
        let valid = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": TOOL, "arguments": { "example": "/caf�.jpg" }, "_meta": meta() } });
        let mut input = valid.to_string().into_bytes();
        let offset = input.iter().position(|b| !b.is_ascii()).unwrap();
        input.splice(offset..offset + '�'.len_utf8(), [0xe9]);
        let replies = serve(&mut server, std::io::Cursor::new(input));
        assert_eq!(replies[0]["error"]["code"], PARSE_ERROR);
        assert_eq!(server.searcher.queries, []);
        assert_eq!(send(&mut server, &valid)["result"]["isError"], false);
        assert_eq!(server.searcher.queries[0].example, Some("/caf�.jpg".into()));
    }

    #[test]
    fn puts_the_model_away_once_per_silence() {
        let mut server = Server { unload_after: Duration::from_millis(1), ..Server::new(Fake::default()) };
        let (reader, mut writer) = std::io::pipe().unwrap();
        std::thread::spawn(move || {
            for id in 0..2 {
                std::thread::sleep(Duration::from_millis(100));
                writeln!(writer, r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#).unwrap();
            }
        });
        assert_eq!(serve(&mut server, std::io::BufReader::new(reader)).len(), 2);
        assert!((2..=3).contains(&server.searcher.rests), "{} rests", server.searcher.rests);
    }
}
