"""Offline E2E-driver contract checks; no external service is contacted."""

import asyncio
import json
import os
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

from core import Failure, check_coverage, inspect_package, post_rpc, run_process


class HarnessTest(unittest.IsolatedAsyncioTestCase):
    # /* REQ-MCP-234: the requirement generator includes Rust and Python acceptance cases without dropping either language */
    async def test_requirement_generator_registers_both_languages(self):
        generator = Path(__file__).resolve().parents[2] / "scripts/gen_requirements.py"
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "tests/e2e").mkdir(parents=True)
            (root / "docs").mkdir()
            (root / "tests/mcp_fixture.rs").write_text(
                "/* REQ-MCP-001: Rust fixture */\n#[test]\nfn rust_case() {}\n"
            )
            (root / "tests/e2e/test_fixture.py").write_text(
                "# /* REQ-MCP-220: Python fixture */\nasync def python_case(): pass\n"
            )
            code, _ = await run_process(
                [sys.executable, str(generator)], root, timeout=5
            )
            self.assertEqual(code, 0)
            register = (root / "docs/requirements.md").read_text()
            self.assertIn("mcp_fixture.rs::rust_case", register)
            self.assertIn("test_fixture.py::python_case", register)

    # /* REQ-MCP-220: missing declared skill or tool coverage fails before live execution */
    def test_inventory_requires_every_declared_skill_and_tool(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "plugin.zip"
            manifest = {
                "name": "fixture",
                "version": "1",
                "skills": "./skills/",
                "mcpServers": "./.mcp.json",
            }
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr(".codex-plugin/plugin.json", json.dumps(manifest))
                archive.writestr(
                    ".mcp.json",
                    json.dumps(
                        {"mcpServers": {"draw": {"url": "https://example.test/mcp"}}}
                    ),
                )
                archive.writestr(
                    "skills/setup/SKILL.md", "---\nname: setup\n---\nFixture"
                )
            inventory = inspect_package(path)
            self.assertEqual(inventory.skills, ("setup",))
            self.assertEqual(len(inventory.sha256), 64)
            check_coverage(inventory.skills, ("parse",), ("setup",), ("parse",))
            with self.assertRaisesRegex(
                Failure, "^declared_inventory_case_mapping_mismatch$"
            ):
                check_coverage(inventory.skills, ("parse",), (), ("parse",))
            with self.assertRaisesRegex(
                Failure, "^declared_inventory_case_mapping_mismatch$"
            ):
                check_coverage(
                    inventory.skills, ("parse", "new_tool"), ("setup",), ("parse",)
                )

    # /* REQ-MCP-221: a total HTTP deadline interrupts endless SSE heartbeats and closes its connection */
    async def test_heartbeats_do_not_extend_total_deadline(self):
        closed = asyncio.Event()

        async def handler(reader, writer):
            try:
                await reader.readuntil(b"\r\n\r\n")
                writer.write(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
                )
                await writer.drain()
                for _ in range(100):
                    writer.write(b": keep-alive\n\n")
                    await writer.drain()
                    await asyncio.sleep(0.02)
            except (ConnectionError, asyncio.IncompleteReadError):
                pass
            finally:
                writer.close()
                try:
                    await writer.wait_closed()
                except ConnectionError:
                    closed.set()  # The expected timeout closed this socket.
                finally:
                    closed.set()

        server = await asyncio.start_server(handler, "127.0.0.1", 0)
        try:
            url = f"http://127.0.0.1:{server.sockets[0].getsockname()[1]}"
            with self.assertRaisesRegex(Failure, "^http_total_timeout$"):
                await post_rpc(url, {}, {"id": 1}, timeout=0.15)
            await asyncio.wait_for(closed.wait(), 2)
        finally:
            server.close()
            await server.wait_closed()

    # /* REQ-MCP-222: cancelling an HTTP request closes it without leaving a pending request */
    async def test_client_abort_closes_the_connection(self):
        closed = asyncio.Event()

        async def handler(reader, writer):
            try:
                await reader.readuntil(b"\r\n\r\n")
                await reader.read()
            finally:
                writer.close()
                await writer.wait_closed()
                closed.set()

        server = await asyncio.start_server(handler, "127.0.0.1", 0)
        try:
            url = f"http://127.0.0.1:{server.sockets[0].getsockname()[1]}"
            task = asyncio.create_task(post_rpc(url, {}, {"id": 1}, timeout=5))
            await asyncio.sleep(0.1)
            task.cancel()
            with self.assertRaises(asyncio.CancelledError):
                await task
            await asyncio.wait_for(closed.wait(), 2)
        finally:
            server.close()
            await server.wait_closed()

    # /* REQ-MCP-223: timed out CLI process groups are terminated and reaped */
    async def test_process_timeout_reaps_owned_child(self):
        with tempfile.TemporaryDirectory() as folder:
            marker = Path(folder) / "pid"
            program = f"import os,time,pathlib;pathlib.Path({str(marker)!r}).write_text(str(os.getpid()));time.sleep(30)"
            with self.assertRaisesRegex(Failure, "^process_total_timeout$"):
                await run_process(
                    [sys.executable, "-c", program], Path(folder), timeout=0.2
                )
            pid = int(marker.read_text())
            with self.assertRaises(ProcessLookupError):
                os.kill(pid, 0)

    # /* REQ-MCP-224: excessive process output is bounded and terminated */
    async def test_process_output_limit_is_enforced(self):
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaisesRegex(Failure, "^process_output_limit$"):
                await run_process(
                    [sys.executable, "-c", "print('x'*20000)"],
                    Path(folder),
                    timeout=2,
                    limit=1024,
                )

    # /* REQ-MCP-235: cleanup drains a full stdout pipe after termination instead of hanging in process wait */
    async def test_large_output_cleanup_cannot_hang(self):
        launch = asyncio.create_subprocess_exec

        async def filled_pipe(*args, **kwargs):
            process = await launch(*args, **kwargs)
            await asyncio.sleep(
                0.1
            )  # Fill the real pipe before the adapter starts reading.
            return process

        with tempfile.TemporaryDirectory() as folder:
            with (
                self.assertRaisesRegex(Failure, "^process_output_limit$"),
                mock.patch("core.asyncio.create_subprocess_exec", filled_pipe),
            ):
                await asyncio.wait_for(
                    run_process(
                        [sys.executable, "-c", "print('x'*10000000)"],
                        Path(folder),
                        timeout=1,
                        limit=1024,
                    ),
                    timeout=2,
                )

    # /* REQ-MCP-226: timeout kills running descendants as well as the direct CLI child */
    async def test_process_timeout_kills_descendants(self):
        with tempfile.TemporaryDirectory() as folder:
            marker = Path(folder) / "descendant"
            child = "import time;time.sleep(30)"
            program = (
                "import subprocess,sys,time,pathlib;"
                f"p=subprocess.Popen([sys.executable,'-c',{child!r}]);"
                f"pathlib.Path({str(marker)!r}).write_text(str(p.pid));time.sleep(30)"
            )
            with self.assertRaisesRegex(Failure, "^process_total_timeout$"):
                await run_process(
                    [sys.executable, "-c", program], Path(folder), timeout=0.5
                )
            pid = marker.read_text()
            _, status = await run_process(
                ["ps", "-o", "stat=", "-p", pid], Path(folder), timeout=2
            )
            self.assertTrue(
                not status.strip() or status.strip().startswith(b"Z"), status
            )

    # /* REQ-MCP-225: oversized HTTP replies fail explicitly */
    async def test_http_size_limit_and_response_shape(self):
        async def handler(reader, writer):
            await reader.readuntil(b"\r\n\r\n")
            writer.write(
                b"HTTP/1.1 200 OK\r\nContent-Length: 5000\r\nConnection: close\r\n\r\n"
                + b"x" * 5000
            )
            await writer.drain()
            writer.close()
            await writer.wait_closed()

        server = await asyncio.start_server(handler, "127.0.0.1", 0)
        try:
            url = f"http://127.0.0.1:{server.sockets[0].getsockname()[1]}"
            with self.assertRaisesRegex(Failure, "^http_response_limit$"):
                await post_rpc(url, {}, {"id": 1}, timeout=2, limit=1000)
        finally:
            server.close()
            await server.wait_closed()


if __name__ == "__main__":
    unittest.main()
