//! Hosted directory artifacts keep the existing plugin identity and never contain keys.
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};

fn document(path: &str) -> Value {
    serde_json::from_slice(&fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap())
        .unwrap()
}

/* REQ-MCP-028: hosted packages preserve the Claude identity and use the preserved OpenAI identity with accurate DWG, DXF and SVG naming, setup and CLI skills, reviewer cases and public-client OAuth while preserving Claude API-key authentication */
#[test]
fn hosted_manifests_declare_authentication() {
    let claude = document("plugins/dwg-apify/.claude-plugin/plugin.json");
    let codex = document("plugins/dwg-openai/.codex-plugin/plugin.json");
    assert_eq!(claude["name"], "dwg-apify");
    assert_eq!(codex["name"], "aileron-cad");
    assert_eq!(claude["displayName"], "DWG, DXF & SVG Parser");
    assert!(claude["description"].as_str().unwrap().starts_with("Read DWG, DXF and SVG"));
    assert!(!claude["description"].as_str().unwrap().contains("Aileron CAD"));
    let readme = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/dwg-apify/README.md"),
    )
    .unwrap();
    assert!(readme.starts_with("# DWG, DXF & SVG Parser\n"));
    assert!(!readme.contains("Aileron CAD"));
    assert_eq!(codex["interface"]["displayName"], "DWG, DXF & SVG Parser");
    let capabilities = codex["interface"]["capabilities"]
        .as_array()
        .expect("capabilities list");
    assert!(!capabilities.is_empty());
    assert!(capabilities.iter().all(Value::is_string));
    assert_eq!(codex["version"], "0.1.5");
    assert_eq!(claude["version"], "0.1.4");
    assert_eq!(claude["userConfig"]["api_key"]["required"], true);
    assert_eq!(claude["userConfig"]["api_key"]["sensitive"], true);
    assert_eq!(codex["requires_local_executor"], false);
    assert_eq!(codex["skills"], "./skills/");
    let extension = &codex["extensions"]["com.openai"];
    assert_eq!(
        extension["onboardingSkill"],
        "./skills/drawing-setup/SKILL.md"
    );
    assert_eq!(
        extension["review"]["test_cases"]["positive"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    assert_eq!(
        extension["review"]["test_cases"]["negative"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let mcp = document("plugins/dwg-openai/.mcp.json");
    assert!(mcp.get("$schema").is_none());
    let server = &mcp["mcpServers"]["dwg-apify"];
    assert_eq!(server["url"], "https://cad.aileron-tech.com/mcp");
    assert_eq!(
        server["extensions"]["com.openai"]["auth"],
        json!({
            "type": "oauth",
            "client": {"mode": "provided", "clientId": "aileron-openai-cad", "tokenEndpointAuthMethod": "none"},
            "authorizationServerBase": "https://platform.aileron-tech.com",
            "authorizationUrl": "https://platform.aileron-tech.com/oauth2/auth",
            "tokenUrl": "https://platform.aileron-tech.com/oauth2/token",
            "resource": "https://cad.aileron-tech.com/mcp",
            "baseScopes": ["cad:mcp", "offline_access"]
        })
    );
    assert!(server.get("headers").is_none());
    assert!(server.get("command").is_none());
    assert!(codex.get("userConfig").is_none());
    let mut files: Vec<_> =
        fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/dwg-apify"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
    files.sort();
    assert_eq!(files, [".claude-plugin", ".mcp.json", "README.md"]);
}

/* REQ-MCP-029: the reproducible OpenAI ZIP contains only declared hosted and optional CLI skill files and preserves the hosted authentication declaration */
#[test]
fn hosted_archive_is_reproducible_and_scoped() {
    let temporary = tempfile::tempdir().unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let build = || {
        let result = Command::new("python3")
            .arg(repo.join("scripts/build_openai_plugin.py"))
            .arg("--out")
            .arg(temporary.path())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let path = String::from_utf8(result.stdout).unwrap();
        path.trim().to_owned()
    };
    let archive = build();
    let first = fs::read(&archive).unwrap();
    assert_eq!(first, fs::read(build()).unwrap());
    let checked = Command::new("python3").args(["-c", r#"
import json,sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as archive:
    assert set(archive.namelist()) == {'.codex-plugin/plugin.json','.mcp.json','README.md','LICENSE','assets/icon.png','skills/drawing-setup/SKILL.md','skills/drawing-cli/SKILL.md','skills/drawing-hosted/SKILL.md'}
    manifest=json.loads(archive.read('.codex-plugin/plugin.json'))
    assert manifest['mcpServers']=='./.mcp.json'
    assert b'dwg2png' in archive.read('skills/drawing-cli/SKILL.md')
    assert b'parse_url' in archive.read('skills/drawing-hosted/SKILL.md')
    assert b'local' in archive.read('skills/drawing-setup/SKILL.md')
    review=manifest['extensions']['com.openai']['review']['test_cases']
    assert len(review['positive'])==5 and len(review['negative'])==3
    for case in review['positive']:
        assert all(isinstance(case[key],str) and case[key] for key in ['description','prompt','tools_triggered','expected_behavior'])
    mcp=json.loads(archive.read('.mcp.json'))
    assert '$schema' not in mcp
    server=mcp['mcpServers']['dwg-apify']
    auth=server['extensions']['com.openai']['auth']
    assert auth['type']=='oauth'
    assert auth['client']=={'mode':'provided','clientId':'aileron-openai-cad','tokenEndpointAuthMethod':'none'}
    assert 'clientSecret' not in auth and 'headerName' not in auth
    assert 'headers' not in server
"#, &archive]).output().unwrap();
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
}
