"""Build the hosted OpenAI plugin archive without credentials or local runtime files."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import zipfile

REPO = Path(__file__).resolve().parents[1]
PLUGIN = REPO / "plugins" / "dwg-openai"
FIXED_TIME = (2026, 1, 1, 0, 0, 0)


def build(target_directory: Path) -> Path:
    """Write the allowlisted remote package with reproducible ZIP metadata."""
    manifest = json.loads((PLUGIN / ".codex-plugin/plugin.json").read_text(encoding="utf-8"))
    manifest["mcpServers"] = "./.mcp.json"
    target_directory.mkdir(parents=True, exist_ok=True)
    target = target_directory / f"{manifest['name']}-openai-plugin-{manifest['version']}-hosted.zip"
    files = {
        ".codex-plugin/plugin.json": (json.dumps(manifest, indent=2) + "\n").encode("utf-8"),
        ".mcp.json": (PLUGIN / ".mcp.json").read_bytes(),
        "README.md": (PLUGIN / "README.md").read_bytes(),
        "LICENSE": (REPO / "LICENSE").read_bytes(),
        "assets/icon.png": (PLUGIN / "assets/icon.png").read_bytes(),
    }
    for name in ("drawing-setup", "drawing-cli", "drawing-hosted"):
        relative = f"skills/{name}/SKILL.md"
        files[relative] = (PLUGIN / relative).read_bytes()
    with zipfile.ZipFile(target, "w") as archive:
        for name, content in sorted(files.items()):
            info = zipfile.ZipInfo(name, date_time=FIXED_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            archive.writestr(info, content)
    return target


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=REPO / "dist")
    arguments = parser.parse_args()
    print(build(arguments.out.resolve()))


if __name__ == "__main__":
    main()
