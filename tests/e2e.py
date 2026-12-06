#!/usr/bin/env python3
"""Verify and time the release client, real companion, and loopback T3 fixture."""

import argparse
import asyncio
from datetime import datetime, timezone
import json
import math
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

import loopback_fixture
from heavy_thread import MARKER
from rust_terminal import F2, ROOT, Terminal, private_json


STARTUP_PAIRS = 10
UPDATE_COUNT = 30


def client_profile(host, directory, environment_id="env-a"):
    config = directory / "environments.json"
    private_json(config, {"version": 1, "environments": [{
        "id": "fixture", "label": "Loopback fixture", "environmentId": environment_id,
        "node": shutil.which("node"), "adapter": str(ROOT / "adapter/main.mjs"),
        "hostConfig": str(host), "enabled": True,
    }]})
    return config


async def client_command(binary, *args, succeeds=True):
    child = await asyncio.create_subprocess_exec(
        str(binary), *map(str, args), stdin=asyncio.subprocess.DEVNULL,
        stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
    )
    try:
        stdout, stderr = await asyncio.wait_for(child.communicate(), timeout=25)
    except asyncio.TimeoutError:
        if child.returncode is None:
            child.kill()
        await child.wait()
        raise
    assert (child.returncode == 0) == succeeds, (
        f"Unexpected exit {child.returncode} for {args!r}\n{stdout!r}\n{stderr!r}"
    )
    return stdout.decode(), stderr.decode()


async def verify_cli(binary, host):
    config = client_profile(host, host.parent)
    state = host.parent / "rust-state.json"
    common = ("--config", config, "--state", state, "--env", "fixture")
    help_text, _ = await client_command(binary, "--help")
    assert "Read-only commands" in help_text, help_text
    inventory, _ = await client_command(binary, *common, "envs", "--json")
    assert [(env["id"], env["environmentId"]) for env in json.loads(inventory)] == [
        ("fixture", "env-a")
    ], inventory
    _, failure = await client_command(binary, *common, succeeds=False)
    assert "interactive mode requires a terminal" in failure, failure
    doctor, _ = await client_command(binary, *common, "doctor", "--json")
    health, = json.loads(doctor)
    assert health["ok"] and health["metadataRead"], health
    assert health["hello"]["environmentId"] == "env-a", health
    listing, _ = await client_command(binary, *common, "threads", "--json-envelope")
    envelope = json.loads(listing)
    assert (envelope["schemaVersion"], envelope["profileId"], envelope["environmentId"]) == (
        1, "fixture", "env-a"
    ), envelope
    assert {"thread-a", "idle-pin"} <= {row["id"] for row in envelope["page"]["threads"]}, envelope
    status, _ = await client_command(binary, *common, "status", "--thread", "thread-a")
    live = json.loads(status)
    assert live["hello"]["environmentId"] == "env-a", live
    assert live["view"]["metadata"]["threadId"] == "thread-a", live
    assert live["view"]["metadata"]["live"] and live["view"]["rows"] > 0, live
    assert not state.exists(), "A read-only command wrote client state"

    wrong_host = host.parent / "wrong-host.json"
    private_json(wrong_host, {**json.loads(host.read_text()), "environmentId": "wrong-env"})
    wrong_profile = client_profile(wrong_host, host.parent / "wrong", "wrong-env")
    rejected, _ = await client_command(
        binary, "--config", wrong_profile, "doctor", "--json", succeeds=False
    )
    check, = json.loads(rejected)
    assert check["ok"] is False and "configured T3 environment" in check["error"], check


async def wait_screen(terminal, marker):
    loop = asyncio.get_running_loop()
    shown = loop.create_future()

    def read_frame():
        if shown.done():
            return
        try:
            if not terminal.read_output():
                raise AssertionError(f"PTY closed waiting for {marker!r}\n{terminal.text}")
            if marker in terminal.text:
                shown.set_result(time.monotonic())
        except Exception as error:
            shown.set_exception(error)

    loop.add_reader(terminal.master, read_frame)
    try:
        return await asyncio.wait_for(shown, timeout=8)
    except asyncio.TimeoutError as error:
        raise AssertionError(f"Timed out waiting for {marker!r}\n{terminal.text}") from error
    finally:
        loop.remove_reader(terminal.master)


async def run_terminal(binary, config, fixture_state, item, broadcast, updates, *, heavy=False):
    subscribed = asyncio.get_running_loop().create_future()
    fixture_state["subscription_ready"] = subscribed
    trace = config.parent / "trace.txt"
    if heavy:
        trace.unlink(missing_ok=True)
    terminal = Terminal(binary, config, config.parent / "rust-state.json", columns=100, rows=32,
                        environment={"T3OXIDE_BENCH_TRACE": str(trace)} if heavy else None)
    try:
        frame = await wait_screen(terminal, "F1 Actions")
        # A PTY read can contain both the shell and the populated screen.
        populated = frame
        marker = MARKER if heavy else "Fixture response"
        if marker not in terminal.text:
            populated = await wait_screen(terminal, marker)
        connected = await asyncio.wait_for(subscribed, timeout=8)
        if heavy:
            async with asyncio.timeout(3):
                while not trace.exists() or "live " not in trace.read_text():
                    await asyncio.sleep(0.005)
        latencies = []
        for index in range(updates):
            marker = f"Fixture update {index + 1:02}"
            item["text"] = marker
            start = time.monotonic()
            await broadcast("turn-item.updated", item)
            latencies.append((await wait_screen(terminal, marker) - start) * 1000)
    finally:
        exit_code = terminal.close()
    assert exit_code == 0, f"Client failed to exit cleanly\n{terminal.text}"
    timings = {
        "first_frame_ms": (frame - terminal.started) * 1000,
        "connect_ms": (connected - terminal.started) * 1000,
        "first_populated_frame_ms": (populated - terminal.started) * 1000,
    }
    if heavy:
        records = {name: list(map(int, values))
                   for name, *values in map(str.split, trace.read_text().splitlines())}
        snapshot_bytes, parse_ns = records["snapshot"]
        wire_bytes, transcript_bytes = records["live"]
        draw_ns, = records["draw"]
        timings.update(snapshot_bytes=snapshot_bytes, open_wire_bytes=wire_bytes,
                       open_transcript_bytes=transcript_bytes, initial_parse_ms=parse_ns / 1e6,
                       initial_draw_ms=draw_ns / 1e6, parse_plus_draw_ms=(parse_ns + draw_ns) / 1e6)
    return timings, latencies


def summarize(samples):
    ordered = sorted(samples)
    return {
        "samples": len(samples),
        "median_ms": round(statistics.median(ordered), 3),
        "p95_ms": round(ordered[math.ceil(0.95 * len(ordered)) - 1], 3),
    }


def benchmark_metadata(binary):
    def output(*args):
        return subprocess.check_output(args, cwd=ROOT, text=True).strip()

    machine = platform.machine()
    if sys.platform == "darwin":
        machine += " " + output("sysctl", "-n", "hw.model")
    return {
        "date_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "machine": machine,
        "os": platform.platform(),
        "commit": output("git", "rev-parse", "HEAD"),
        "tracked_changes": bool(output("git", "status", "--porcelain", "--untracked-files=no")),
        "rustc": output("rustc", "--version"),
        "node": output("node", "--version"),
        "python": platform.python_version(),
        "release_binary_bytes": binary.stat().st_size,
        "adapter_modules_bytes": sum(file.stat().st_size for file in (ROOT / "adapter").glob("*.mjs")),
    }


async def benchmark(binary, host, fixture_state, item, broadcast, *, heavy=False):
    samples = {"cold": [], "warm": []}
    for pair in range(STARTUP_PAIRS):
        config = client_profile(host, host.parent / f"pair-{pair}")
        cold, _ = await run_terminal(binary, config, fixture_state, item, broadcast, 0, heavy=heavy)
        assert (config.parent / "rust-state.json").is_file(), "Cold launch left no state for the warm launch"
        warm, updates = await run_terminal(
            binary, config, fixture_state, item, broadcast,
            UPDATE_COUNT if pair == STARTUP_PAIRS - 1 else 0, heavy=heavy,
        )
        samples["cold"].append(cold)
        samples["warm"].append(warm)
    result = {
        **{phase: {metric: summarize([run[metric] for run in runs]) if metric.endswith("_ms")
                   else sorted(set(run[metric] for run in runs)) for metric in runs[0]}
           for phase, runs in samples.items()},
        "native_update_to_frame": summarize(updates),
    }
    if heavy:
        thread = fixture_state["heavy_thread"]
        result.update(fixture_items=len(thread.rows), fixture_turn_rows_bytes=thread.full_bytes,
                      native_window_items=fixture_state["native_window_items"],
                      native_snapshot_bytes=sorted(set(fixture_state["bounded_sizes"])))
    return result


def isolated_environment(home):
    # Keep dashboard and clipboard paths away from the invoking user's accounts.
    for name in (
        "GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN",
        "REX_BIN_DIR", "REX_BLOCK", "REX_CLIENT", "REX_HOME", "REX_SERVER", "REX_SESSION",
        "REX_WINDOW", "T3OXIDE_GITHUB_REPO", "T3OXIDE_HUB_ROUTING",
    ):
        os.environ.pop(name, None)
    os.environ.update({
        "HOME": str(home), "XDG_CONFIG_HOME": str(home / "config"),
        "XDG_DATA_HOME": str(home / "data"), "XDG_STATE_HOME": str(home / "state"),
        "GH_CONFIG_DIR": str(home / "gh"), "GH_NO_UPDATE_NOTIFIER": "1",
    })


async def verify_heavy_terminal(binary, host):
    config = client_profile(host, host.parent / "pty-heavy")
    terminal = Terminal(binary, config, config.parent / "rust-state.json", columns=100, rows=32)
    try:
        await wait_screen(terminal, MARKER)
        await wait_screen(terminal, "Needs you")
        os.write(terminal.master, F2)
        await wait_screen(terminal, "Approve fixture?")
        await wait_screen(terminal, "Which fixture group should run next?")
    finally:
        assert terminal.close() == 0, terminal.text


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["verify", "benchmark"])
    parser.add_argument("binary", type=Path)
    parser.add_argument("--heavy", action="store_true")
    args = parser.parse_args()
    if args.heavy and args.mode != "benchmark":
        parser.error("--heavy selects the benchmark workload")
    binary = args.binary.resolve(strict=True)
    metadata = benchmark_metadata(binary) if args.mode == "benchmark" else {}

    async def exercise(host, state, projection, broadcast):
        version, _ = await client_command(binary, "--version")
        assert version.startswith("t3oxide ") and "Rust / SLT" in version, version
        item = projection["visibleTurnItems"][-1 if args.heavy else 0]["item"]
        if args.mode == "benchmark":
            result = await benchmark(binary, host, state, item, broadcast, heavy=args.heavy)
            return {**metadata, "version": version.strip(), **result}
        await verify_cli(binary, host)
        config = client_profile(host, host.parent / "pty")
        await run_terminal(binary, config, state, item, broadcast, 1)
        assert state["acks"] > 0 and state["effects"] == 0, state

    with tempfile.TemporaryDirectory(prefix="t3oxide-e2e-") as directory:
        isolated_environment(Path(directory))
        result = asyncio.run(loopback_fixture.run_fixture(exercise, heavy=args.heavy))
        if args.mode == "benchmark":
            print(json.dumps(result, indent=2))
        else:
            print("Release startup, headless reads, identity rejection, and PTY snapshot/delta passed.", flush=True)
            asyncio.run(loopback_fixture.run_fixture())
            asyncio.run(loopback_fixture.run_fixture(heavy=True))
            async def heavy_terminal(host, *_):
                await verify_heavy_terminal(binary, host)
            asyncio.run(loopback_fixture.run_fixture(heavy_terminal, heavy=True))
            print("Heavy transcript, earlier history, and pending offers passed.", flush=True)
            subprocess.run([sys.executable, "-B", ROOT / "tests/slt_terminal.py",
                            "--binary", binary], check=True)


if __name__ == "__main__":
    main()
