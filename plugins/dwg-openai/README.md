# DWG, DXF & SVG Parser

Read DWG, DXF and SVG drawings using either the local `dwg2png` CLI or the hosted
OAuth MCP. The bundled setup skill selects the route from the input and available
tools. A local file uses an available terminal; a public URL or explicit hosted
request uses the connected Aileron account. Missing context prompts one choice.
Local drawings are not uploaded automatically.

The CLI is installed separately from https://github.com/aileron-tech/dwg2png.
It writes previews, native text labels and metadata into a chosen new output
folder. The hosted endpoint is https://cad.aileron-tech.com/mcp and exposes
`parse_url`, `get_result`, `get_job`. It accepts public HTTPS drawing URLs and
keeps results in the authenticated account. PDF is not a supported input.

Connect hosted access through the client OAuth flow. Registered public PKCE
client and server names are unchanged; credentials remain outside this package.
The package identity `aileron-cad` and MCP name `dwg-apify` preserve the existing
connection; the visible name is **DWG, DXF & SVG Parser**. The optional CLI path
needs a local terminal, while hosted MCP can run without a local executor.

See the bundled setup, CLI and hosted skills for commands and limits. The package
includes five positive and three negative hosted review cases using synthetic
data; those are reviewer instructions, not a claim that ChatGPT prompts were
executed. The recording demonstrates the real API-key playground; separate
OAuth protocol and connection checks establish OAuth behavior.

[Privacy](https://platform.aileron-tech.com/privacy) |
[Support](https://github.com/aileron-tech/dwg-mcp/issues)
