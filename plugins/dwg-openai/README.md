# Aileron CAD

Read DWG, DXF and SVG drawings from public HTTPS URLs with the hosted CAD MCP
at https://cad.aileron-tech.com/mcp. Parse one drawing per call, up to 100 MB,
then inspect native text, metadata and PNG previews.

## Connect

Connect with your Aileron account through the client OAuth flow. This package
uses a registered public PKCE client and requests `cad:mcp` plus `offline_access`
for renewable sessions. It contains no client secret, access token or literal
request headers. The existing API-key connection remains available in clients
that support it; the separate Claude package is unchanged.

The platform must register the exact redirect URL shown by the client before
that connection can complete. A package upload alone does not establish a
working OAuth connection. Never paste passwords or tokens into a conversation.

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
