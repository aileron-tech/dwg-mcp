# Log

## 2026-11-24 - First version: eight tools over stdio

**Goal:** An MCP server for DWG ingestion, as its own crate and program, so it
can be listed in MCP registries and installed apart from the renderer.

**Decisions:**
- Tool names fixed by the owner: `parse_file`, `parse_url`, `get_result`,
  `get_job`, `list_jobs`, `delete_job`, `reset_file_cache`, `reset_url_cache`.
- Downloads and results are cached for 7 days; a cache hit reports
  `cost_units` 0.1 against 1 for a parse. The server reports units and does not
  charge.
- Shape follows the CADLens MCP server: stdio, parse returns a summary and a
  job id, `get_result` reads parts by `mode`.
- Tool definitions follow Glama's Tool Definition Quality Score: a title, a
  description with when to use the tool and which sibling to use instead,
  described parameters, an output schema and all four behaviour hints.
- A damaged drawing is a failed job (`parse_failed`, cost 0). The renderer's
  failsafe mode would otherwise return an empty placeholder page as a success.
- A separate crate that depends on `dwg2png` by pinned commit;
  `dwg2png --mcp` hands over to this binary.

**Verification:** PASS on macOS x64, Rust 1.95.
- `cargo test --release`: 139 end-to-end tests through the `rmcp` client
  against the built binary, 9 unit tests.
- Breaking the cache lifetime (5 days) and the cache price (0.2) on purpose
  made the cache tests fail; the constants were restored.
- `cargo clippy --release --all-targets -- -D warnings`: clean.
- Docker: the image builds (95 MB); a JSON-RPC session over `docker run -i`
  completed the handshake, listed the eight tools, parsed a mounted drawing,
  and a second container on the same cache volume answered from the cache.

**Not verified:** Windows and Linux native builds (the CI and release
workflows have not run yet); scoring by Glama itself; `parse_url` against a
real https host (the tests use a local http server).

## 2026-11-24 - Agent instructions

Added `AGENTS.md` (with `CLAUDE.md` as a symlink to it): how an agent uses the
eight tools (default workflow, paging, tiles, cache and cost, what to do on
each error code) and how to work on this repository. The limits it states were
checked against the constants in `src/contract.rs` and `src/fetch.rs`.

## 2026-11-24 - Binary releases and installers

**Goal:** Install `dwg-mcp` without a Rust toolchain: a shell one-liner,
Homebrew, and PowerShell on Windows.

**Changes:**
- `.github/workflows/release.yml`: builds five targets on a `v*` tag (macOS
  arm64 and x64, Linux x64 and arm64, Windows x64) and attaches each archive
  with its `.sha256`. Both macOS targets build on `macos-latest`.
- `scripts/install.sh` and `scripts/install.ps1`: download the archive of the
  latest release (or `DWG_MCP_TAG`), check its SHA-256, install to
  `DWG_MCP_INSTALL_DIR`. They follow the layout of the `ccbox` installer.
- Homebrew formula in the `aileron-tech/homebrew-dwg-mcp` tap, pointing at the
  release archives.

## 2026-11-24 - 0.1.1: static Linux binaries

**Problem:** The Linux archives of v0.1.0 were linked against the build
runner's glibc (2.43). Installed with the one-liner in `debian:bookworm-slim`,
`ubuntu:22.04` and `ubuntu:24.04` containers, the binary failed to start:
`version GLIBC_2.43 not found`.

**Change:** The two Linux targets are now `x86_64-unknown-linux-musl` and
`aarch64-unknown-linux-musl`: static binaries with no glibc dependency.
`scripts/install.sh` downloads those. No change to the server itself.

**Verification of 0.1.1 (installers run against the published release):**
- Release workflow: all five targets built and attached with checksums.
- `scripts/install.sh` one-liner: installs and runs on macOS x64; in
  `debian:bookworm-slim`, `ubuntu:22.04` and `ubuntu:24.04` containers the
  installed binary also parsed a drawing over MCP stdio.
- `scripts/install.ps1` run under PowerShell 7 on macOS: downloads the Windows
  archive, verifies the checksum and extracts `dwg-mcp.exe`.
- Homebrew: `brew tap aileron-tech/dwg-mcp && brew install dwg-mcp` installs
  0.1.1 on macOS x64; `brew test` and `brew audit --strict` pass. Homebrew 7
  required `brew trust` for the tap first.

**Not verified:** running `dwg-mcp.exe` on Windows and the PATH update in
`install.ps1` (no Windows machine); the macOS arm64 and Linux arm64 binaries
(built by CI, not run).

## 2026-11-24 - 0.2.0: DXF input, cleaner label text

**Changes:**
- `.dxf` files are accepted by `parse_file` and `parse_url`. The format is
  read from the content (`dwg2png::detect_format`), so a DXF named `.dwg`
  parses and a text file named `.dxf` is `unsupported_file`.
- A text DXF that does not end with `EOF` is `parse_failed` before parsing:
  cut in its header or tables it would otherwise come back as an empty
  drawing. A drawing with no entities and a reader error is `parse_failed` too.
- Renderer updated to `dwg2png` 7ea8c53: labels no longer carry MTEXT
  formatting codes or `%%` control codes.
- Tool titles, descriptions and parameter texts name DXF.

**Verification:** PASS. `cargo test --release`: 147 end-to-end tests through
the `rmcp` client (8 new in `tests/mcp_dxf.rs`, REQ-MCP-200 to 207), 1 library
test, 10 unit tests; clippy clean. Six real drawings (four Autodesk DWG
samples, two DXF from open source repositories) were driven through a real
MCP session with the built binary: each parsed in 0.3 to 0.8 s, label search
returned hits, tile images came back as PNG, and a second parse was a cache
hit at 0.1.

- Accept SVG through the local and URL parse tools. Cache vector exports with the existing raster artifacts and expose them through page_svg.

## 2026-11-24 - Claude directory package

- Package the hosted DWG, DXF and SVG parser as a Claude plugin in
  `plugins/dwg-apify`. It connects to the public Apify Actor over HTTPS.

## 2026-11-24 - Authenticated HTTP deployment

- Add a Streamable HTTP entrypoint alongside stdio so the renderer can be
  reached through Aileron's HTTPS hostnames. The HTTP tool surface accepts
  remote HTTPS drawings and excludes local-file and cache management tools.
- Require a bearer token and restrict downloads to public HTTPS destinations.

## 2026-11-24 - Isolate hosted drawing caches by account

Enable an opt-in HTTP mode for the authenticated CAD web gateway. The gateway
supplies a verified account ID, and each account uses a separate cache root.
The HTTP router still offers the same three remote drawing tools.

Verification: HTTP authentication, tool definitions, and URL parsing tests.
The web gateway also exercises same-account caching and cross-account reads
through Docker Compose.

## 2026-12-03 - Prepare the existing Claude plugin for hosted CAD

Keep the existing `plugins/dwg-apify` path and plugin/server identifier, and
prepare version 0.1.1 for `https://cad.aileron-tech.com/mcp`. A required,
sensitive Claude `userConfig.api_key` supplies `X-Api-Key`. Replace the Apify
Actor, dataset, batch and per-drawing billing claims with the actual three-tool
hosted workflow and the limits of server-side artifact paths. Link the CAD
homepage and privacy policy. Local stdio tools remain available separately.

The renderer's existing trusted bearer token and 32-character lowercase hex
`X-Dwg-Account` contract stays intact. The platform gateway owns shared-key
validation, subscription entitlement and mapping its account identity into
this tenant namespace. No renderer, downloader, billing, host or database
behavior changes are required in this repository for that boundary.

Add real-process HTTP checks (REQ-MCP-025 to 027) for authentication before
tenant selection, malformed/missing tenant rejection without cache creation,
cross-account job/label/image denial with successful owner reads, the three
remote tools and rejection of local/private/non-HTTPS downloads. The isolation
fixture is a generated DWG parsed by the real Service, not fabricated cache
JSON. Make the existing non-tenant HTTP test independent of an inherited
`DWG_MCP_HTTP_TENANTS` environment variable. Regenerate the requirement register.

Wingbox evidence:
- Before reads: `quick` for remote, http, tenant, gateway, fetch, main, server,
  fixtures and gen_requirements; `analyze src/service`, `analyze src/main`,
  `analyze tests/mcp_get_result`, `analyze tests/common`;
  `entity Service --positions`.
- Before edits: `impact src/http.rs tests/mcp_http.rs
  plugins/dwg-apify/.mcp.json plugins/dwg-apify/.claude-plugin/plugin.json
  plugins/dwg-apify/README.md LOG.md docs/requirements.md 2 --json`.
  `tests/mcp_http.rs` has no graph dependents; its affected check is the
  `mcp_http` integration target. `src/http.rs` names `src/lib.rs` and
  `src/main.rs`; none of these production files changed.
- The three plugin files, LOG and generated requirement document are
  non-source and have no graph coverage; direct reads and manifest validation
  cover them. No impact query was deferred until after an edit.
- Single-thread refresh: `WINGBOX_JOBS=1 wingbox build .`.
  `diff_functions e9089e9`, `analyze tests/mcp_http`,
  `usages src/http.rs::serve_tenant` and
  `usages src/service.rs::Service.parse_file` confirm the test's real Service
  imports. Rust method calls are reported as unresolved calls, and the graph
  does not trace the child-process HTTP boundary; execution verifies it.

Publication remains separate: this prepares the existing submission and does
not publish or assert Marketplace Live. The root must verify deployed
`X-Api-Key` initialize, tools/list and a real parse before fetching/publishing
the new source in the portal. Shared subscription checkout is not claimed to
be live. The current CAD privacy page returns HTTP 200; its legacy credit
wording was flagged to the platform owner for the subscription rollout.

Verification: `cargo test --release --test mcp_http` passed all four tests
(0.28 seconds of execution); `cargo clippy --release --all-targets -- -D
warnings` passed. `rustfmt --check --config skip_children=true
tests/mcp_http.rs` and `git diff --check` passed. Requirement generation
reports 166 requirements (156 end-to-end, 10 unit); only the affected HTTP
test target was run. `claude plugin validate plugins/dwg-apify --strict`
passed on Claude Code 2.1.334 with no directory findings. Its optional
marketplace installation advice is left pending a real published location.
The deployed shared-key flow, billing and portal publication were not verified
by this change and remain owned by the platform and PhD root sessions.

## 2026-12-03 - Prepare the hosted OpenAI directory package

Preserved the existing `dwg-apify` identity and hosted Claude package. Added a
Codex manifest and deterministic allowlisted OpenAI ZIP builder using the fixed
CAD HTTPS endpoint. The OpenAI MCP declaration uses custom-header API-key
authentication through `X-Api-Key`, without a key, literal headers or local
executable. The three hosted tools remain `parse_url`, `get_result`, `get_job`.
The OpenAI portal's documented lack of API-key setup is stated explicitly;
provider assistance is still needed before the protected MCP can be connected
there. No unauthenticated workaround or paid-checkout claim was added.

Wingbox was queried before the new files and manifest reads; new package files
had no graph entities or dependents. Existing source and tenant isolation were
unchanged. Both new package tests failed first on missing artifacts, then passed
with real deterministic ZIP builds. `cargo test --release --test
mcp_plugin_package` passed 2 tests; `cargo clippy --release --all-targets -- -D
warnings` passed. The new Rust test file passes rustfmt; repository-wide
`cargo fmt --check` reports pre-existing formatting throughout untouched files,
which were preserved. Native Claude directory strict validation passes with no
findings or warnings. The requirement register includes REQ-MCP-028 and 029.

## 2026-12-03 - Name the hosted plugin Aileron CAD

Set the human-facing Claude and Codex name to `Aileron CAD`, update the
short description and README title, and advance plugin metadata to 0.1.2.
The internal `dwg-apify` name and folder stay unchanged so existing directory
entries update in place. Native Claude strict validation accepts `displayName`
with zero findings; package tests verify both display names and rebuild the
versioned OpenAI archive. Server behavior and credentials are unchanged.

## 2026-12-03 - Supply OpenAI listing capabilities

The live OpenAI package validator rejected the 0.1.2 draft because its listing
omitted `interface.capabilities`. Added the required array of strings and a
regression assertion that failed on the omission. Both focused package tests
pass after the correction; the rebuilt archive keeps the same draft version.
Native Claude validation does not establish OpenAI package acceptance.

## 2026-12-03 - Separate Claude and OpenAI submission roots

Actual cloud validation found two constraints not established by the native
Claude validator: the submitted Claude directory rejects the added OpenAI
sidecar files, and the OpenAI MCP loader rejects the `$schema` member. Moved all
Codex metadata and assets to `plugins/dwg-openai`, leaving the existing Claude
`plugins/dwg-apify` tree with its original four-file shape. The builder reads
the separate OpenAI source, without `$schema`. Candidate metadata advances to
0.1.3 while keeping the Aileron CAD display name and internal dwg-apify identity.
Tests now assert the clean Claude tree and the actual OpenAI MCP boundary.

## 2026-12-03 - Give hosted Aileron CAD its own OpenAI package identity

The OpenAI portal accepted the corrected schema but refused changing the MCP
URL of its existing application. The hosted OpenAI package is therefore named
`aileron-cad`, displayed as Aileron CAD, while metadata remains at 0.1.3. The ZIP
filename follows that package name. The existing Claude `dwg-apify` subtree is
unchanged byte for byte; the package tests retain its independent identity check.

## 2026-12-03 - Prepare OpenAI OAuth connection metadata

The hosted OpenAI package advances independently to 0.1.4 and declares the
registered public PKCE client aileron-openai-cad, the shared platform issuer,
its exact CAD resource and cad:mcp plus offline_access scopes. This prepares
the portal to expose its callback URL for registration; it does not claim a
completed OAuth login. The existing Claude 0.1.3 four-file subtree remains
byte-for-byte identical and API-key access is preserved. No secret is packaged.

The two real archive/metadata tests first failed against the API-key manifest,
then passed against the OAuth metadata. The archive is deterministic and keeps
the conventional .mcp.json without $schema. Wingbox impact preceded all source
and test edits; manifest/document paths are outside its source graph. The
generated requirements document impact was checked after regeneration (a
pre-edit query miss), and reported not-source.

## 2026-12-03 - Supply a public synthetic review drawing

Added tests/fixtures/review-plan.svg as a stable sample for marketplace review.
It contains only invented geometry and three synthetic labels, including
REVIEW ROOM A. No real building or customer drawing is included.

The real local MCP binary parsed this exact file into one page; get_result
returned the exact native label, an inline PNG and the metadata index, and
get_job reported completed. This verifies the fixture, not a live OAuth flow.
Wingbox impact identified the SVG as outside its source graph; existing
tests/mcp_svg.rs and its real-client harness supplied the validation pattern.

## 2026-12-03 - Clarify marketplace drawing workflows

The OpenAI package 0.1.5 displays DWG, DXF & SVG Parser, matching the native
input-extension checks. It bundles explicit setup, local dwg2png CLI and hosted
OAuth MCP skills. The existing aileron-cad identity, dwg-apify server name and
OAuth settings remain unchanged; the submitted Claude folder is unchanged.
Five positive and three negative review cases and an actual playground video
URL are included using the official extensions.com.openai review fields.
These cases do not assert that assistant prompts were executed.

Wingbox impact preceded edits: the builder and its Rust package test have no
graph-recorded dependents, while the real archive tests cover their string-based
process boundary. The graph was stale for previous metadata revisions, so
current source and archive checks confirmed the result. Metadata and skills
are non-source graph entries. Both affected tests first failed, then passed;
archive generation is reproducible and OAuth declarations are checked exactly.
The focused release clippy check and changed-test rustfmt check passed. A
repository-wide formatting check reported existing drift outside this change;
those source files were preserved.

The packaged CLI workflow was also executed with the pinned dwg2png source
revision 6d3785f7a7d7376f2640f4b502cab4a54ed27350 against the public synthetic SVG
fixture: --size 3000 --tiles --svg --no-compare produced PNG and SVG pages,
metadata, exact REVIEW ROOM A native labels, four tiles and report.html.
No private drawing was read. Both public walkthrough URLs returned 200 video/mp4.

## 2026-12-03 - Add bounded marketplace acceptance

A separate Python acceptance runner binds the exact uploaded ZIP hash and all
three declared skills to explicit CLI and hosted cases. It checks every live
tools/list entry against the case map. Missing prerequisites or an unexecuted
mapped case fail; the default run is offline and never claims live acceptance.
The Rust suites do not acquire a Python or external-service dependency.

The first live run of package 0.1.5 passed 33 checks in 11.728 seconds. Its ZIP
SHA-256 was b64559e1f1590edb2193a4c9dd7971002071e0a8a0bbd929b7792df61a384a35.
The real CLI and hosted parser handled SVG, DWG and DXF. DWG/DXF use the existing
invented six-label fixture and pinned acadrust writer, with MPL-2.0 provenance
and hash-named public artifacts; no user drawing or binary fixture is committed.
The hosted checks cover all five result modes, exact native text, pagination,
legacy initialize, modern 2026-07-28 discovery and required Mcp-Method metadata,
input/schema/auth boundaries and denial of a known synthetic foreign-account
job through both get_job and get_result. No plugin metadata or auth changed.

HTTP calls, SSE bodies, process output and the complete run are bounded.
Cancellation closes the connection; timeout kills and reaps the owned process
group. Eight offline checks passed in 1.159 seconds, including endless SSE,
client abort, oversized output, descendant cleanup, missing inventory coverage
and mixed Rust/Python requirement registration. These lifecycle checks use
controlled loopback/process fixtures; they do not claim remote worker teardown.
Synthetic hosted jobs retain the normal cache expiry because no deletion tool
is declared. LLM skill-following evidence is a separate hashed agent report,
not inferred from these protocol and CLI checks.

Wingbox impact preceded edits; new files initially had no graph nodes. After a
single-threaded refresh, core.py reaches fixtures.py, marketplace.py and the
harness test; usages confirms HTTP/process functions are exercised by both the
real runner and offline tests. fixtures.py reaches the live runner, exercised
by the three-format CLI pass. The entrypoint, example and requirement generator
have no graph-recorded dependents. Generator coverage includes both languages.
Commands: wingbox impact; wingbox analyze tests/e2e/test_marketplace;
wingbox usages tests/e2e/core.py::post_rpc and ::run_process; wingbox diff_functions HEAD.
Strict mypy passed on the three driver modules; Ruff and example clippy passed.
Full invocation and prerequisite details are in tests/e2e/README.md. Receipts
remain outside the public repository, without tokens or raw response bodies.

## 2026-12-03 - Bound cleanup of a full subprocess pipe

A real 10 MB producer exposed a wait-after-kill hang when its unread stdout
pipe had paused. The regression fills the actual pipe before the adapter reads;
it failed at the outer two-second deadline with the old cleanup. Cleanup now
terminates the owned process group, drains the remaining pipe with a separate
five-second bound and waits for completion. It does not treat an interrupted
harness as a passing product check. All nine offline tests passed after the
fix; strict mypy and Ruff passed. The previous 33-check live receipt is preserved
and was not repeated for this harness-only change. Wingbox impact lists the
CLI fixture adapter, live runner and offline tests as core.py dependents; the
existing process tests and new saturated-pipe regression exercise the cleanup.

The offline timeout/output regressions now assert their exact Failure codes.
A transport or cleanup error cannot satisfy a test that expects total timeout,
and an unrelated Failure cannot satisfy the output-limit check. The independent
outer TimeoutError remains a failure. All nine focused checks passed; the live
product receipts were preserved without repetition for this assertion change.

The captured three-tool inventory was also checked for naming: parse_url,
get_job and get_result are distinct verb_noun names, with no complete-name
prefix collision, and meet the 3-15 count range. This is an observed local
assessment; no new Glama score or API rename is claimed.

## 2026-12-03 - Match tool metadata to enforced input rules

The published numeric schemas allowed zero although rendering size and paging
reject it. Size now declares the existing 512-12000 range, label paging 1-500,
and job paging 1-100 using the runtime constants. HTTP-only parameter text now
requires a public HTTPS URL and identifies jobs through parse_url; it no longer
recommends unavailable local tools. The eight-tool local descriptions remain
unchanged. Tool names, argument names, defaults and execution are unchanged;
page and tile limits still come from each drawing's summary.

Both regressions failed before the fix: the schema minimum was zero, and hosted
get_job still referred to parse_file/list_jobs. Afterward, 69 affected tests
passed: mcp_definitions (24), mcp_http (4), mcp_get_result (31) and library rules
(10). cargo clippy --release --all-targets -- -D warnings passed. The requirement
register was regenerated. The immutable earlier live metadata snapshot remains
the assessment baseline; these local results do not claim a deployed update.

Wingbox analyze/impact ran before edits on contract.rs, server.rs and both test
files. Contract dependents include domain, fetch, service, store, server, lib,
http, main and get_result/HTTP tests. The real stdio/HTTP tests cover transport
serialization; get_result covers service/store use, and library tests cover the
pure rules. Test modules have no graph-recorded dependents. Documentation is
outside the source graph. The existing graph was stale for earlier test edits;
source reads and executed checks confirmed the scoped dependency assessment.
The current graph does not resolve a direct caller for DwgServer.for_http and
attributes the adjacent impl diff to structured. Those are graph limitations,
not untested-code claims; the real HTTP regression exercises the factory and
its serialized tool metadata.

## 2026-12-04 - Correct the Claude drawing plugin display name

Claude package 0.1.4 now displays DWG, DXF & SVG Parser and describes its hosted
public-HTTPS drawing workflow. Its README uses the same name. The existing
plugins/dwg-apify submission path, plugin identity, MCP configuration and
masked API-key setup are preserved. No server or runtime artifact changed.

The naming regression first failed against Aileron CAD, then both focused
mcp_plugin_package tests passed. Targeted clippy passed, and the requirement
register remained identical. Rebuilding the Codex 0.1.5 ZIP reproduced its
existing SHA-256 b64559e1f1590edb2193a4c9dd7971002071e0a8a0bbd929b7792df61a384a35.
Wingbox impact preceded all edits: metadata and documentation are outside the
source graph, and the package test has no graph-recorded dependents. The real
metadata test and archive builder cover the changed naming and preserved
package boundary. No tool, parameter, authentication or runtime change occurred.

## 2026-12-04 - Delete hosted drawing artifacts after each result

The gateway-only /process endpoint accepts up to 10 MiB of native DWG, DXF or
SVG bytes and selects any existing result mode. Every invocation has a fresh
OS-random UUID v4 and a trusted account namespace. It returns self-contained
PNG/SVG artifacts, SHA-256 and metadata, with no server paths or public file
URLs. The isolated renderer is killed/reaped on cancellation, timeout or output
overflow; the supervisor deletes original, cache, index and staging files before
sending success. A gated crash janitor visits only the dedicated operation
namespace. Linux workers have 512 MiB address-space and 75-second CPU limits;
response bytes are capped at 16 MiB. The Docker compiler now uses one cargo job.

Hosted parse_url uses the same atomic lifecycle and returns a first-page PNG
and summary. Its operation ID is expired on return. get_job/get_result remain
legacy read-only endpoints; no new history is created. This intentional hosted
response change is documented in docs/atomic-processing.md and its output
schema. Local stdio tools, Service API and seven-day local cache are unchanged.

Native validation: HTTP 4/4, atomic native-format/result-mode tests 6/6, process
lifecycle/security tests 4/4, and existing stdio URL/cache/reset tests 28/28 passed.
A real public HTTPS synthetic SVG also returned an inline PNG with the expected
SHA and zero retained files; both owner and foreign-account reads of its UUID
were denied. cargo clippy --release --all-targets -- -D warnings passed. These
checks ran on macOS; Linux image/resource-limit and deployment checks are a
separate delivery gate, not claimed by this commit.

Initial three route tests failed on 404 before implementation. A later tile
fixture incorrectly requested a 1500-pixel tile from a 512-pixel drawing; that
failure is retained, the invalid request is now an explicit negative assertion,
and the positive uses size 2000. Existing HTTP failures exposed a lost error-code
prefix: code: message formatting is retained with a safe static message, and
only the obsolete host-not-found detail assertion changed to check sanitization.
Interrupted compatibility compilation was not counted as a passing test.

Wingbox quick/analyze/impact preceded existing runtime edits. HTTP/server changes
reach lib/main; real binary HTTP tests cover those entrypoints. New process
modules are reached through HTTP upload, hosted parse_url and explicit process
boundary tests. Native Service/parser/Store behavior is exercised through those
paths and the unchanged stdio URL/cache suite. The first per-file impact query
for new process_store/process_runner files followed their creation (a procedural
miss; they were absent from the baseline graph). Final impact/usages were checked
again. Cargo/Dockerfile/docs are outside the parsed source graph. The requirement
register was regenerated; no published plugin package or release tag changed.
