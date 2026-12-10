//! Reusable MCP child-process harness.
//!
//! The acceptance and integration tests drive a real `kg-mcp` binary over
//! stdio. Requests have an explicit timeout so a hung child fails the test
//! instead of blocking the suite, and `Drop` always terminates the child.

#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

/// Default upper bound for one request/response round trip.
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Extra spawn configuration for `kg-mcp` test processes.
#[derive(Debug, Default)]
pub struct SpawnOptions {
    /// HOME/USERPROFILE for the child; defaults to the child cwd.
    pub home: Option<PathBuf>,
    /// Environment variables to set after the harness defaults.
    pub envs: Vec<(String, String)>,
    /// CLI arguments (for example `--graph <name>`).
    pub args: Vec<String>,
}

impl SpawnOptions {
    pub fn with_graph(graph: &str) -> Self {
        Self {
            args: vec!["--graph".to_owned(), graph.to_owned()],
            ..Self::default()
        }
    }

    pub fn with_env(key: &str, value: &str) -> Self {
        Self {
            envs: vec![(key.to_owned(), value.to_owned())],
            ..Self::default()
        }
    }
}

pub struct McpClient {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    next_id: u64,
    request_timeout: Duration,
    init_response: Option<Value>,
}

impl McpClient {
    /// Spawn `kg-mcp` in an isolated working directory and run the MCP
    /// initialize handshake.
    pub fn spawn(cwd: &Path) -> Self {
        Self::spawn_with_timeout(cwd, DEFAULT_REQUEST_TIMEOUT)
    }

    pub fn spawn_with_timeout(cwd: &Path, request_timeout: Duration) -> Self {
        Self::spawn_with_env(cwd, request_timeout, &[])
    }

    pub fn spawn_with_env(cwd: &Path, request_timeout: Duration, envs: &[(&str, &str)]) -> Self {
        Self::spawn_with_options(
            cwd,
            request_timeout,
            &SpawnOptions {
                envs: envs
                    .iter()
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect(),
                ..SpawnOptions::default()
            },
        )
    }

    /// Spawn with full control over HOME, environment and CLI args. The
    /// inherited `KG_DEFAULT_GRAPH` is always removed first so a developer
    /// shell cannot leak a default into unrelated tests; `envs` may set it
    /// explicitly. `home` defaults to `cwd` (the historical behavior).
    pub fn spawn_with_options(
        cwd: &Path,
        request_timeout: Duration,
        options: &SpawnOptions,
    ) -> Self {
        let exe = std::env!("CARGO_BIN_EXE_kg-mcp");
        let home = options.home.clone().unwrap_or_else(|| cwd.to_path_buf());
        let mut command = Command::new(exe);
        command
            .current_dir(cwd)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env_remove("KG_DEFAULT_GRAPH")
            .args(&options.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (key, value) in &options.envs {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("failed to spawn kg-mcp");

        let stdin = child.stdin.take().expect("stdin not available");
        let stdout = child.stdout.take().expect("stdout not available");

        // Read stdout on a separate thread so the test can enforce a timeout on
        // each response instead of blocking forever.
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                match line {
                    Ok(line) => {
                        if tx.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        let mut client = Self {
            child,
            stdin,
            lines: rx,
            next_id: 1,
            request_timeout,
            init_response: None,
        };

        let init_response = client.send_request(
            "initialize",
            Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {
                    "name": "kg-acceptance-client",
                    "version": "1.0.0",
                }
            })),
        );

        assert!(
            init_response.get("result").is_some(),
            "initialize failed: {:?}",
            init_response
        );
        client.init_response = Some(init_response);

        client.send_notification("notifications/initialized", None);
        client
    }

    /// The full MCP `initialize` response, including `serverInfo.version` and
    /// the server `instructions` string.
    pub fn init_response(&self) -> &Value {
        self.init_response
            .as_ref()
            .expect("initialize response was recorded")
    }

    pub fn request_timeout(&self) -> Duration {
        self.request_timeout
    }

    /// Issue a JSON-RPC request and return the full response value.
    pub fn send_request(&mut self, method: &str, params: Option<Value>) -> Value {
        let id = self.next_id;
        self.next_id += 1;

        let mut req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
        });
        if let Some(p) = params {
            req["params"] = p;
        }

        self.write_msg(&req);
        self.read_msg(method)
    }

    /// Issue a JSON-RPC notification (no response expected).
    pub fn send_notification(&mut self, method: &str, params: Option<Value>) {
        let mut req = json!({
            "jsonrpc": "2.0",
            "method": method,
        });
        if let Some(p) = params {
            req["params"] = p;
        }
        self.write_msg(&req);
    }

    pub fn list_tools(&mut self) -> Value {
        self.send_request("tools/list", None)
    }

    pub fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let params = json!({
            "name": name,
            "arguments": arguments,
        });
        self.send_request("tools/call", Some(params))
    }

    /// Extract the human-readable text content from a tool call result.
    pub fn tool_text(response: &Value) -> String {
        response["result"]["content"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|c| c["text"].as_str())
            .unwrap_or("")
            .to_owned()
    }

    pub fn tool_is_error(response: &Value) -> bool {
        response["result"]["isError"].as_bool().unwrap_or(false)
    }

    pub fn structured_content(response: &Value) -> Option<&Value> {
        response["result"]
            .get("structuredContent")
            .or_else(|| response["result"].get("structured_content"))
    }

    /// Check if a tool call response contains an error (JSON-RPC error or isError).
    pub fn get_error_message(response: &Value) -> Option<String> {
        if let Some(err) = response.get("error") {
            return err["message"].as_str().map(|s| s.to_owned());
        }
        if Self::tool_is_error(response) {
            let text = Self::tool_text(response);
            if !text.is_empty() {
                return Some(text);
            }
            if let Some(sc) = Self::structured_content(response)
                && let Some(err) = sc.get("error").and_then(|v| v.as_str())
            {
                return Some(err.to_owned());
            }
        }
        None
    }

    fn write_msg(&mut self, msg: &Value) {
        let mut line = serde_json::to_string(msg).expect("json encode");
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .expect("write to kg-mcp stdin");
        self.stdin.flush().expect("flush kg-mcp stdin");
    }

    fn read_msg(&mut self, method: &str) -> Value {
        loop {
            let line = match self.lines.recv_timeout(self.request_timeout) {
                Ok(line) => line,
                Err(mpsc::RecvTimeoutError::Timeout) => panic!(
                    "timed out after {:?} waiting for kg-mcp response to {method}",
                    self.request_timeout
                ),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    panic!("kg-mcp closed stdout before responding to {method}")
                }
            };
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(msg) = serde_json::from_str::<Value>(line) else {
                continue;
            };

            // Answer server-initiated requests (for example ping) so the child
            // can continue and our actual response arrives next.
            if msg.get("method").is_some() && msg.get("id").is_some() {
                let id = msg["id"].clone();
                let pong = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {}
                });
                self.write_msg(&pong);
                continue;
            }
            return msg;
        }
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Create an isolated temp directory and a `kg-mcp` client rooted in it.
pub fn setup() -> (TempDir, McpClient) {
    let dir = TempDir::new().expect("temp dir");
    let cwd = dir.path().to_path_buf();
    let client = McpClient::spawn(&cwd);
    (dir, client)
}

pub fn setup_with_env(envs: &[(&str, &str)]) -> (TempDir, McpClient) {
    let dir = TempDir::new().expect("temp dir");
    let cwd = dir.path().to_path_buf();
    let client = McpClient::spawn_with_env(&cwd, DEFAULT_REQUEST_TIMEOUT, envs);
    (dir, client)
}

pub fn run_kg(client: &mut McpClient, script: &str) -> Value {
    client.call_tool("kg", json!({ "script": script, "response_mode": "legacy" }))
}

pub fn run_kg_with_graph(client: &mut McpClient, graph: &str, script: &str) -> Value {
    client.call_tool(
        "kg",
        json!({ "graph": graph, "script": script, "response_mode": "legacy" }),
    )
}

pub fn run_kg_text(client: &mut McpClient, script: &str) -> String {
    let resp = run_kg(client, script);
    McpClient::tool_text(&resp)
}

pub fn run_kg_text_with_graph(client: &mut McpClient, graph: &str, script: &str) -> String {
    let resp = run_kg_with_graph(client, graph, script);
    McpClient::tool_text(&resp)
}

/// Run the `kg` CLI binary inside `cwd` and return its stdout.
///
/// Sets `HOME` to `cwd` so the CLI resolves the same isolated workspace as the
/// MCP client, and fails the test when the command exits non-zero.
pub fn run_kg_cli(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new(std::env!("CARGO_BIN_EXE_kg"))
        .current_dir(cwd)
        .env("HOME", cwd)
        .args(args)
        .output()
        .expect("run kg cli");
    assert!(
        output.status.success(),
        "kg {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

/// Create a graph through the MCP `kg` tool and assert it succeeded.
pub fn create_graph(client: &mut McpClient, name: &str) {
    let response = run_kg(client, &format!("kg graph create {name}"));
    assert!(
        !McpClient::tool_is_error(&response),
        "graph create {name} failed: {}",
        McpClient::tool_text(&response)
    );
}

/// Path of the graph file the CLI and MCP resolve for an isolated workspace.
pub fn graph_path(cwd: &Path, name: &str) -> PathBuf {
    cwd.join(".kg").join("graphs").join(format!("{name}.kg"))
}
