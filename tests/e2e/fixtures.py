"""Synthetic format prerequisites and bounded local CLI verification."""

from __future__ import annotations

import argparse
import hashlib
import json
import tempfile
from collections.abc import Callable
from pathlib import Path

from core import JsonObject, require, run_process

ROOT = Path(__file__).resolve().parents[2]


class Fixtures:
    def __init__(
        self,
        args: argparse.Namespace,
        scenarios: JsonObject,
        record: Callable[..., None],
    ):
        self.args = args
        self.scenarios = scenarios
        self.record = record
        self.formats: list[JsonObject] = []

    # /* REQ-MCP-227: the real CLI renders synthetic SVG, DWG and DXF with native labels and preserves source bytes */
    async def cli(self) -> None:
        require(
            self.args.cli is not None and self.args.cli.is_file(),
            "live_requires_cli_executable",
        )
        source = ROOT / "tests/fixtures/review-plan.svg"
        original = source.read_bytes()
        require(
            hashlib.sha256(original).hexdigest() == self.scenarios["fixture_sha256"],
            "fixture_hash_mismatch",
        )
        with tempfile.TemporaryDirectory(prefix="drawing-e2e-") as temporary:
            folder = Path(temporary)
            code, help_output = await run_process(
                [str(self.args.cli), "--help"], folder, timeout=10
            )
            require(
                code == 0 and b"--out" in help_output and b"--tiles" in help_output,
                "cli_help_failed",
            )
            self.record("cli_help", exit_code=code)
            code, _ = await run_process(
                [
                    str(self.args.cli),
                    str(source),
                    "--out",
                    str(folder / "output"),
                    "--size",
                    "3000",
                    "--tiles",
                    "--svg",
                    "--no-compare",
                ],
                folder,
                timeout=60,
            )
            require(code == 0, "cli_render_failed")
            labels = list((folder / "output/labels").glob("*.json"))
            require(
                bool(labels)
                and any(
                    self.scenarios["expected_label"] in p.read_text() for p in labels
                ),
                "cli_native_label_missing",
            )
            require(
                bool(list((folder / "output/img").glob("*.png"))), "cli_png_missing"
            )
            require(
                bool(list((folder / "output/tiles").rglob("*.png"))),
                "cli_tiles_missing",
            )
            require(bool(list((folder / "output").rglob("*.svg"))), "cli_svg_missing")
            require(source.read_bytes() == original, "source_mutated")
            self.record(
                "cli_render",
                labels_verified=True,
                png=True,
                svg=True,
                tiles=True,
                source_unchanged=True,
                temporary_outputs_removed=True,
            )
            for fixture in self.formats:
                path = self.args.fixtures_dir / fixture["file"]
                content = path.read_bytes()
                extension = path.suffix[1:]
                code, _ = await run_process(
                    [
                        str(self.args.cli),
                        str(path),
                        "--out",
                        str(folder / extension),
                        "--size",
                        "3000",
                        "--tiles",
                        "--svg",
                        "--no-compare",
                    ],
                    folder,
                    timeout=60,
                )
                labels = list((folder / extension / "labels").glob("*.json"))
                require(
                    code == 0
                    and bool(labels)
                    and any(fixture["expected_label"] in p.read_text() for p in labels),
                    "cli_format_render_failed",
                )
                require(
                    bool(list((folder / extension / "img").glob("*.png"))),
                    "cli_format_png_missing",
                )
                require(path.read_bytes() == content, "cli_format_source_mutated")
                self.record(
                    "cli_" + extension,
                    native_label=True,
                    png=True,
                    source_sha256=fixture["sha256"],
                )

    # /* REQ-MCP-228: both additional format fixtures have hash-bound immutable names and explicit provenance */
    def format_fixtures(self) -> None:
        require(
            self.args.fixtures_dir is not None
            and self.args.fixture_base_url is not None,
            "live_requires_all_format_fixtures",
        )
        provenance = json.loads(
            (self.args.fixtures_dir / "provenance.json").read_text()
        )
        self.formats = provenance["files"]
        require(
            len(self.formats) == 2
            and {Path(row["file"]).suffix for row in self.formats} == {".dwg", ".dxf"},
            "format_fixture_set_mismatch",
        )
        for fixture in self.formats:
            require(
                fixture["file"]
                == "review-plan-"
                + fixture["sha256"][:12]
                + Path(fixture["file"]).suffix,
                "fixture_filename_mismatch",
            )
            content = (self.args.fixtures_dir / fixture["file"]).read_bytes()
            require(
                len(content) < 1024 * 1024
                and hashlib.sha256(content).hexdigest() == fixture["sha256"],
                "format_fixture_hash_mismatch",
            )
        self.record(
            "fixture_provenance",
            source=provenance["source"],
            license=provenance["license"],
            files=self.formats,
        )
