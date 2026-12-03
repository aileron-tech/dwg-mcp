# Aileron CAD

Read DWG, DXF and SVG drawings from public HTTPS URLs with the hosted CAD MCP
at https://cad.aileron-tech.com/mcp. Parse one drawing per call, up to 100 MB,
then inspect native text, metadata and PNG previews.

## Connect

The service requires a shared Aileron API key in the `X-Api-Key` header. Manage
the account and key at https://platform.aileron-tech.com. Keep the key private;
do not paste it into a conversation. This package declares custom-header
API-key authentication and contains no credential or literal request headers.

The OpenAI submission portal currently lacks an API-key connection form,
including custom-header keys. Contact OpenAI to complete setup; uploading this
archive alone does not establish a working connection. Do not mark the
protected service as unauthenticated. See the [authentication limitation](https://developers.openai.com/plugins/deploy/submission#authentication-limitations).

## Read a drawing

1. Call `parse_url` with the public HTTPS URL of a DWG, DXF or SVG drawing.
2. Read the summary and keep `job.job_id`.
3. Use `get_result` for labels, metadata, a page preview or a tile. Use
   `get_job` for status and expiry.

These are the three hosted tools. Results and downloads are cached for seven
days within the account. PNG previews and tiles are returned inline up to 5 MB.
File paths in responses refer to server storage and are not public download
links. Local-file parsing and cache-management tools belong to the separate
full local server. The OpenAI package name is `aileron-cad`; its display
name is **Aileron CAD**. The existing Claude plugin keeps its own identity.

[Privacy](https://platform.aileron-tech.com/privacy) |
[Support](https://github.com/aileron-tech/dwg-mcp/issues)
