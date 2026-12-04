//! HTTP entrypoint checks against the real MCP router and service.

mod common;

use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dwg_mcp::contract::ParseFileInput;
use dwg_mcp::service::{Now, Service};
use serde_json::{json, Value};

const TOKEN: &str = "test-token-with-at-least-thirty-two-characters";

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

/* REQ-MCP-212: remote MCP requires authentication and does not expose local tools */
#[test]
fn http_authenticates_and_exposes_only_remote_tools() {
    let cache = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let _server = Server(
        Command::new(env!("CARGO_BIN_EXE_dwg-mcp"))
            .arg("--http")
            .env("DWG_MCP_HTTP_BIND", address.to_string())
            .env("DWG_MCP_HTTP_HOSTS", "127.0.0.1")
            .env("DWG_MCP_HTTP_TOKEN", TOKEN)
            .env_remove("DWG_MCP_HTTP_TENANTS")
            .env("DWG_MCP_CACHE_DIR", cache.path())
            .spawn()
            .unwrap(),
    );
    let url = format!("http://{address}/mcp");
    let initialize = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1"}
    }});
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let request = |token: Option<&str>, value: &Value| {
        let mut req = agent
            .post(&url)
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-03-26");
        if let Some(token) = token {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        req.header("Content-Type", "application/json")
            .send(value.to_string())
    };
    let unauthorized = (0..60)
        .find_map(|_| {
            let response = request(None, &initialize).ok();
            if response.is_none() {
                thread::sleep(Duration::from_millis(25));
            }
            response
        })
        .expect("HTTP server did not start");
    assert_eq!(unauthorized.status(), 401);
    assert_eq!(request(Some("wrong"), &initialize).unwrap().status(), 401);
    assert_eq!(request(Some(TOKEN), &initialize).unwrap().status(), 200);

    let list = json!({"jsonrpc":"2.0","id":2,"method":"tools/list"});
    let mut response = request(Some(TOKEN), &list).unwrap();
    let tools: Value =
        serde_json::from_str(&response.body_mut().read_to_string().unwrap()).unwrap();
    let mut names: Vec<_> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["get_job", "get_result", "parse_url"]);

    let tool_call = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
        "name":"parse_url","arguments":{"url":"https://127.0.0.1/example.dwg"}
    }});
    let mut response = request(Some(TOKEN), &tool_call).unwrap();
    let result = response.body_mut().read_to_string().unwrap();
    assert!(result.contains("download_failed"), "{result}");
    assert!(result.contains("download_failed: atomic processing failed"), "{result}");
    assert!(!result.contains("https://127.0.0.1"), "safe worker error must omit the source URL: {result}");
}

const ACCOUNT_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ACCOUNT_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

struct TenantServer {
    _process: Server,
    url: String,
    agent: ureq::Agent,
}

impl TenantServer {
    fn start(cache: &Path) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let server = Self {
            _process: Server(
                Command::new(env!("CARGO_BIN_EXE_dwg-mcp"))
                    .arg("--http")
                    .env("DWG_MCP_HTTP_BIND", address.to_string())
                    .env("DWG_MCP_HTTP_HOSTS", "127.0.0.1")
                    .env("DWG_MCP_HTTP_TOKEN", TOKEN)
                    .env("DWG_MCP_HTTP_TENANTS", "1")
                    .env("DWG_MCP_CACHE_DIR", cache)
                    .spawn()
                    .unwrap(),
            ),
            url: format!("http://{address}/mcp"),
            agent: ureq::Agent::config_builder()
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(5)))
                .build()
                .into(),
        };
        let response = (0..100)
            .find_map(|_| {
                let response = server.request(None, &[], &json!({})).ok();
                if response.is_none() {
                    thread::sleep(Duration::from_millis(25));
                }
                response
            })
            .expect("tenant HTTP server did not start");
        assert_eq!(response.status(), 401);
        server
    }

    fn request(
        &self,
        authorization: Option<&str>,
        headers: &[(&str, &str)],
        body: &Value,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let mut request = self
            .agent
            .post(&self.url)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .header("MCP-Protocol-Version", "2025-03-26");
        if let Some(value) = authorization {
            request = request.header("Authorization", value);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.send(body.to_string())
    }

    fn rpc(&self, account: &str, body: Value) -> Value {
        let mut response = self
            .request(
                Some(&format!("Bearer {TOKEN}")),
                &[("X-Dwg-Account", account)],
                &body,
            )
            .unwrap();
        assert_eq!(response.status(), 200);
        serde_json::from_str(&response.body_mut().read_to_string().unwrap()).unwrap()
    }

    fn call(&self, account: &str, tool: &str, arguments: Value) -> Value {
        self.rpc(
            account,
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":tool,"arguments":arguments}}),
        )
    }
}

/* REQ-MCP-025: tenant identity is accepted only after gateway bearer authentication */
#[test]
fn tenant_identity_requires_gateway_authentication() {
    let cache = tempfile::tempdir().unwrap();
    let server = TenantServer::start(cache.path());
    let body = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    for authorization in [None, Some("Bearer wrong"), Some(TOKEN), Some("Basic wrong")] {
        let response = server
            .request(
                authorization,
                &[("X-Dwg-Account", ACCOUNT_A), ("X-Api-Key", TOKEN)],
                &body,
            )
            .unwrap();
        assert_eq!(response.status(), 401);
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
    }
    assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0);

    let bearer = format!("Bearer {TOKEN}");
    for account in [
        None,
        Some(""),
        Some("../escape"),
        Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
        Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaag"),
    ] {
        let headers = account
            .map(|id| vec![("X-Dwg-Account", id)])
            .unwrap_or_default();
        assert_eq!(
            server
                .request(Some(&bearer), &headers, &body)
                .unwrap()
                .status(),
            400
        );
    }
    assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0);
    assert!(server.rpc(ACCOUNT_A, body)["result"]["tools"].is_array());
}

/* REQ-MCP-026: one tenant cannot read another tenant's persisted drawing job or result */
#[test]
fn tenant_job_and_result_reads_are_isolated() {
    let cache = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let drawing = common::fixtures::write_dwg(
        &common::fixtures::plan_document(),
        files.path(),
        "private-plan.dwg",
    );
    let service = Service::new(cache.path().join(ACCOUNT_A), common::load_test_font()).unwrap();
    let instant = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let parsed = service
        .parse_file(
            ParseFileInput {
                path: drawing.display().to_string(),
                size: Some(512),
                tiles: Some(false),
            },
            Now {
                unix: instant.as_secs(),
                nanos: instant.as_nanos(),
            },
        )
        .unwrap();
    let job_id = parsed.job.job_id;
    let server = TenantServer::start(cache.path());

    let job = server.call(ACCOUNT_A, "get_job", json!({"job_id":job_id}));
    assert_eq!(job["result"]["structuredContent"]["job_id"], job_id);
    let labels = server.call(
        ACCOUNT_A,
        "get_result",
        json!({"job_id":job_id,"mode":"labels"}),
    );
    assert!(!labels["result"]["structuredContent"]["labels"]
        .as_array()
        .unwrap()
        .is_empty());
    let preview = server.call(
        ACCOUNT_A,
        "get_result",
        json!({"job_id":job_id,"mode":"page_image","page":0}),
    );
    assert!(preview["result"]["content"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["type"] == "image" && item["mimeType"] == "image/png"));

    for (tool, arguments) in [
        ("get_job", json!({"job_id":job_id})),
        ("get_result", json!({"job_id":job_id,"mode":"labels"})),
        (
            "get_result",
            json!({"job_id":job_id,"mode":"page_image","page":0}),
        ),
    ] {
        let reply = server.call(ACCOUNT_B, tool, arguments);
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        let content = reply["result"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "text");
        assert!(content[0]["text"]
            .as_str()
            .unwrap()
            .starts_with("not_found:"));
        assert!(reply["result"]["structuredContent"].is_null());
    }
    let again = server.call(ACCOUNT_A, "get_job", json!({"job_id":job_id}));
    assert_eq!(again["result"]["structuredContent"]["job_id"], job_id);
}

/* REQ-MCP-027: tenant mode preserves the remote tool surface and public HTTPS restriction */
#[test]
fn tenant_mode_preserves_remote_tool_and_download_boundaries() {
    let cache = tempfile::tempdir().unwrap();
    let server = TenantServer::start(cache.path());
    let initialized = server.rpc(ACCOUNT_A, json!({"jsonrpc":"2.0","id":1,"method":"initialize",
        "params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}));
    assert!(initialized["result"]["serverInfo"].is_object());
    let list = server.rpc(
        ACCOUNT_A,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    );
    let mut names: Vec<_> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["get_job", "get_result", "parse_url"]);
    for tool in list["result"]["tools"].as_array().unwrap() {
        let metadata = tool.to_string();
        for unavailable in ["parse_file", "list_jobs", "reset_url_cache", "reset_file_cache"] {
            assert!(!metadata.contains(unavailable), "undeclared tool in hosted metadata: {metadata}");
        }
        let properties = &tool["inputSchema"]["properties"];
        match tool["name"].as_str().unwrap() {
            "parse_url" => {
                assert!(properties["url"]["description"].as_str().unwrap().contains("public HTTPS"));
                assert_eq!(properties["size"]["minimum"].as_f64(), Some(512.0));
                assert_eq!(properties["size"]["maximum"].as_f64(), Some(12000.0));
            }
            "get_result" => {
                assert_eq!(properties["limit"]["minimum"].as_f64(), Some(1.0));
                assert_eq!(properties["limit"]["maximum"].as_f64(), Some(500.0));
            }
            _ => {}
        }
    }
    for name in [
        "parse_file",
        "list_jobs",
        "delete_job",
        "reset_file_cache",
        "reset_url_cache",
    ] {
        let reply = server.call(ACCOUNT_A, name, json!({}));
        assert!(reply["error"].is_object(), "{reply}");
    }
    for url in [
        "http://127.0.0.1/private.dwg",
        "https://127.0.0.1/private.dwg",
        "https://[::1]/private.dwg",
        "https://169.254.169.254/private.dwg",
        "https://example.com:8443/private.dwg",
    ] {
        let reply = server.call(ACCOUNT_A, "parse_url", json!({"url":url}));
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert!(
            reply["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("download_failed:"),
            "{reply}"
        );
    }
}
