//! Real HTTP/binary acceptance for the atomic, gateway-only upload route.
mod common;

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::{
    net::TcpListener,
    path::Path,
    process::{Child, Command},
    thread,
    time::Duration,
};

const TOKEN: &str = "synthetic-internal-token-for-atomic-upload-tests";
const ACCOUNT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect x="1" y="1" width="90" height="90" fill="none" stroke="black"/><text x="10" y="50">ATOMIC FIXTURE</text></svg>"##;
struct Server {
    child: Child,
    url: String,
    agent: ureq::Agent,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    fn start(root: &Path) -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap();
        drop(socket);
        let mut server = Self {
            child: Command::new(env!("CARGO_BIN_EXE_dwg-mcp"))
                .arg("--http")
                .env("DWG_MCP_HTTP_BIND", address.to_string())
                .env("DWG_MCP_HTTP_HOSTS", "127.0.0.1")
                .env("DWG_MCP_HTTP_TOKEN", TOKEN)
                .env("DWG_MCP_HTTP_TENANTS", "1")
                .env("DWG_MCP_CACHE_DIR", root)
                .spawn()
                .unwrap(),
            url: format!("http://{address}"),
            agent: ureq::Agent::config_builder()
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(85)))
                .build()
                .into(),
        };
        for _ in 0..100 {
            if server
                .agent
                .post(format!("{}/process?filename=probe.svg", server.url))
                .send_empty()
                .is_ok()
            {
                return server;
            }
            assert!(server.child.try_wait().unwrap().is_none());
            thread::sleep(Duration::from_millis(25));
        }
        panic!("atomic HTTP server did not start");
    }
    fn upload(&self, query: &str, body: &[u8]) -> (u16, Value) {
        let mut response = self
            .agent
            .post(format!("{}/process?{query}", self.url))
            .header("Authorization", &format!("Bearer {TOKEN}"))
            .header("X-Dwg-Account", ACCOUNT)
            .header("Content-Type", "application/octet-stream")
            .send(body)
            .unwrap();
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().unwrap();
        (
            status,
            serde_json::from_str(&text).unwrap_or(Value::String(text)),
        )
    }
}
fn no_operations(root: &Path) {
    let folder = root.join("atomic-operations");
    if folder.exists() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            if entry.path().is_dir() {
                assert_eq!(
                    std::fs::read_dir(entry.path()).unwrap().count(),
                    0,
                    "leftover operation files"
                );
            }
        }
    }
}

/* REQ-MCP-250: native DWG DXF and SVG uploads return inline previews only after all operation files are deleted */
#[test]
fn native_formats_finish_with_inline_preview_and_no_files() {
    let root = tempfile::tempdir().unwrap();
    let fixtures = tempfile::tempdir().unwrap();
    let server = Server::start(root.path());
    let drawing = common::fixtures::plan_document();
    let dwg = common::fixtures::write_dwg(&drawing, fixtures.path(), "native.dwg");
    let dxf = common::fixtures::write_dxf(&drawing, fixtures.path(), "native.dxf");
    let mut ids = std::collections::HashSet::new();
    for (name, data) in [
        ("native.svg", SVG.to_vec()),
        ("native.dwg", std::fs::read(dwg).unwrap()),
        ("native.dxf", std::fs::read(dxf).unwrap()),
        ("native.svg", SVG.to_vec()),
    ] {
        let (status, output) = server.upload(
            &format!("filename={name}&mode=page_image&page=0&size=512&tiles=false"),
            &data,
        );
        assert_eq!(status, 200, "{output}");
        assert_eq!(output["retention"], "deleted");
        assert_eq!(output["file"]["name"], name);
        assert_eq!(output["file"]["bytes"], data.len());
        assert_eq!(
            output["file"]["sha256"],
            dwg_mcp::store::sha256_bytes(&data)
        );
        let id = output["operation_id"].as_str().unwrap();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        assert!(ids.insert(id.to_owned()));
        assert_eq!(output["artifacts"][0]["mime_type"], "image/png");
        assert!(!output["artifacts"][0]["data_base64"]
            .as_str()
            .unwrap()
            .is_empty());
        let image = STANDARD
            .decode(output["artifacts"][0]["data_base64"].as_str().unwrap())
            .unwrap();
        assert!(image.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(output["result"]["image"].get("path").is_none());
        for account in [ACCOUNT, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"] {
            let mut denied = server.agent.post(format!("{}/mcp", server.url))
                .header("Authorization", &format!("Bearer {TOKEN}"))
                .header("X-Dwg-Account", account)
                .header("Accept", "application/json, text/event-stream")
                .header("Content-Type", "application/json")
                .header("MCP-Protocol-Version", "2025-03-26")
                .send(serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_job","arguments":{"job_id":id}}}).to_string()).unwrap();
            let response: Value =
                serde_json::from_str(&denied.body_mut().read_to_string().unwrap()).unwrap();
            assert_eq!(response["result"]["isError"], true);
            assert!(response["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("not_found:"));
        }
        assert!(!output
            .to_string()
            .contains(&root.path().display().to_string()));
        no_operations(root.path());
    }
}

/* REQ-MCP-251: authentication and owner identity are required before reading an upload body */
#[test]
fn process_rejects_missing_auth_and_invalid_owner() {
    let root = tempfile::tempdir().unwrap();
    let server = Server::start(root.path());
    for (token, account, expected) in [
        ("wrong", ACCOUNT, 401),
        (TOKEN, "../escape", 400),
        (TOKEN, "", 400),
    ] {
        let response = server
            .agent
            .post(format!("{}/process?filename=plan.svg", server.url))
            .header("Authorization", &format!("Bearer {token}"))
            .header("X-Dwg-Account", account)
            .header("Content-Type", "application/octet-stream")
            .send(SVG)
            .unwrap();
        assert_eq!(response.status(), expected);
        no_operations(root.path());
    }
}

/* REQ-MCP-252: invalid drawings and invalid result selection delete original and staging files before returning errors */
#[test]
fn process_errors_leave_no_operation_files() {
    let root = tempfile::tempdir().unwrap();
    let server = Server::start(root.path());
    for (query, data) in [
        ("filename=invalid.svg", b"not a drawing".as_slice()),
        ("filename=plan.svg&mode=page_image&page=99&size=512", SVG),
        ("filename=../plan.svg", SVG),
    ] {
        let (status, output) = server.upload(query, data);
        assert!((400..500).contains(&status), "{status}: {output}");
        no_operations(root.path());
    }
    assert_eq!(
        server
            .upload("filename=recovery.svg&mode=labels&size=512", SVG)
            .0,
        200
    );
    no_operations(root.path());
}

/* REQ-MCP-255: crash cleanup removes only expired owned operation subtrees and preserves unrelated legacy files */
#[test]
fn startup_janitor_deletes_abandoned_operations_only() {
    let root = tempfile::tempdir().unwrap();
    let operation = root
        .path()
        .join("atomic-operations")
        .join(ACCOUNT)
        .join("operation_11111111-1111-4111-8111-111111111111");
    std::fs::create_dir_all(operation.join("cache/results/staging")).unwrap();
    std::fs::write(operation.join("lease.json"), br#"{"deadline":0}"#).unwrap();
    std::fs::write(operation.join("original.dwg"), b"synthetic abandoned bytes").unwrap();
    let untouched = root.path().join(ACCOUNT).join("jobs/legacy.json");
    std::fs::create_dir_all(untouched.parent().unwrap()).unwrap();
    std::fs::write(&untouched, b"unrelated legacy sentinel").unwrap();
    let _server = Server::start(root.path());
    for _ in 0..100 {
        if !operation.exists() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!operation.exists());
    assert_eq!(
        std::fs::read(untouched).unwrap(),
        b"unrelated legacy sentinel"
    );
}

/* REQ-MCP-256: oversized and concurrent partial bodies are rejected before creating operation files */
#[test]
fn request_admission_is_bounded_and_recovers_after_disconnect() {
    use std::io::{Read, Write};
    let root = tempfile::tempdir().unwrap();
    let server = Server::start(root.path());
    let address = server.url.strip_prefix("http://").unwrap();
    let mut first = std::net::TcpStream::connect(address).unwrap();
    first.write_all(format!("POST /process?filename=partial.svg HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {TOKEN}\r\nX-Dwg-Account: {ACCOUNT}\r\nContent-Type: application/octet-stream\r\nContent-Length: 100\r\n\r\nx").as_bytes()).unwrap();
    thread::sleep(Duration::from_millis(50));
    let started = std::time::Instant::now();
    assert_eq!(server.upload("filename=second.svg", SVG).0, 503);
    assert!(started.elapsed() < Duration::from_secs(2));
    drop(first);
    thread::sleep(Duration::from_millis(100));
    let mut large = std::net::TcpStream::connect(address).unwrap();
    large
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    large.write_all(format!("POST /process?filename=large.svg HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {TOKEN}\r\nX-Dwg-Account: {ACCOUNT}\r\nContent-Type: application/octet-stream\r\nContent-Length: 10485761\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
    let mut reply = [0; 1024];
    let count = large.read(&mut reply).unwrap();
    assert!(String::from_utf8_lossy(&reply[..count]).starts_with("HTTP/1.1 413"));
    assert_eq!(server.upload("filename=recovered.svg&size=512", SVG).0, 200);
    no_operations(root.path());
}

/* REQ-MCP-257: atomic SVG and metadata selections are inline and contain no expired server file path */
#[test]
fn atomic_selections_are_self_contained() {
    let root = tempfile::tempdir().unwrap();
    let server = Server::start(root.path());
    for mode in ["summary", "index", "labels", "page_svg", "tile_image"] {
        let size = if mode == "tile_image" {
            assert_eq!(
                server
                    .upload(
                        "filename=plan.svg&mode=tile_image&size=512&page=0&row=0&col=0",
                        SVG
                    )
                    .0,
                400
            );
            2000
        } else {
            512
        };
        let (status, output) = server.upload(
            &format!("filename=plan.svg&mode={mode}&size={size}&page=0&row=0&col=0"),
            SVG,
        );
        assert_eq!(status, 200, "{output}");
        assert_eq!(output["result"]["mode"], mode);
        if mode == "labels" {
            assert!(output["result"]["labels"]
                .as_array()
                .unwrap()
                .iter()
                .any(|label| label["text"] == "ATOMIC FIXTURE"));
        }
        if mode == "index" {
            assert!(output["result"]["index"]["entity_count"].as_u64().unwrap() > 0);
        }
        assert!(!output
            .to_string()
            .contains(&root.path().display().to_string()));
        if mode == "page_svg" {
            assert_eq!(output["artifacts"][0]["mime_type"], "image/svg+xml");
        }
        no_operations(root.path());
    }
}
