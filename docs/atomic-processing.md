# Atomic hosted CAD processing

Hosted binary upload processing is gateway-only. It does not create persistent drawing history. Local stdio tools and their seven-day cache remain unchanged.

## Trusted boundary

`POST /process?filename=plan.dwg&mode=page_image&page=0&size=512`

Send a raw `application/octet-stream` body, at most 10 MiB. The caller must supply the existing renderer `Authorization: Bearer` secret and exactly one gateway-derived `X-Dwg-Account` (32 lowercase hex characters). A browser API key, operation ID, file hash, caller-selected owner or unauthenticated URL does not authorize this endpoint. The public gateway authenticates the account and replaces these internal headers; it must not expose the internal renderer port.

The filename is a basename ending in DWG, DXF or SVG. Optional query fields are `mode`, `page`, `size`, `tiles`, `row`, `col`, `layer`, `query`, `limit` and `cursor`. Modes are `summary`, `index`, `labels`, `page_image`, `page_svg` and `tile_image`; their selection rules are the same as `get_result`. No `overview` mode exists. Page numbers are zero-based. The browser retains the selected File and repeats processing to select a different output.

Success returns JSON with `operation_id` (a new OS-random UUID v4 for every invocation), `file` (`name`, SHA-256, byte count), `summary`, `result`, `artifacts` (`name`, MIME type, base64 bytes), and `retention: "deleted"`. The selected image's result metadata excludes its former server path. PNG and SVG artifacts are inline, never public storage URLs. The response is limited to 16 MiB. This operation ID identifies a completed request, not a retrievable job.

Invalid or missing authentication is rejected before upload handling. Invalid account, filename or options fail closed. An oversized upload or result returns 413; a malformed drawing/selection returns 422; a full processing slot or infrastructure/cleanup failure returns 503; upload/worker deadlines return 504. Error messages contain stable codes, not local paths or renderer exception text. The response is `Cache-Control: no-store`; this does not remove copies deliberately retained by the client.

## Lifecycle and failure handling

Each request uses an independent directory under `atomic-operations/<trusted-account>/operation_<random-uuid>`. Its original, download cache, results, index, temporary renderer files and staging directories remain within this tree. Processing is serialized. Upload body reading has a 10-second bound. An isolated child invokes the existing Service parser and selected result reader, with a 75-second deadline and bounded stdout/stderr. Linux workers also enforce a 512 MiB address-space limit and 75-second CPU limit; an input that exceeds these limits fails and its files are deleted. A separate worker watchdog also exits if its parent crashes. On timeout, cancellation or output overflow the owned process group is killed and the child is reaped.

The supervisor buffers the response, finishes child cleanup, removes the operation tree and only then releases successful response bytes. A deletion failure cannot return `retention: "deleted"`. A crash may interrupt that sequence; the startup/30-second janitor removes expired operation trees after the 120-second crash lease (up to 150 seconds after creation while the service is running). It scans only this dedicated namespace, checks account/operation names, does not traverse symlink directories, and leaves legacy cache directories untouched. A stopped service cannot run its janitor; restart resumes cleanup. No deletion claim covers logs or client-held copies.

## Hosted MCP compatibility change

The three hosted tool names remain `parse_url`, `get_job`, `get_result`. Hosted `parse_url` now returns the same atomic response shape with a first-page PNG and summary, then deletes the downloaded original and every derived file before returning. Its public HTTPS, private-host and custom-port restrictions remain in the existing fetch adapter; URL downloads retain the existing 100 MiB input cap. Its random operation ID is immediately expired. The hosted output schema and tool description explicitly describe this change.

`get_job` and `get_result` may still read account-owned legacy jobs created before this change. New atomic operations cannot be retrieved by either tool, including by another authenticated account. There is no new persisted history and no automatic purge of unrelated legacy jobs. The local stdio workflow and public Rust Service API are unchanged.
