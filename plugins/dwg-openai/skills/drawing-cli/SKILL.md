---
name: drawing-cli
description: Render local DWG, DXF and SVG files with the dwg2png CLI when a terminal is available; read native labels, previews and metadata without uploading source drawings.
---

# Read local drawings

Use this path when the user selected local processing and a terminal is
available. Check `command -v dwg2png` and `dwg2png --help`. The executable is
installed separately from https://github.com/aileron-tech/dwg2png. In a verified
source checkout, `cargo build --release --bin dwg2png` builds it. Do not claim
that the plugin ZIP contains the binary or starts a local MCP server.

Choose a new output directory to preserve previous results. Quote paths and run:

```sh
dwg2png "/path/to/drawing.dwg" --out "/path/to/new-output" --size 3000 --tiles --svg --no-compare
```

The same command accepts `.dxf` or `.svg`, and directories are searched
recursively for these formats. `--no-compare` skips optional PDF comparison;
PDF is not a supported drawing input. A native run needs a suitable TrueType
font: set `DWG2PNG_FONT` or pass `--font "/path/to/font.ttf"` when the default
font is unavailable.

Read `labels/*.json` for native text and pixel coordinates, `json/*.json` for
metadata, and `img/`, `tiles/` and `report.html` for the visual result. Native
labels are extracted text, not OCR; they do not prove every visual annotation
was captured correctly. Inspect returned pages before describing geometry.
State missing or unsupported results. Do not infer dimensions or completeness.
Keep the source drawing unchanged and report the actual output paths.
