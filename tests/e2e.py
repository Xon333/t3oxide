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
from rust_terminal import ROOT, Terminal, private_json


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


async def run_terminal(binary, config, fixture_state, item, broadcast, updates):
    subscribed = asyncio.get_running_loop().create_future()
    fixture_state["subscription_ready"] = subscribed
    terminal = Terminal(binary, config, config.parent / "rust-state.json", columns=100, rows=32)
    try:
        frame = await wait_screen(terminal, "F1 Actions")
        # A PTY read can contain both the shell and the populated screen.
        populated = frame
        if "Fixture response" not in terminal.text:
            populated = await wait_screen(terminal, "Fixture response")
        connected = await asyncio.wait_for(subscribed, timeout=8)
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
    return {
        "first_frame_ms": (frame - terminal.started) * 1000,
        "connect_ms": (connected - terminal.started) * 1000,
        "first_populated_frame_ms": (populated - terminal.started) * 1000,
    }, latencies


def context_switches(pid):
    tasks = list(Path(f"/proc/{pid}/task").iterdir())
    counts = {}
    children = set()
    for task in tasks:
        status = dict(line.split(":", 1) for line in (task / "status").read_text().splitlines())
        counts[int(task.name)] = tuple(int(status[key]) for key in (
            "voluntary_ctxt_switches", "nonvoluntary_ctxt_switches"
        ))
        children.update(map(int, (task / "children").read_text().split()))
    return counts, children


def idle_delta(before, after):
    assert before.keys() == after.keys(), "Threads changed during the idle window"
    return dict(zip(("voluntary", "involuntary"),
                    (sum(after[tid][index] - counts[index] for tid, counts in before.items())
                     for index in range(2))))


async def idle_check(binary, host, fixture_state, item, broadcast, *, enforce):
    subscribed = asyncio.get_running_loop().create_future()
    fixture_state["subscription_ready"] = subscribed
    config = client_profile(host, host.parent / "idle")
    state = config.parent / "rust-state.json"
    terminal = Terminal(binary, config, state, columns=100, rows=32)
    loop = asyncio.get_running_loop()
    try:
        await wait_screen(terminal, "Fixture response")
        await asyncio.wait_for(subscribed, timeout=8)

        loop.add_reader(terminal.master, terminal.read_output)
        try:
            # Let the initial ACK, layout follow-up, and startup data settle.
            await asyncio.sleep(0.5)
            output_before = terminal.bytes
            if sys.platform == "linux":
                pid = terminal.process.pid
                before, children = context_switches(pid)
                assert children, "The real companion did not stay connected"
                companion_before = {child: context_switches(child)[0] for child in children}
                start = time.monotonic()
            await asyncio.sleep(5)
            if sys.platform == "linux":
                elapsed = time.monotonic() - start
                after, live_children = context_switches(pid)
                assert live_children == children, "Companions changed during the idle window"
                client = idle_delta(before, after)
                companions = [idle_delta(counts, context_switches(child)[0])
                              for child, counts in companion_before.items()]
                result = {
                    "seconds": round(elapsed, 6),
                    "client": client,
                    "companions": {key: sum(delta[key] for delta in companions) for key in client},
                    "client_switches_per_second": round(sum(client.values()) / elapsed, 3),
                    "pty_bytes": terminal.bytes - output_before,
                }
                print(json.dumps(result), flush=True)
                if enforce:
                    assert sum(client.values()) / elapsed < 25, result
            if enforce:
                assert terminal.bytes == output_before, "The idle terminal wrote output"
        finally:
            loop.remove_reader(terminal.master)

        # A parked loop must still wake for native data and terminal input.
        item["text"] = "Update after idle"
        await broadcast("turn-item.updated", item)
        await wait_screen(terminal, "Update after idle")
        draft = "draft after idle"
        os.write(terminal.master, draft.encode())
        await wait_screen(terminal, draft)
        # Observe the debounce before exit can flush the draft itself.
        deadline = time.monotonic() + 2
        while not state.exists() or draft not in state.read_text():
            assert time.monotonic() < deadline, "Draft deadline did not wake the idle loop"
            await asyncio.sleep(0.025)
    finally:
        exit_code = terminal.close()
    assert exit_code == 0, f"Client failed to exit cleanly\n{terminal.text}"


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


async def benchmark(binary, host, fixture_state, item, broadcast):
    samples = {"cold": [], "warm": []}
    for pair in range(STARTUP_PAIRS):
        config = client_profile(host, host.parent / f"pair-{pair}")
        cold, _ = await run_terminal(binary, config, fixture_state, item, broadcast, 0)
        assert (config.parent / "rust-state.json").is_file(), "Cold launch left no state for the warm launch"
        warm, updates = await run_terminal(
            binary, config, fixture_state, item, broadcast,
            UPDATE_COUNT if pair == STARTUP_PAIRS - 1 else 0,
        )
        samples["cold"].append(cold)
        samples["warm"].append(warm)
    return {
        **{phase: {metric: summarize([run[metric] for run in runs]) for metric in runs[0]}
           for phase, runs in samples.items()},
        "native_update_to_frame": summarize(updates),
    }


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["verify", "benchmark", "idle"])
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    metadata = benchmark_metadata(binary) if args.mode == "benchmark" else {}

    async def exercise(host, state, projection, broadcast):
        version, _ = await client_command(binary, "--version")
        assert version.startswith("t3oxide ") and "Rust / SLT" in version, version
        item = projection["visibleTurnItems"][0]["item"]
        if args.mode == "benchmark":
            result = await benchmark(binary, host, state, item, broadcast)
            return {**metadata, "version": version.strip(), **result}
        await verify_cli(binary, host)
        config = client_profile(host, host.parent / "pty")
        await run_terminal(binary, config, state, item, broadcast, 1)
        assert state["acks"] > 0 and state["effects"] == 0, state

    async def idle(host, state, projection, broadcast):
        await idle_check(binary, host, state, projection["visibleTurnItems"][0]["item"],
                         broadcast, enforce=args.mode == "verify")

    with tempfile.TemporaryDirectory(prefix="t3oxide-e2e-") as directory:
        isolated_environment(Path(directory))
        if args.mode == "idle":
            asyncio.run(loopback_fixture.run_fixture(idle, idle=True))
            return
        result = asyncio.run(loopback_fixture.run_fixture(exercise))
        if args.mode == "benchmark":
            print(json.dumps(result, indent=2))
        else:
            print("Release startup, headless reads, identity rejection, and PTY snapshot/delta passed.", flush=True)
            asyncio.run(loopback_fixture.run_fixture(idle, idle=True))
            asyncio.run(loopback_fixture.run_fixture())
            subprocess.run([sys.executable, "-B", ROOT / "tests/slt_terminal.py",
                            "--binary", binary], check=True)


if __name__ == "__main__":
    main()
