"""Explicit, sequential acceptance runner for the uploaded drawing plugin."""

from __future__ import annotations

import argparse
import asyncio
import base64
import hashlib
import json
import sys
import time
import zipfile
from dataclasses import asdict
from pathlib import Path

import httpx
import jsonschema
from core import (
    Failure,
    Inventory,
    JsonObject,
    Reply,
    check_coverage,
    inspect_package,
    is_refused,
    post_rpc,
    read_secret,
    require,
    run_process,
    structured,
)
from fixtures import Fixtures

ROOT = Path(__file__).resolve().parents[2]
MODERN = "2026-07-28"
LEGACY = "2025-11-25"


class Runner:
    """I/O runner: each check is awaited, bounded and recorded without secrets."""

    def __init__(self, args: argparse.Namespace):
        self.args = args
        self.inventory: Inventory = inspect_package(args.package)
        self.scenarios = json.loads(
            (Path(__file__).parent / "scenarios.json").read_text()
        )
        self.receipts: list[JsonObject] = []
        self.schemas: dict[str, JsonObject] = {}
        self.request_id = 0
        self.token = ""
        self.admin_key = ""
        self.formats: list[JsonObject] = []

    def record(self, name: str, **facts: object) -> None:
        self.receipts.append({"case": name, "status": "pass", **facts})

    async def rpc(
        self,
        method: str,
        params: JsonObject | None = None,
        *,
        protocol: str = MODERN,
        auth: str = "oauth",
        timeout: float = 35,
        omit_method: bool = False,
    ) -> Reply:
        await asyncio.sleep(0.15)
        self.request_id += 1
        headers = {
            "Content-Type": "application/json",
            "Accept": "application/json,text/event-stream",
            "MCP-Protocol-Version": protocol,
        }
        if auth == "oauth":
            headers["Authorization"] = "Bearer " + self.token
        elif auth == "admin":
            headers["X-Api-Key"] = self.admin_key
        elif auth == "invalid":
            headers["Authorization"] = "Bearer synthetic-invalid-token"
        body_params = dict(params or {})
        if protocol == MODERN:
            body_params["_meta"] = {
                "io.modelcontextprotocol/protocolVersion": MODERN,
                "io.modelcontextprotocol/clientInfo": {
                    "name": "drawing-e2e",
                    "version": "1",
                },
                "io.modelcontextprotocol/clientCapabilities": {},
            }
            if not omit_method:
                headers["Mcp-Method"] = method
            if method == "tools/call":
                headers["Mcp-Name"] = body_params["name"]
        return await post_rpc(
            self.inventory.endpoint,
            headers,
            {
                "jsonrpc": "2.0",
                "id": self.request_id,
                "method": method,
                "params": body_params,
            },
            timeout=timeout,
        )

    async def call(
        self,
        name: str,
        arguments: JsonObject,
        *,
        negative: bool = False,
        auth: str = "oauth",
    ) -> Reply:
        if not negative:
            jsonschema.Draft202012Validator(self.schemas[name]["inputSchema"]).validate(
                arguments
            )
        reply = await self.rpc(
            "tools/call",
            {"name": name, "arguments": arguments},
            auth=auth,
            timeout=60 if name == "parse_url" else 25,
        )
        if negative:
            require(is_refused(reply), "negative_tool_was_accepted")
        else:
            require(not is_refused(reply), "positive_tool_was_refused")
            schema = self.schemas[name].get("outputSchema")
            if schema:
                jsonschema.Draft202012Validator(schema).validate(structured(reply))
        return reply

    # /* REQ-MCP-229: the uploaded package declares the exact setup, local and hosted routes with its preserved OAuth resource */
    def package_contract(self) -> None:
        check_coverage(
            self.inventory.skills,
            tuple(self.scenarios["tools"]),
            tuple(self.scenarios["skills"]),
            tuple(self.scenarios["tools"]),
        )
        with zipfile.ZipFile(self.args.package) as archive:
            setup = archive.read("skills/drawing-setup/SKILL.md").decode()
            require(
                "../drawing-cli/SKILL.md" in setup
                and "../drawing-hosted/SKILL.md" in setup,
                "setup_routes_missing",
            )
            mcp = json.loads(archive.read(".mcp.json"))["mcpServers"][
                self.inventory.server
            ]
            auth = mcp["extensions"]["com.openai"]["auth"]
            require(
                auth["type"] == "oauth" and auth["resource"] == self.inventory.endpoint,
                "oauth_resource_mismatch",
            )
            require(
                auth["client"]["tokenEndpointAuthMethod"] == "none",
                "unexpected_client_secret_auth",
            )
        self.record(
            "package_routes",
            skills=list(self.inventory.skills),
            evidence="static routing contract; not model behavior",
        )

    # /* REQ-MCP-230: live legacy and modern discovery validates required metadata and every declared tool schema */
    async def discovery(self) -> None:
        async with asyncio.timeout(15):
            async with httpx.AsyncClient(timeout=10, trust_env=False) as client:
                response = await client.get(
                    "https://platform.aileron-tech.com/.well-known/oauth-authorization-server"
                )
                require(
                    response.status_code == 200 and len(response.content) < 65536,
                    "oauth_discovery_failed",
                )
                data = response.json()
                require(
                    data["issuer"] == "https://platform.aileron-tech.com",
                    "oauth_issuer_mismatch",
                )
                require(
                    "S256" in data["code_challenge_methods_supported"],
                    "pkce_s256_missing",
                )
        self.record(
            "oauth_discovery",
            pkce="S256",
            authentication="preexisting reviewer OAuth access token; no browser-login claim",
        )
        legacy = await self.rpc(
            "initialize",
            {
                "protocolVersion": LEGACY,
                "clientInfo": {"name": "drawing-e2e", "version": "1"},
                "capabilities": {},
            },
            protocol=LEGACY,
        )
        require(
            legacy.status == 200 and not is_refused(legacy), "legacy_initialize_failed"
        )
        self.record("legacy_initialize", protocol=LEGACY)
        modern = await self.rpc("server/discover")
        require(
            modern.status == 200 and not is_refused(modern), "modern_discover_failed"
        )
        self.record("modern_discover", protocol=MODERN, mcp_method_forwarded=True)
        missing = await self.rpc("server/discover", omit_method=True)
        require(
            missing.status == 400
            and missing.body.get("error", {}).get("code") == -32020,
            "missing_method_not_rejected",
        )
        self.record("reject_missing_method", http_status=missing.status)
        tools = await self.rpc("tools/list")
        require(not is_refused(tools), "tool_inventory_failed")
        self.schemas = {tool["name"]: tool for tool in tools.body["result"]["tools"]}
        check_coverage(
            self.inventory.skills,
            tuple(self.schemas),
            tuple(self.scenarios["skills"]),
            tuple(self.scenarios["tools"]),
        )
        for tool in self.schemas.values():
            jsonschema.Draft202012Validator.check_schema(tool["inputSchema"])
        self.record("tool_inventory", tools=sorted(self.schemas), schemas_valid=True)

    # /* REQ-MCP-231: live drawing tools cover all result modes, pagination and URL, local, deletion and actual foreign-account boundaries */
    async def drawing(self) -> None:
        parsed = structured(
            await self.call(
                "parse_url",
                {"url": self.scenarios["fixture_url"], "size": 3000, "tiles": True},
            )
        )
        job = parsed["job"]["job_id"]
        require(
            parsed["job"]["status"] == "completed"
            and parsed["summary"]["page_count"] == 1,
            "parse_not_complete",
        )
        self.record("parse", job_id=job, page_count=1)
        state = structured(await self.call("get_job", {"job_id": job}))
        require(
            "expires_at" in json.dumps(state) and "completed" in json.dumps(state),
            "job_state_missing",
        )
        self.record("job", completed=True, expiry_present=True)
        for mode in ("labels", "index", "page_image", "page_svg", "tile_image"):
            arguments = {"job_id": job, "mode": mode}
            if mode == "labels":
                arguments["query"] = self.scenarios["expected_label"]
            if mode in ("page_image", "page_svg", "tile_image"):
                arguments["page"] = 0
            if mode == "tile_image":
                arguments.update(row=0, col=0)
            reply = await self.call("get_result", arguments)
            if mode == "labels":
                labels = structured(reply)["labels"]
                require(
                    any(
                        row["text"] == self.scenarios["expected_label"]
                        and row["page"] == 0
                        and all(key in row for key in ("x", "y"))
                        for row in labels
                    ),
                    "exact_native_label_missing",
                )
            elif mode in ("page_image", "tile_image"):
                images = [
                    row
                    for row in reply.body["result"]["content"]
                    if row.get("type") == "image"
                ]
                require(
                    bool(images)
                    and base64.b64decode(images[0]["data"]).startswith(
                        b"\x89PNG\r\n\x1a\n"
                    ),
                    "png_preview_missing",
                )
            elif mode == "page_svg":
                require(
                    ".svg" in json.dumps(structured(reply)), "svg_reference_missing"
                )
            else:
                require(bool(structured(reply)), "metadata_index_missing")
            self.record(
                mode,
                tool="get_result",
                output_schema_checked="outputSchema" in self.schemas["get_result"],
            )
        first = structured(
            await self.call("get_result", {"job_id": job, "mode": "labels", "limit": 1})
        )
        require(
            len(first["labels"]) == 1 and bool(first.get("next_cursor")),
            "pagination_cursor_missing",
        )
        second = structured(
            await self.call(
                "get_result",
                {
                    "job_id": job,
                    "mode": "labels",
                    "limit": 1,
                    "cursor": first["next_cursor"],
                },
            )
        )
        require(
            len(second["labels"]) == 1 and second["labels"] != first["labels"],
            "pagination_did_not_advance",
        )
        self.record("labels_pagination", cursor_advanced=True)
        for name, tool, args in (
            ("reject_local_path", "parse_url", {"url": "/etc/passwd"}),
            (
                "reject_private_url",
                "parse_url",
                {"url": "https://127.0.0.1/private.svg"},
            ),
            ("reject_http_url", "parse_url", {"url": "http://example.test/plan.svg"}),
            ("reject_unknown_job", "get_job", {"job_id": "job_0000000000000000"}),
            (
                "reject_page",
                "get_result",
                {"job_id": job, "mode": "page_image", "page": 9999},
            ),
            ("reject_local_tool", "parse_file", {"path": "/etc/passwd"}),
            ("reject_deletion", "delete_job", {"job_id": job}),
        ):
            reply = await self.call(tool, args, negative=True)
            self.record(name, rejected=True, http_status=reply.status)
        foreign = structured(
            await self.call(
                "parse_url", {"url": self.scenarios["fixture_url"]}, auth="admin"
            )
        )["job"]["job_id"]
        require(foreign != job, "foreign_job_must_be_distinct")
        for name, tool, args in (
            ("reject_foreign_job", "get_job", {"job_id": foreign}),
            (
                "reject_foreign_result",
                "get_result",
                {"job_id": foreign, "mode": "labels"},
            ),
        ):
            reply = await self.call(tool, args, negative=True)
            require(
                self.scenarios["expected_label"] not in json.dumps(reply.body),
                "foreign_data_exposed",
            )
            self.record(name, known_synthetic_foreign_job=foreign, rejected=True)

    # /* REQ-MCP-232: missing and invalid credentials are denied by the live hosted endpoint */
    async def negative_auth(self) -> None:
        for auth in ("none", "invalid"):
            reply = await self.rpc("tools/list", auth=auth)
            require(reply.status == 401, "authentication_not_rejected")
            self.record("reject_auth_" + auth, http_status=reply.status)

    # /* REQ-MCP-233: live hosted DWG and DXF parses match published synthetic file hashes and native labels */
    async def hosted_formats(self) -> None:
        for fixture in self.formats:
            extension = Path(fixture["file"]).suffix[1:]
            url = self.args.fixture_base_url.rstrip("/") + "/" + fixture["file"]
            parsed = structured(
                await self.call("parse_url", {"url": url, "size": 1500, "tiles": False})
            )
            job = parsed["job"]
            require(
                job["status"] == "completed" and job["sha256"] == fixture["sha256"],
                "hosted_format_hash_or_status",
            )
            labels = structured(
                await self.call(
                    "get_result", {"job_id": job["job_id"], "mode": "labels", "page": 0}
                )
            )
            require(
                any(
                    row["text"] == fixture["expected_label"] for row in labels["labels"]
                ),
                "hosted_format_label_missing",
            )
            self.record(
                "hosted_" + extension,
                job_id=job["job_id"],
                source_sha256=job["sha256"],
                native_label=True,
            )

    async def execute(self) -> None:
        self.package_contract()
        code, _ = await run_process(
            [
                sys.executable,
                "-m",
                "unittest",
                "discover",
                "-s",
                str(Path(__file__).parent),
            ],
            ROOT,
            timeout=30,
        )
        require(code == 0, "offline_harness_tests_failed")
        self.record("harness_deadlines_abort_cleanup", external_network=False)
        if not self.args.live:
            return
        require(
            self.args.token_file is not None and self.args.admin_key_file is not None,
            "live_requires_two_account_credentials",
        )
        self.token = read_secret(self.args.token_file, "access_token", service="cad")
        self.admin_key = read_secret(self.args.admin_key_file, "secret")
        fixtures = Fixtures(self.args, self.scenarios, self.record)
        fixtures.format_fixtures()
        self.formats = fixtures.formats
        await fixtures.cli()
        await self.negative_auth()
        await self.discovery()
        await self.drawing()
        await self.hosted_formats()
        passed = {row["case"] for row in self.receipts}
        mapped = {
            case
            for group in (self.scenarios["tools"], self.scenarios["skills"])
            for cases in group.values()
            for case in cases
        }
        require(mapped <= passed, "mapped_case_not_executed")


async def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", type=Path, required=True)
    parser.add_argument("--receipt", type=Path, required=True)
    parser.add_argument(
        "--live",
        action="store_true",
        help="Explicitly call the declared hosted endpoint and run the local CLI",
    )
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--token-file", type=Path)
    parser.add_argument("--admin-key-file", type=Path)
    parser.add_argument("--agent-report", type=Path)
    parser.add_argument("--fixtures-dir", type=Path)
    parser.add_argument("--fixture-base-url")
    parser.add_argument("--deadline", type=float, default=300)
    args = parser.parse_args()
    require(not args.receipt.exists(), "receipt_already_exists")
    runner = Runner(args)
    start = time.monotonic()
    status, error = "pass", ""
    try:
        require(0 < args.deadline <= 600, "deadline_out_of_range")
        async with asyncio.timeout(args.deadline):
            await runner.execute()
    except (
        Failure,
        TimeoutError,
        OSError,
        ValueError,
        KeyError,
        jsonschema.ValidationError,
    ) as failure:
        status = "fail"
        error = str(failure) if isinstance(failure, Failure) else type(failure).__name__
    report = {
        "schema_version": 1,
        "status": status,
        "scope": "live_protocol_and_cli"
        if args.live
        else "offline_harness_and_package",
        "error": error,
        "elapsed_seconds": round(time.monotonic() - start, 3),
        "package": asdict(runner.inventory),
        "cases": runner.receipts,
        "skill_case_mapping": runner.scenarios["skills"],
        "tool_case_mapping": runner.scenarios["tools"],
        "model_behavior": {
            "claimed_by_this_runner": False,
            "separate_report_sha256": hashlib.sha256(
                args.agent_report.read_bytes()
            ).hexdigest()
            if args.agent_report
            else None,
        },
        "limits": {
            "global_seconds": args.deadline,
            "http_seconds": "15/25/35/60 by operation",
            "http_bytes": 8388608,
            "process_output_bytes": 1048576,
            "automatic_retries": 0,
        },
    }
    args.receipt.parent.mkdir(parents=True, exist_ok=True)
    require(not args.receipt.exists(), "receipt_already_exists")
    args.receipt.write_text(json.dumps(report, indent=2) + "\n")
    print(
        json.dumps(
            {
                "status": status,
                "scope": report["scope"],
                "cases": len(runner.receipts),
                "error": error,
            }
        )
    )
    return 0 if status == "pass" else 1


if __name__ == "__main__":
    raise SystemExit(asyncio.run(main()))
