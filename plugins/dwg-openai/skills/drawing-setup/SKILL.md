---
name: drawing-setup
description: Choose and set up the local CLI or hosted OAuth MCP workflow for reading a DWG, DXF or SVG drawing.
---

# Choose a drawing workflow

Default: use the input and tools already available. For an explicit local file
and an available terminal, use [drawing-cli](../drawing-cli/SKILL.md). For a
public HTTPS drawing URL or an explicit hosted request, use
[drawing-hosted](../drawing-hosted/SKILL.md) with the connected account.
If the input or execution context is missing, ask one short question: local
file with a terminal, or a public URL through hosted MCP. Continue independent
read-only preparation while waiting. Do not silently upload local drawings.

The local path requires the separately installed `dwg2png` executable. Check
`command -v dwg2png` before using it. If unavailable, explain the prerequisite
and link https://github.com/aileron-tech/dwg2png; follow the user's chosen setup.
The hosted path uses the client's OAuth connection to the Aileron account.
Passwords, tokens and API keys belong in trusted connection forms, not chat.
Return the selected route and the first concrete parse/read action.
