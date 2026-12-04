# DWG, DXF & SVG Parser

Read DWG, DXF and SVG drawings from public HTTPS URLs with
[the hosted drawing MCP](https://cad.aileron-tech.com/mcp). Parse one drawing
per call, up to 100 MB, then inspect its native text, metadata and PNG previews.

## Connect

Enter your shared Aileron MCP API key when Claude prompts for **Aileron API
key**. Account, subscription and key management belong to
[Aileron Platform](https://platform.aileron-tech.com). The plugin sends the key
in the `X-Api-Key` header. Keep it private; do not paste it into a conversation.

The plugin identifier and folder remain `dwg-apify` to update the existing
Claude submission. This version connects directly to the hosted drawing service, without an
Apify account or Actor run. An existing installation needs an Aileron key.

## Read a drawing

1. Call `parse_url` with the public HTTPS URL of a DWG, DXF or SVG drawing.
2. Read the returned summary and keep `job.job_id`.
3. Use `get_result` for labels, metadata, a page preview or a tile. Use
   `get_job` for status and expiry.

Results and downloads are cached for seven days within your account. PNG
previews and tiles are returned inline up to 5 MB. File paths in responses,
including vector SVG paths, refer to server storage and are not public
download links. Local-file parsing and cache-management tools are available
through the full local server, not this hosted plugin.

Try asking Claude to parse the
[Autodesk blocks and tables drawing](https://download.autodesk.com/us/samplefiles/acad/blocks_and_tables_-_imperial.dwg)
and report the number of pages and native text labels.

[Privacy](https://cad.aileron-tech.com/privacy) |
[Documentation and support](https://github.com/aileron-tech/dwg-mcp/issues)
