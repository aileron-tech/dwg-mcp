# Drawing marketplace acceptance

This separate runner tests the exact uploaded ZIP, local CLI and declared hosted
tools. It does not change the plugin or install a background service. Rust
tests do not acquire a Python/network dependency. Python 3.11+ and the pinned
dependencies in requirements.txt are required.

Offline checks (only loopback HTTP fixtures and owned short-lived processes):

```sh
uv run --no-project --with-requirements tests/e2e/requirements.txt python -m unittest discover -s tests/e2e -v
uv run --no-project --with-requirements tests/e2e/requirements.txt python tests/e2e/marketplace.py --package /path/to/uploaded.zip --receipt /path/to/new-offline-receipt.json
```

Generate the two additional formats from the repository's existing invented
floor-plan fixture (pinned acadrust 0.4.0, MPL-2.0 provenance). No DWG is committed:

```sh
cargo run --release --example marketplace_fixtures -- /path/to/new-fixtures
```

The fixture directory includes SHA-256/provenance.json. Publish only these
synthetic files at an authorized public HTTPS fixture location before the live
run; supply that base URL. Missing DWG/DXF fixtures are a failed prerequisite,
not an SVG-only success for advertised DWG/DXF support.

An explicit live run requires the separately installed dwg2png executable and
two authorized accounts. The OAuth token file is private (mode 0600), containing
an array with one `{service: "cad", access_token: "..."}` entry. The second
private JSON file contains `secret`, an API key for another authorized account.
It is used only to create our public synthetic fixture in that account, then
the reviewer must be denied that known job. No private drawings are inspected.

```sh
uv run --no-project --with-requirements tests/e2e/requirements.txt python tests/e2e/marketplace.py --live --package /path/to/uploaded.zip --cli /path/to/dwg2png --fixtures-dir /path/to/new-fixtures --fixture-base-url https://example.test/authorized-fixtures --token-file /private/path/to/tokens.json --admin-key-file /private/path/to/second-account.json --agent-report /path/to/separate-agent-report.md --receipt /path/to/new-live-receipt.json
```

Run one project's live acceptance at a time after the gateway owner releases
the shared test slot. There are no automatic retries or concurrent tool calls.
The total deadline is 300 seconds (maximum 600); HTTP operations have 15-60
second total limits across SSE heartbeats, response bodies are capped at 8 MiB,
and subprocess output is capped at 1 MiB. Timeout/cancellation closes HTTP
connections, kills the owned POSIX process group and waits for its leader.
The local render uses a temporary output directory and checks unchanged input.
Hosted synthetic jobs remain in the account's normal seven-day cache: deletion
is not a declared hosted capability, and this runner does not invent cleanup.

`scenarios.json` maps every ZIP skill and live tools/list entry to actual cases.
Missing mappings, missing live prerequisites, an unexecuted mapped case or any
failed check return nonzero. A receipt records the ZIP SHA-256, skill inventory,
tool schemas and case results. Offline success is explicitly offline; it does
not count live checks as passed. Existing receipts cannot be overwritten.

Coverage includes legacy initialize, modern 2026-07-28 server/discover and
Mcp-Method metadata, all three tools, all get_result modes, exact native text,
image signatures, input/schema/auth/account boundaries, and real CLI rendering.
Timeout, abort and process cleanup are exercised against controlled local
fixtures: they prove the client harness bounds, not a production server restart
or remote worker cancellation. The gateway's separate E2E covers its admission
and worker lifecycle.

Skill routing contracts are inspected and their CLI/hosted workflows run.
This is not proof of an LLM following a skill or a native ChatGPT installation.
The optional agent report is hashed separately; its claims remain separate
from this protocol/CLI receipt. No model evaluation is fabricated or inferred
from an HTTP success. Credentials and raw HTTP bodies are never written to
receipts or stdout. Keep receipts outside the public repository.

## Observed tool naming

The captured live tools/list has three distinct jobs: parse_url, get_job and
get_result. Each name follows verb_noun; no complete tool name is a prefix of
another. The count meets the 3-15 range. This is a local assessment of the
recorded API, not a new Glama score or an API rename.
