#!/usr/bin/env python3
"""Focused SLT runtime checks through PTY bytes and the real adapter fixture.

No installed T3 service, credentials, launcher or Rex configuration is accessed.
Run with uv run --no-project --with-requirements tests/requirements-pty.txt
python tests/slt_terminal.py --binary target/debug/t3oxide.
"""
import argparse
import base64
import json
import os
import re
import shlex
from pathlib import Path
import tempfile
import time
from unittest.mock import patch

from rust_terminal import DOWN, ENTER, ESC, Terminal, fixture, native_payloads, private_json, wait_file

CTRL_ENTER = b"\x1b[13;5:1u\x1b[13;5:3u"


def draft_key(environment, thread):
    return json.dumps([environment, thread], ensure_ascii=False, separators=(",", ":"))


def saved_operation(state, thread="thread-a", *, environment="fixture-env", lane="pending"):
    return next((record for record in state.get(lane, {}).values()
                 if record["environmentId"] == environment and record["threadId"] == thread), None)


def slash_identity_recovery(binary, directory):
    first = fixture(directory / "slash-first", stream=False, environment_id="a/b", extraThreadId="c")
    second = fixture(directory / "slash-second", stream=False, environment_id="a", extraThreadId="b/c")
    profiles = []
    for paths, profile in [(first, "first"), (second, "second")]:
        environment = json.loads(paths["config"].read_text())["environments"][0]
        profiles.append({**environment, "id": profile, "label": f"{profile} fixture"})
    private_json(first["config"], {"version": 1, "environments": profiles})
    original = "Original draft · 日本語\nSecond line"
    private_json(first["state"], {"drafts": {"a/b/c": original}, "pending": {}})

    for profile, environment, thread, draft in [
        ("first", "a/b", "c", "Draft for first source"),
        ("second", "a", "b/c", "Draft for second source"),
    ]:
        terminal = Terminal(binary, first["config"], first["state"], thread=thread, profile=profile)
        try:
            terminal.wait("Ready for review")
            assert "Original draft" not in terminal.text
            if profile == "first":
                terminal.send(b"\x10recover\r")
                terminal.wait("Unassigned · Draft")
                click(terminal, "Unassigned · Draft", last=True)
                terminal.wait("Copy saved text")
                click(terminal, "Copy saved text")
                expected = b"\x1b]52;c;" + base64.b64encode(original.encode())
                terminal.wait_bytes(expected)
            click_composer(terminal)
            terminal.paste(draft)
            wait_file(terminal, first["state"], lambda saved:
                      saved.get("drafts", {}).get(draft_key(environment, thread)) == draft)
            assert terminal.close() == 0
        finally:
            terminal.close()

    resumed = Terminal(binary, first["config"], first["state"], thread="c", profile="first")
    try:
        resumed.wait("Draft for first source")
        saved = json.loads(first["state"].read_text())
        assert saved["drafts"][draft_key("a", "b/c")] == "Draft for second source"
        assert saved["unboundLegacyThreadState"]["drafts"]["a/b/c"] == original
        assert not saved["pending"] and not native_payloads(first) and not native_payloads(second)
        assert resumed.close() == 0
    finally:
        resumed.close()
    return ["slash-containing identities retain separate drafts after restart and ambiguous legacy text can be copied from Recovery"]


def ordered_sends(binary, directory):
    checks = []
    for outcome, options in [("accepted", {}), ("rejected", {"rejectSend": True}),
                             ("uncertain", {"dropAckOnce": True})]:
        paths = fixture(directory / outcome, stream=False, ackDelayMs=1200, **options)
        terminal = Terminal(binary, paths["config"], paths["state"], columns=86, rows=31)
        try:
            terminal.wait("Ready for review")
            # One PTY write: preceding edits, activation Press/Release, next draft.
            terminal.send(b"first" + CTRL_ENTER + b"second", settle=0.3)
            saved = wait_file(terminal, paths["state"], lambda value:
                              value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == "second")
            original = saved_operation(saved)
            assert original["message"] == "first" and original["threadId"] == "thread-a", original
            assert original["environmentId"] == "fixture-env" and original["op"] == "send"
            assert any(row["kind"] == "attempt" and row["text"] == "first" and
                       row["environment"] == "fixture-env" and row["thread"] == "thread-a"
                       for row in saved["promptHistory"])
            if outcome == "uncertain":
                wait_file(terminal, paths["native"], lambda value: value.get("dropped"))
                terminal.wait("Unconfirmed")
                saved = json.loads(paths["state"].read_text())
                assert saved_operation(saved) == original
            else:
                if outcome == "rejected":
                    terminal.wait("Fixture rejected this exact send.")
                saved = wait_file(terminal, paths["state"], lambda value: not value.get("pending"))
            assert saved["drafts"][draft_key("fixture-env", "thread-a")] == "second", saved
            payloads = native_payloads(paths)
            assert len(payloads) == 1 and payloads[0]["text"] == "first", payloads
            assert payloads[0]["commandId"] == original["id"]
            effects = json.loads(paths["native"].read_text())["effects"] if paths["native"].exists() else 0
            assert effects == (0 if outcome == "rejected" else 1)
            assert terminal.close() == 0
        finally:
            terminal.close()
        resumed = Terminal(binary, paths["config"], paths["state"], columns=86, rows=31)
        try:
            resumed.wait("second")
            resumed.pump(0.2)
            assert len(native_payloads(paths)) == 1, "restart never retries a mutation"
            if outcome == "uncertain":
                assert saved_operation(json.loads(paths["state"].read_text())) == original
            assert resumed.close() == 0
        finally:
            resumed.close()
        checks.append(f"single-batch first/send/second retains exact source/operation and next draft under delayed {outcome} result and restart")
    return checks


def commands_pointer_and_copy(binary, directory):
    paths = fixture(directory / "ordered-ui", stream=False, ackDelayMs=600)
    terminal = Terminal(binary, paths["config"], paths["state"], columns=86, rows=31)
    try:
        terminal.wait("Ready for review")
        terminal.wait("F3 Threads")
        assert "PROJECTS" not in terminal.text
        terminal.send(F3)
        for label in ["F3 Hide Threads", "PROJECTS", "F1 Actions", "Stop"]:
            terminal.wait(label)
        terminal.send(F3)
        terminal.wait("F3 Threads")
        assert "PROJECTS" not in terminal.text
        terminal.resize(54, 23)
        terminal.send(F3)
        terminal.wait("PROJECTS")
        terminal.send(F3)
        terminal.wait("Ready for review")
        assert "PROJECTS" not in terminal.text
        terminal.resize(86, 31)
        for label, color in [("F1 Actions", "brightcyan"), ("fixture-model", "brightmagenta"),
                             ("medium", "brightblue"), ("Delivery · Auto", "brightblue"),
                             ("Stop", "brightred")]:
            terminal.wait(label)
            assert f"[ {label} ]" not in terminal.text
            row, column = next((row, line.index(label)) for row, line in enumerate(terminal.lines)
                               if label in line)
            cells = terminal.screen.buffer[row]
            caption = column
            if label == "F1 Actions":
                assert cells[column].fg == "white" and cells[column].bg == "default"
                caption += len("F1 ")
            assert cells[caption].fg == color, (label, cells[caption])
            for edge in (column - 1, column + len(label)):
                assert cells[edge].data == " " and cells[edge].bg == "default"
        row = composer_row(terminal)
        for y in range(row - 1, row + 2):
            assert all(terminal.screen.buffer[y][x].bg == "default"
                       for x in range(terminal.columns)), terminal.text
        footer = terminal.screen.buffer[row + 2]
        assert all(footer[x].bg == "default" for x in range(terminal.columns)), terminal.text
        row = next(row for row, line in enumerate(terminal.lines) if "Inspect Active implementation." in line)
        column = terminal.lines[row].index("Inspect Active implementation.")
        assert terminal.screen.buffer[row][column].bg == "default"
        assert terminal.screen.buffer[row][column - 2].data == "▎"
        assert terminal.screen.buffer[row][column - 2].fg == "brightcyan"
        assert terminal.screen.buffer[row][column - 3].bg == "default"
        right = column + len("Inspect Active implementation.")
        assert terminal.screen.buffer[row][right].bg == "default"
        assert terminal.screen.buffer[row][right + 1].bg == "default"
        click(terminal, " fixture-model ")
        terminal.wait("Reasoning: Medium")
        terminal.send(ESC)
        click(terminal, " medium ")
        terminal.wait("Effort")
        terminal.send(ESC)
        click(terminal, " Delivery · Auto ")
        terminal.wait("Native automatic delivery")
        terminal.send(DOWN + ENTER)
        terminal.wait(" Delivery · Queue ")
        click(terminal, " Delivery · Queue ")
        terminal.wait("Native automatic delivery")
        terminal.send(ENTER)
        terminal.wait(" Delivery · Auto ")
        assert not native_payloads(paths), "opening settings and changing delivery must not send a draft"
        terminal.command("env")
        terminal.wait("Environment scope")
        terminal.wait("All environments")
        terminal.wait("Fixture host")
        assert "Unknown action" not in terminal.text
        assert not native_payloads(paths), "environment browsing cannot dispatch a mutation"
        terminal.send(b"\x1b[B\r")
        terminal.wait("Browsing Fixture host")
        terminal.send(b"\x10editor-keys\r")
        terminal.wait("Editor keys")
        saved = json.loads(paths["state"].read_text())
        assert not saved.get("drafts", {}).get(draft_key("fixture-env", "thread-a"), ""), "palette query must not enter the prompt draft"
        assert not native_payloads(paths)
        terminal.send(ESC)
        terminal.send(b"/help\r")
        terminal.wait("Keyboard shortcuts")
        terminal.send(ESC)
        saved = wait_file(terminal, paths["state"], lambda value:
                          value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == "/help")
        assert not saved.get("pending") and not native_payloads(paths)
        # Forwarded Control Press+Release must reach a selected focused textarea.
        click_composer(terminal)
        terminal.send(b"\x1b[97;5:1u\x1b[97;5:3u\x1b[99;5:1u\x1b[99;5:3u")
        assert terminal.process.poll() is None
        expected = b"\x1b]52;c;" + base64.b64encode(b"/help")
        terminal.wait_bytes(expected)
        terminal.send(b"\x7f")
        terminal.send(b"\x03")  # No selection: no copied text and no reader-level exit.
        assert terminal.process.poll() is None
        # The compact composer retains exact edit/send/tail ordering without a Send button.
        terminal.send(b"mouse-first" + CTRL_ENTER + b"mouse-next", settle=0.3)
        saved = wait_file(terminal, paths["state"], lambda value:
                          value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == "mouse-next")
        assert saved_operation(saved)["message"] == "mouse-first"
        wait_file(terminal, paths["state"], lambda value: not value.get("pending"))
        assert [row["text"] for row in native_payloads(paths)] == ["mouse-first"]
        terminal.resize(140, 38)
        terminal.wait("mouse-next")
        terminal.resize(80, 31)
        terminal.wait("Stop")
        terminal.resize(86, 31)
        click(terminal, " F1 Actions ")
        terminal.send(b"command\r")
        terminal.wait("Continue")
        terminal.send(b"layout\r")
        terminal.wait("Unknown action /layout")
        assert "Workspace layout" not in terminal.text
        terminal.send(ESC)
        # Exact text before modal save; tail is routed to the next prompt draft.
        click(terminal, "Actions")
        terminal.send(b"command\r")
        terminal.wait("Continue")
        terminal.send(b"latest\x1dTAIL", settle=0.4)
        saved = wait_file(terminal, paths["state"], lambda value:
                          value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == "mouse-nextTAIL")
        assert len(native_payloads(paths)) == 1
        assert "Unknown action" not in terminal.text
        click(terminal, "Actions")
        terminal.send(b"command\r")
        terminal.wait("Continue")
        matches = [(line.index("Continue") + 1, row + 1) for row, line in enumerate(terminal.lines) if "Continue" in line]
        x, y = matches[-1]
        pointer = f"\x1b[<0;{x};{y}M\x1b[<0;{x};{y}m".encode()
        terminal.send(b"latest" + pointer + b"POINTERTAIL", settle=0.4)
        wait_file(terminal, paths["state"], lambda value:
                  value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == "mouse-nextTAILPOINTERTAIL")
        assert "Unknown action" not in terminal.text and len(native_payloads(paths)) == 1
        assert terminal.close() == 0
    finally:
        terminal.close()
    return ["padded controls retain color and transparent gaps; settings open without sending",
            "searchable environment scope opens without dispatching a mutation",
            "batched command Enter consumes without newline/send; compact controls and draft survive resize",
            "SLT keeps responsive panes and rejects the retired /layout command",
            "batched Ctrl+P/editor-keys/Enter opens compact key reference without changing draft",
            "focused Control select-all/copy Press+Release emits exact clipboard text; unselected Ctrl+C cannot exit",
            "send chord and pointer modal Continue retain exact edit/save/tail ordering"]


PROMPT_GLYPH = "❯"
F3 = b"\x1bOR"


def composer_row(terminal):
    terminal.wait(PROMPT_GLYPH)
    return next(row for row, line in enumerate(terminal.lines) if PROMPT_GLYPH in line)


def click_composer(terminal):
    row = composer_row(terminal)
    terminal.click(terminal.lines[row].index(PROMPT_GLYPH) + 3, row + 1)


def click(terminal, label, last=False):
    terminal.wait(label)
    matches = [(line.index(label) + 1, row + 1) for row, line in enumerate(terminal.lines) if label in line]
    assert matches, f"No rendered target {label!r}"
    terminal.click(*(matches[-1] if last else matches[0]))


def run(binary, directory):
    paths = fixture(directory / "runtime", stream=False)
    terminal = Terminal(binary, paths["config"], paths["state"])
    draft = "/help stays literal · café 日本語\nsecond line"
    try:
        terminal.wait("Ready for review")
        terminal.wait_bytes(b"\x1b]7501;state=working:")
        terminal.paste(draft.split("\n")[0])
        terminal.send(ENTER)
        terminal.paste("second line")
        saved = wait_file(terminal, paths["state"], lambda value: value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == draft)
        assert not saved.get("pending")
        assert not native_payloads(paths)
        status_start = len(terminal.raw)
        terminal.send(F3)
        click(terminal, "▸ PROJECTS")
        click(terminal, "Finished refactor")
        terminal.wait("Inspect Finished refactor")
        terminal.wait_bytes(b"\x1b]7501;state=done:", since=status_start)
        terminal.paste("independent conversation draft")
        wait_file(terminal, paths["state"], lambda value: value.get("drafts", {}).get(draft_key("fixture-env", "thread-review")) == "independent conversation draft")
        terminal.send(F3)
        click(terminal, "Active implementation")
        terminal.wait("second line▎")  # The painted caret confirms composer focus.
        # Enhanced Ctrl+Enter Press + Release: exactly one native send, no newline.
        terminal.send(CTRL_ENTER)
        wait_file(terminal, paths["native"], lambda value: value["effects"] == 1)
        wait_file(terminal, paths["state"], lambda value: not value.get("pending"))
        sent = native_payloads(paths)
        assert len(sent) == 1 and sent[0]["text"] == draft, sent
        terminal.pump(0.3)
        assert json.loads(paths["native"].read_text())["effects"] == 1
        # A typed slash enters command mode; Enter opens help and preserves text.
        terminal.send("/")
        terminal.send("help")
        terminal.send(ENTER)
        terminal.wait("Keyboard shortcuts")
        assert json.loads(paths["native"].read_text())["effects"] == 1
        terminal.send(ESC)
        terminal.send(b"\x1bOQ")  # F2: actual human queue, not failed/prose rows.
        terminal.wait("Needs you")
        terminal.wait("Question to answer")
        terminal.send(ESC)
        terminal.send(b"\x06")
        terminal.wait("Switch")
        terminal.send(b"nonmatching-query")
        click(terminal, "Search T3")
        terminal.wait("Empty project")
        terminal.send(ESC)
        assert terminal.close() == 0
    finally:
        terminal.close()
    resumed = Terminal(binary, paths["config"], paths["state"], thread="thread-review")
    try:
        resumed.wait("independent conversation draft")
        assert "PROJECTS" not in resumed.text
        saved = json.loads(paths["state"].read_text())
        assert saved["drafts"][draft_key("fixture-env", "thread-a")] == "/help"
        assert json.loads(paths["native"].read_text())["effects"] == 1
        assert resumed.close() == 0
    finally:
        resumed.close()
    return [
        "SLT wake-aware runtime attaches real adapter data and exits normally",
        "plain Enter and pasted slash/newlines preserve exact Unicode draft without dispatch",
        "conversations autosave independent drafts and restore them after restart",
        "Ctrl+Enter Press+Release dispatches exactly one native send with no added newline",
        "typed command Enter opens help without dispatch or newline and retains unsent text",
        "Needs you admits actual questions; native-search inventory retains an empty project",
    ]


def composer_and_transcript_reflow(binary, directory):
    paths = fixture(directory / "reflow", stream=False, persistInitialState=True)
    bootstrap = Terminal(binary, paths["config"], paths["state"])
    try:
        bootstrap.wait("Ready for review")
        assert bootstrap.close() == 0
    finally:
        bootstrap.close()
    native = json.loads(paths["native"].read_text())
    projection = native["projections"]["thread-a"]
    transcript = "\n\n".join(f"READ-{row:03d} retained reading position." for row in range(80)) + "\n\nTRANSCRIPT TAIL"
    for item in projection["turnItems"]:
        if item["id"] == "thread-a-answer":
            item["text"] = transcript
    for row in projection["visibleTurnItems"]:
        if row["item"]["id"] == "thread-a-answer":
            row["item"]["text"] = transcript
    paths["native"].write_text(json.dumps(native))
    terminal = Terminal(binary, paths["config"], paths["state"], columns=100, rows=44)
    copy_draft = b"\x1b[99;7:1u\x1b[99;7:3u"
    select_all = b"\x1b[97;5:1u\x1b[97;5:3u"

    def reading_rows():
        return re.findall(r"READ-\d{3}", terminal.text)

    draft = "\n".join(f"line-{row:02d} café e\u0301 日本語 👩\u200d💻  preserved  whitespace" for row in range(20)) + "\nLASTROW END"
    try:
        terminal.wait("TRANSCRIPT TAIL")
        initial_top = composer_row(terminal)
        tail = next(row for row, line in enumerate(terminal.lines) if "TRANSCRIPT TAIL" in line)
        assert tail < initial_top - 2
        assert not terminal.lines[initial_top - 2].split("│", 1)[-1].strip()

        terminal.paste(draft)
        wait_file(terminal, paths["state"], lambda value: value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == draft)
        terminal.wait("LASTROW END")
        assert composer_row(terminal) < initial_top - 2, "pasted wrapped rows must grow the composer"
        assert 12 <= terminal.rows - composer_row(terminal) <= 18, "composer growth stays bounded to twelve editor rows plus chrome"
        terminal.resize(80, 31)
        terminal.wait("LASTROW END")
        terminal.resize(120, 42)
        terminal.wait("LASTROW END")
        terminal.send(b"\x1b[D")
        start = len(terminal.raw)
        terminal.send(copy_draft)
        expected_copy = b"\x1b]52;c;" + base64.b64encode(draft.encode())
        terminal.wait_bytes(expected_copy, since=start)
        terminal.send("X")
        edited = draft[:-1] + "X" + draft[-1]
        wait_file(terminal, paths["state"], lambda value: value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == edited)
        terminal.send(F3)
        click(terminal, "▸ PROJECTS")
        click(terminal, "Finished refactor")
        terminal.wait("Inspect Finished refactor")
        terminal.paste("other source draft")
        wait_file(terminal, paths["state"], lambda value: value.get("drafts", {}).get(draft_key("fixture-env", "thread-review")) == "other source draft")
        terminal.send(F3)
        click(terminal, "Active implementation")
        terminal.wait("LASTROW ENX")
        start = len(terminal.raw)
        terminal.send(copy_draft)
        terminal.wait_bytes(b"\x1b]52;c;" + base64.b64encode(edited.encode()), since=start)
        terminal.send(select_all + b"\x7f")
        wait_file(terminal, paths["state"], lambda value: not value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")))
        terminal.send("/help")
        terminal.wait("Keyboard help")
        completion_row = next(row for row, line in enumerate(terminal.lines) if "Keyboard help" in line)
        input_row = next(row for row, line in enumerate(terminal.lines) if "/help" in line and "Keyboard help" not in line)
        assert completion_row < input_row - 2, "completion belongs inside the popup"
        assert terminal.lines[input_row - 1].startswith("╭"), terminal.text
        assert terminal.lines[input_row - 2].startswith("╰"), terminal.text
        terminal.send(ESC)
        terminal.send(select_all + b"\x7f")
        wait_file(terminal, paths["state"], lambda value: not value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")))
        terminal.command("latest")
        terminal.wait("TRANSCRIPT TAIL")
        click(terminal, "READ-", last=True)
        bottom = reading_rows()
        terminal.send(b"\x1b[5~")
        manual = reading_rows()
        assert manual and manual != bottom and "TRANSCRIPT TAIL" not in terminal.text, "focused PageUp scrolls the actual transcript"
        terminal.resize(86, 31)
        assert reading_rows() and "TRANSCRIPT TAIL" not in terminal.text, "resize must preserve manual reading intent"
        terminal.resize(120, 42)
        assert reading_rows() and "TRANSCRIPT TAIL" not in terminal.text
        before = reading_rows()
        terminal.send(b"\x1b[5~")
        assert reading_rows() != before, "transcript keyboard focus survives real resize"
        terminal.send(b"\x1bOP")
        terminal.wait("Actions")
        terminal.resize(112, 39)
        terminal.send(ESC)
        before = reading_rows()
        terminal.send(b"\x1b[6~")
        assert reading_rows() != before, ("closing Commands after resize returns to transcript focus", before, reading_rows(), terminal.text)
        before = reading_rows()
        click_composer(terminal)
        terminal.send(b"\x1b[6~\x1b[B")
        assert reading_rows() == before, ("composer arrows and PageDown must not scroll the transcript", before, reading_rows(), terminal.text)
        terminal.paste("held under modal")
        wait_file(terminal, paths["state"], lambda value: value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == "held under modal")
        before = reading_rows()
        terminal.send(b"\x10")
        terminal.wait("Actions")
        start = len(terminal.raw)
        terminal.send(copy_draft + b"\x1b[6~\x1b[B")
        assert b"\x1b]52;c;" not in terminal.raw[start:], "modal disables whole-draft copy"
        terminal.send(ESC)
        assert reading_rows() == before, ("modal navigation must not scroll the underlying transcript", before, reading_rows(), terminal.text)
        assert not native_payloads(paths), "editing, copying and reading never dispatch a native mutation"
        assert terminal.close() == 0
    finally:
        terminal.close()
    return ["real SLT PTY preserves pasted Unicode/whitespace and independent source drafts across bounded growth/reflow",
            "whole-draft Ctrl+Alt+C emits exact bytes without moving the caret and is disabled under a modal",
            "focused transcript PageUp survives real resize; composer/modal navigation retains exclusive key ownership"]


def batch_004_thread_polish(binary, directory):
    paths = fixture(directory / "thread-polish", stream=False)
    terminal = Terminal(binary, paths["config"], paths["state"], columns=94, rows=28,
                        environment={"TZ": "Asia/Kathmandu"})
    try:
        terminal.wait("You 17:45")
        assert "12:00Z" not in terminal.text
        terminal.wait("1 ⚒")
        tool_row, tool_col = next((y, line.index("1 ⚒")) for y, line in enumerate(terminal.lines)
                                 if "1 ⚒" in line)
        tool = terminal.screen.buffer[tool_row][tool_col]
        assert not tool.bold and tool.fg == "white"

        terminal.wait("Delivery · Auto")
        terminal.pump(0.25)
        first_row = composer_row(terminal)
        terminal.send("/")
        assert composer_row(terminal) == first_row, terminal.text
        choices = [(y, match.start(1)) for y, line in enumerate(terminal.lines[:first_row])
                   if (match := re.search(r"(?:^|│)(?:▎ |  )(/[a-z])", line))]
        assert len(choices) >= 2, terminal.text
        first, second = (terminal.screen.buffer[y][x].fg for y, x in choices[:2])
        assert (first, second) == ("brightwhite", "white"), terminal.text
        terminal.send(DOWN)
        first, second = (terminal.screen.buffer[y][x].fg for y, x in choices[:2])
        assert (first, second) == ("white", "brightwhite"), terminal.text
        terminal.send("help")
        terminal.wait("Keyboard help")
        click(terminal, "Keyboard help")
        terminal.wait("Keyboard shortcuts")
        terminal.send(ESC)
        assert composer_row(terminal) == first_row
        click_composer(terminal)
        terminal.send(b"\x1b[F?")
        terminal.wait("/help?")
        assert "Keyboard shortcuts" not in terminal.text
        terminal.send(b"\x1b[19~")
        terminal.wait("Keyboard shortcuts")
        terminal.send(b"\x1b[19~")
        terminal.wait("/help?")
        click(terminal, "Ready for review")
        terminal.send("?")
        terminal.wait("Keyboard shortcuts")
        terminal.send(ESC)
        assert any(" ? " in line for line in terminal.lines[first_row + 1:]), terminal.text
        click(terminal, " ? ")
        terminal.wait("Keyboard shortcuts")
        terminal.send(ESC)
        wait_file(terminal, paths["state"], lambda value:
                  value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == "/help?")
        assert not native_payloads(paths)
        assert terminal.close() == 0
    finally:
        terminal.close()
    return ["local timestamp, quiet tool count, stable non-shifting slash completion, and contextual help shortcuts"]


def answers(binary, directory):
    paths = fixture(directory / "answers", stream=False)
    terminal = Terminal(binary, paths["config"], paths["state"])
    try:
        terminal.wait("Ready for review")
        terminal.send(b"\x1bOQ")  # F2 opens the native question queue.
        terminal.wait("Needs you")
        click(terminal, "Question to answer")
        terminal.wait("What should happen next?")
        terminal.wait("Ready for review")
        terminal.wait_bytes(b"\x1b]7501;state=blocked:kind=question:app=t3oxide:")
        click(terminal, "Answer")
        terminal.wait("Question 1 / 1")
        click(terminal, "Continue")
        saved = wait_file(terminal, paths["state"], lambda value: bool(value.get("attentionDrafts")))
        assert not saved.get("pending")
        assert not native_payloads(paths)
        terminal.wait("Review answers")
        assert not native_payloads(paths)
        click(terminal, "Submit answers")
        wait_file(terminal, paths["native"], lambda value: value["effects"] == 1)
        saved = wait_file(terminal, paths["state"], lambda value: not value.get("pending"))
        sent = native_payloads(paths)
        assert len(sent) == 1 and sent[0]["type"] == "runtime-request.respond"
        assert sent[0]["requestId"] == "request-question" and sent[0]["answers"] == {"choice": "Continue"}
        assert saved["attentionDrafts"], "acknowledged original answer source remains recoverable"
        assert terminal.close() == 0
    finally:
        terminal.close()
    return ["Needs you source selection loads real wording/support; edits autosave and explicit Submit acknowledges exactly one original native answer"]


def question_card_and_modal(binary, directory):
    paths = fixture(directory / "question-card", stream=False, persistInitialState=True)
    bootstrap = Terminal(binary, paths["config"], paths["state"])
    try:
        bootstrap.wait("Ready for review")
        assert bootstrap.close() == 0
    finally:
        bootstrap.close()
    native = json.loads(paths["native"].read_text())
    projection = native["projections"]["thread-question"]
    request = next(item for item in projection["turnItems"] if item.get("requestId") == "request-question")
    request.pop("prompt")
    request["questions"][0]["options"][0]["description"] = "Continue"
    for i in range(1, 10):
        request["questions"].append({
            "id": f"field-{i}", "header": f"Field {i}", "question": f"Choose value {i}",
            "options": [{"label": f"Value {n}", "description": "Review this offered value"}
                        for n in range(30 if i == 9 else 2)],
        })
    projection["visibleTurnItems"].append({
        "sourceThreadId": "thread-question", "sourceItemId": request["id"],
        "visibility": "local", "position": 3, "item": request,
    })
    for row in projection["visibleTurnItems"]:
        if row["item"]["type"] == "assistant_message":
            row["item"]["text"] = ("X" * 68 + "\n\n") * 12
    paths["native"].write_text(json.dumps(native))

    terminal = Terminal(binary, paths["config"], paths["state"], thread="thread-question",
                        columns=90, rows=34, theme="rex-native")
    try:
        terminal.wait("What should happen next?")
        draft = "Unsent conversation draft"
        terminal.paste(draft)
        source = draft_key("fixture-env", "thread-question")
        wait_file(terminal, paths["state"], lambda value: value.get("drafts", {}).get(source) == draft)
        header = next(line for line in terminal.lines if "Request · Question" in line)
        assert header.count("Review") == 1 and "▸" not in header and "Details" not in header
        assert "Review this request in T3." not in terminal.text
        terminal.pump(0.2)
        click(terminal, "Review", last=True)
        terminal.wait("Question 1 / 10")
        terminal.wait("2.  Review")
        assert terminal.text.count("Continue") == 1, terminal.text
        assert "1.  Continue" in terminal.text
        modal_top = next(y for y, line in enumerate(terminal.lines) if "Question 1 / 10" in line)
        prompt_y, prompt_x = next((y, line.index("What should happen next?"))
                                  for y, line in enumerate(terminal.lines)
                                  if y > modal_top and "What should happen next?" in line)
        prompt = terminal.screen.buffer[prompt_y][prompt_x]
        blank = terminal.screen.buffer[prompt_y + 1][prompt_x]
        assert prompt.bold and blank.data == " " and blank.bg == prompt.bg
        assert blank.bg != terminal.screen.buffer[prompt_y][0].bg
        assert "X" not in terminal.lines[prompt_y + 1][prompt_x:prompt_x + 20]
        click(terminal, "1.  Continue")
        for i in range(1, 9):
            terminal.wait(f"Question {i + 1} / 10")
            click(terminal, "2.  Value 1")
        terminal.wait("Question 10 / 10")
        terminal.paste("Value 29")
        terminal.wait("30.  Value 29")
        assert json.loads(paths["state"].read_text())["drafts"][source] == draft
        click(terminal, "30.  Value 29")
        terminal.wait("Review answers")
        assert not native_payloads(paths)
        terminal.send(ENTER)
        wait_file(terminal, paths["native"], lambda value: value["effects"] == 1)
        answers = {"choice": "Continue", **{f"field-{i}": "Value 1" for i in range(1, 9)},
                   "field-9": "Value 29"}
        assert [p["answers"] for p in native_payloads(paths)] == [answers]
        assert terminal.close() == 0
    finally:
        terminal.close()

    return ["the live question card opens one opaque review form and routes answer input away from the conversation draft"]


def concurrent_writable_processes(binary, directory):
    pause = directory / "concurrent-panes" / "pause-shell"
    paths = fixture(directory / "concurrent-panes", stream=False, dropAckOnce=True, ackDelayMs=1200,
                    shellPauseFile=str(pause))
    state = paths["state"]
    first = Terminal(binary, paths["config"], state, columns=60, rows=22)
    second = None
    original_text = "An exact send from pane one"
    next_text = "An unsent draft from pane two"
    try:
        first.wait("Ready for review")
        click_composer(first)
        first.send(original_text.encode() + CTRL_ENTER)
        original = saved_operation(wait_file(first, state, lambda value: saved_operation(value)))
        wait_file(first, paths["native"], lambda value: value.get("dropped"))
        first.wait("Unconfirmed")

        second = Terminal(binary, paths["config"], state, thread="thread-review", columns=65, rows=24)
        second.wait("Ready for review")
        click_composer(second)
        duplicate = Terminal(binary, paths["config"], state, columns=48, rows=18)
        try:
            duplicate.wait("already has a")
            assert duplicate.close() != 0
            assert b"already has a writable pane" in duplicate.raw
        finally:
            duplicate.close()

        # Both live processes save to the same path. The second operation can
        # enter its own lane while pane one has an unresolved native effect.
        first.paste(original_text)
        second.send(b"A send from pane two" + CTRL_ENTER + next_text.encode())
        both = wait_file(second, state, lambda value: saved_operation(value, "thread-review"))
        assert saved_operation(both) == original
        assert saved_operation(both, "thread-review")["message"] == "A send from pane two"
        wait_file(second, state, lambda value:
                  not saved_operation(value, "thread-review")
                  and value["drafts"].get(draft_key("fixture-env", "thread-review")) == next_text)
        assert first.close() == 0
        assert second.process.poll() is None

        pause.touch()
        first = Terminal(binary, paths["config"], state, columns=60, rows=22)
        first.wait("Accepted exact fixture message.")
        assert original_text in first.lines[composer_row(first)]
        assert len(native_payloads(paths)) == 2, "reattaching must never replay an uncertain send"
        first.wait("Stop")
        assert "Refreshing native conversation metadata" in first.text
        x, y = next((line.index("Stop") + 1, row + 1) for row, line in enumerate(first.lines)
                    if " Stop " in line)
        pause.unlink()
        deadline = time.monotonic() + 8
        while "Refreshing native conversation metadata" in first.text and time.monotonic() < deadline:
            first.pump()
        assert "Refreshing native conversation metadata" not in first.text
        # Use the painted position from before the asynchronous notice disappears.
        first.click(x, y)
        wait_file(first, paths["native"], lambda value: value["effects"] == 3)
        wait_file(first, state, lambda value: not value.get("pendingStops"))
        stop = native_payloads(paths)[-1]
        assert stop["type"] == "run.interrupt" and stop["runId"] == "run-thread-a" and stop["holdQueue"]

        click(first, "Recovery", last=True)
        click(first, "Send message · Fixture host", last=True)
        click(first, "Check or retry original action", last=True)
        restored = wait_file(first, state, lambda value: not value.get("pending"))
        payloads = native_payloads(paths)
        assert payloads[0] == payloads[-1]
        assert payloads[-1]["commandId"] == original["id"]
        assert json.loads(paths["native"].read_text())["effects"] == 3
        assert restored["drafts"][draft_key("fixture-env", "thread-a")] == original_text
        assert restored["drafts"][draft_key("fixture-env", "thread-review")] == next_text
        assert first.close() == second.close() == 0
    finally:
        pause.unlink(missing_ok=True)
        first.close()
        if second is not None:
            second.close()
    return ["two client processes keep independent drafts, receipts and Stop lanes in the same environment; duplicate editing is refused and recovery keeps an equal-byte next draft"]


def prompt_recall(binary, directory):
    # Adapted from Codex OSS TUI chat_composer_history.rs (Apache-2.0).
    paths = fixture(directory / "prompt-recall", stream=False)
    terminal = Terminal(binary, paths["config"], paths["state"])
    try:
        terminal.wait("Ready for review")
        terminal.paste("Earlier human prompt")
        terminal.send(CTRL_ENTER)
        wait_file(terminal, paths["state"], lambda value: not value.get("pending"))
        terminal.paste("Next unsent draft")
        terminal.command("recall")
        terminal.wait("Prompt recall")
        click(terminal, "▎ Earlier human prompt")
        source = draft_key("fixture-env", "thread-a")
        saved = wait_file(terminal, paths["state"], lambda value:
                          value.get("drafts", {}).get(source) == "Earlier human prompt")
        assert any(
            entry["thread"] == "thread-a" and entry["text"] == "Next unsent draft"
            for entry in saved["promptHistory"]
        )
        assert [item["text"] for item in native_payloads(paths)] == ["Earlier human prompt"]
        assert terminal.close() == 0
    finally:
        terminal.close()
    return ["Prompt recall restores the original source text and keeps the newer scratch draft without sending either"]


def browse_and_themes(binary, directory):
    paths = fixture(directory / "browse-themes", stream=False, browseFixture=True,
                    persistInitialState=True)
    config, state = paths["config"], paths["state"]
    bootstrap = Terminal(binary, config, state)
    try:
        bootstrap.wait("Ready for review")
        assert bootstrap.close() == 0
    finally:
        bootstrap.close()
    native = json.loads(paths["native"].read_text())
    for i in range(1, 5):
        native["projections"][f"a-{i}"]["thread"]["pinOrderKey"] = f"a{i:02}"
    for i in range(5, 16):
        thread = native["projections"]["a-4"]["thread"].copy()
        thread.update(id=f"extra-pin-{i}", title=f"Ordinary pin {i:02}", pinOrderKey=f"a{i:02}")
        native["projections"][thread["id"]] = {"thread": thread}
    paths["native"].write_text(json.dumps(native))
    routing = config.with_name("hub-routing.json")
    custom = config.with_name("theme.json")
    private_json(routing, {
        "hubs": {f"hub-{index}": {"name": f"Hub {index}", "pin": f"Fixture hub {index}",
                                 "project": "fixture"} for index in range(1, 6)},
        "projects": {"fixture": {"id": "project-a", "environment": "fixture"}},
    })
    environment = {"T3OXIDE_HUB_ROUTING": str(routing)}
    with patch.dict(os.environ, {"NO_COLOR": "1"}):
        terminal = Terminal(binary, config, state, thread=None, columns=60, rows=32,
                            view="browse", environment=environment)
    try:
        terminal.wait("NEEDS YOU (2)")
        assert "PINNED HUBS" in terminal.lines[2], terminal.text
        for index in range(1, 6):
            assert f"Hub {index}" in terminal.lines[2 + index], terminal.text
        assert any(line.strip(" │") == "PINNED" for line in terminal.lines) and "Ordinary pin 1" in terminal.text
        assert "Ordinary pin 08" in terminal.text and "Failed fixture" not in terminal.text
        active = terminal.screen.buffer[3]
        assert active[0].data == "▎" and active[0].fg == "brightcyan"
        assert active[2].data == "◆" and active[6].bg == "default"
        assert active[terminal.columns - 3].bg == "default"
        assert active[terminal.columns - 2].bg == "default"
        assert active[terminal.columns - 1].data == "│"
        threads = next(row for row, line in enumerate(terminal.lines) if line.strip(" │") == "PINNED")
        assert "────" in terminal.lines[threads - 1]
        assert terminal.screen.buffer[threads + 1][2].data == "▪"
        attention = next(row for row, line in enumerate(terminal.lines) if "NEEDS YOU (2)" in line)
        assert "────" in terminal.lines[attention - 1]
        assert terminal.screen.buffer[attention][4].fg == "brightbrown"
        assert terminal.screen.buffer[0][terminal.columns - 1].bg == "default"

        click(terminal, "More pins (7)")
        terminal.wait("Ordinary pin 09")
        terminal.wait("Ordinary pin 12")
        assert "Ordinary pin 13" not in terminal.text
        click(terminal, "Next pins")
        terminal.wait("Ordinary pin 15")
        assert "Ordinary pin 09" not in terminal.text
        terminal.send(ENTER)  # Focus moves to the remaining paging control.
        terminal.wait("Ordinary pin 09")
        click(terminal, "More pins (7)")
        terminal.wait("▸ More pins (7)")
        click(terminal, "NEEDS YOU (2)")
        terminal.wait("Permission needed")
        terminal.wait("Question to answer")
        assert "Failed fixture" not in terminal.text
        terminal.send(ENTER)
        terminal.wait("▸ NEEDS YOU (2)")
        terminal.wait("▸ PROJECTS (1)")
        click(terminal, "▸ PROJECTS")
        terminal.wait("Fixture project")

        terminal.command("theme")
        terminal.choose("Violet")
        wait_file(terminal, state, lambda value: value.get("sltTheme") == "violet")
        terminal.pump()
        assert terminal.screen.buffer[0][terminal.columns - 1].bg == "1e1e2e"

        private_json(custom, {"bg": "not-a-color"})
        terminal.command("theme")
        terminal.choose("Custom")
        terminal.wait("invalid color for bg")
        assert json.loads(state.read_text())["sltTheme"] == "violet"
        assert terminal.screen.buffer[0][terminal.columns - 1].bg == "1e1e2e"

        terminal.command("theme")
        terminal.choose("Rex Native")
        wait_file(terminal, state, lambda value: value.get("sltTheme") == "rex-native")
        terminal.pump()
        assert terminal.screen.buffer[0][terminal.columns - 1].bg == "default"

        private_json(custom, {"bg": "#102030", "selected_bg": "#55aacc", "selected_fg": "black"})
        terminal.command("theme")
        terminal.choose("Custom")
        wait_file(terminal, state, lambda value: value.get("sltTheme") == "custom")
        terminal.pump()
        assert terminal.screen.buffer[0][terminal.columns - 1].bg == "102030"
        assert terminal.close() == 0
    finally:
        terminal.close()

    routing.unlink()
    for theme, overrides, background in [
            (None, {}, "102030"), ("terminal", {}, "default"),
            (None, {"NO_COLOR": "1"}, "default")]:
        reopened = Terminal(binary, config, state, thread=None, columns=60, rows=18,
                            view="browse", theme=theme, environment=overrides)
        try:
            reopened.wait("Ordinary pin 1")
            assert "PINNED" in reopened.lines[2], reopened.text
            assert "Failed fixture" not in reopened.text
            assert reopened.screen.buffer[0][reopened.columns - 1].bg == background
            assert reopened.close() == 0
        finally:
            reopened.close()
    assert json.loads(state.read_text())["sltTheme"] == "custom"
    assert not native_payloads(paths)
    return [
        "narrow Browse shows five hubs, pages the remaining pins, and groups projects and requests",
        "theme picker applies presets and custom colors live, restores the preference and honors the terminal CLI override",
    ]


def launcher_and_native_card(binary, directory):
    paths = fixture(directory / "launcher", stream=False, browseFixture=True)
    routing = paths["config"].with_name("hub-routing.json")
    private_json(routing, {
        "hubs": {"work": {"name": "Work hub", "pin": "Fixture hub 1", "project": "fixture"}},
        "projects": {"fixture": {"id": "project-a", "environment": "fixture"}},
    })
    terminal = Terminal(binary, paths["config"], paths["state"], thread=None, columns=112, rows=28,
                        environment={"T3OXIDE_HUB_ROUTING": str(routing)})
    try:
        terminal.wait("Work hub")
        terminal.wait("Question to answer")
        left = next(line.index("Work hub") for line in terminal.lines if "Work hub" in line)
        right = next(line.index("Question to answer") for line in terminal.lines if "Question to answer" in line)
        assert left < 40 < right
        assert "Empty project" not in terminal.text
        terminal.send("?")
        terminal.wait("Keyboard shortcuts")
        terminal.resize(50, 26)
        terminal.wait("Keyboard shortcuts")
        terminal.send(ESC)
        terminal.wait("Active agents")
        terminal.send("/")
        terminal.wait("Switch")
        terminal.send("actimp")
        terminal.wait("Active implementation")
        terminal.send(ENTER)
        terminal.wait("Ready for review")
        terminal.wait("▸")
        assert "fixture tests passed" not in terminal.text
        row = next(y for y, line in enumerate(terminal.lines) if "▸" in line)
        click(terminal, "▸")
        terminal.wait("▾")
        assert "▾" in terminal.lines[row], terminal.text
        # The card grows below its header. A short viewport may need to scroll
        # to reach the result at the bottom of the expanded card.
        for _ in range(5):
            if "fixture tests passed" in terminal.text:
                break
            terminal.send(b"\x1b[<65;12;16M")
        terminal.wait("fixture tests passed")
        row = next(y for y, line in enumerate(terminal.lines) if "▾" in line)
        click(terminal, "▾")
        terminal.wait("▸")
        assert "▸" in terminal.lines[row], terminal.text
        assert "fixture tests passed" not in terminal.text
        assert not native_payloads(paths)
        assert terminal.close() == 0
    finally:
        terminal.close()
    return ["launcher retains help through resize and opens a tool card that expands and folds on the same row"]


def thread_links_and_input(binary, directory):
    pr = "https://github.com/example/client/pull/101"
    issue = "https://github.com/example/client/issues/212"
    report = (f"**Watch [t3#101]({pr})& Rex**\n\n"
              f"| **Trial** | [t3#212]({issue})cards | `C1`–`C14` |\n\n"
              "[fixture file](</work/report notes.md>)\n\n"
              "[relative file](docs/report%20notes.md)\n\n"
              "[Literal identity](t3-thread://v1/thread/with%2Fliteral)")
    paths = fixture(directory / "thread-link", stream=False, browseFixture=True, reportMarkdown=report)
    terminal = Terminal(binary, paths["config"], paths["state"], columns=100, rows=40)
    try:
        terminal.wait("Open fixture review")
        terminal.wait("Watch t3#101 & Rex")
        terminal.wait("t3#212 cards")
        terminal.wait("C1–C14")
        assert "**" not in terminal.text and "`C1`" not in terminal.text
        for url, label in [
            ("t3-thread://v2/fixture-env/thread-review", "Open fixture review"),
            (pr, "t3#101"), (issue, "t3#212"), ("file:///work/report%20notes.md", "fixture file"),
            ("file:///fixture/project/docs/report%20notes.md", "relative file"),
            ("t3-thread://v2/fixture-env/thread/with%2Fliteral", "Literal identity"),
        ]:
            terminal.wait_bytes(b"\x1b]8;;" + url.encode() + b"\x1b\\" + label.encode() + b"\x1b]8;;\x1b\\")
        text = "café 行🙂 " * 120
        paste = "transcribed words\n" * 24
        burst = text.encode() + b"\x1b[200~" + paste.encode() + b"\x1b[201~tail"
        # Drain terminal output between bursts so a full PTY cannot block its own reader.
        for start in range(0, len(burst), 256):
            terminal.send(burst[start:start + 256], settle=0.01)
        # Kitty press, two printable repeats and release.
        terminal.send(b"\x1b[113;1:1u\x1b[113;1:2u\x1b[113;1:2u\x1b[113;1:3u")
        expected = text + paste + "tailqqq"
        wait_file(terminal, paths["state"], lambda value:
                  value.get("drafts", {}).get(draft_key("fixture-env", "thread-a")) == expected)
        click(terminal, "Open fixture review")
        terminal.wait("Inspect Finished refactor.")
        assert not native_payloads(paths)
        assert terminal.close() == 0
    finally:
        terminal.close()
    paths = fixture(directory / "thread-link-web", stream=False, browseFixture=True,
                    reportMarkdown=report, extraThreadId="thread/with%2Fliteral")
    config = json.loads(paths["config"].read_text())
    config["environments"][0]["webURL"] = "https://t3.example.test/client/"
    private_json(paths["config"], config)
    terminal = Terminal(binary, paths["config"], paths["state"], columns=100, rows=40)
    try:
        for route, label in [
            ("thread-review", "Open fixture review"),
            ("thread%2Fwith%252Fliteral", "Literal identity"),
        ]:
            target = f"https://t3.example.test/client/fixture-env/{route}"
            terminal.wait_bytes(b"\x1b]8;;" + target.encode() + b"\x1b\\" + label.encode() + b"\x1b]8;;\x1b\\")
        for label, ansi in [("Literal identity", "brightmagenta"), ("t3#101", "brightblue"),
                            ("fixture file", "green")]:
            y, x = next((y, line.index(label)) for y, line in enumerate(terminal.lines) if label in line)
            assert terminal.screen.buffer[y][x].fg == ansi, (label, terminal.screen.buffer[y][x])
        click(terminal, "fixture file")
        terminal.wait("/work/report notes.md")
        assert any("/work/report notes.md" in line for line in terminal.lines[-3:]), terminal.text
        assert "Could not open link" not in terminal.text
        click(terminal, "Literal identity")
        terminal.wait("Inspect Identity fixture.")
        assert not native_payloads(paths)
        assert terminal.close() == 0
    finally:
        terminal.close()
    return [
        "rapid text, held printable keys and bracketed paste retain exact Unicode bytes across thread-link navigation",
        "thread links emit exact native fallback or configured web preview bytes and click opens the literal native identity",
    ]


def external_editor_handoff(binary, directory):
    paths = fixture(directory / "external-editor", stream=False)
    key = draft_key("fixture-env", "thread-a")
    original = "original editor draft"
    edited = "edited draft returned"
    recovery = "edit from failed editor"
    editor = paths["state"].with_name("fixture-editor")
    editor.write_text(f'#!/bin/sh\nprintf "%s" {shlex.quote(edited)} > "$1"\n')
    editor.chmod(0o700)

    terminal = Terminal(binary, paths["config"], paths["state"],
                        environment={"VISUAL": shlex.quote(str(editor))})
    try:
        terminal.wait("Ready for review")
        terminal.paste(original)
        wait_file(terminal, paths["state"], lambda value: value.get("drafts", {}).get(key) == original)
        terminal.command("edit")
        terminal.wait(edited)
        wait_file(terminal, paths["state"], lambda value: value.get("drafts", {}).get(key) == edited)
        assert not list(editor.parent.glob("t3oxide-draft-*.md"))

        editor.write_text(f'#!/bin/sh\nprintf "%s" {shlex.quote(recovery)} > "$1"\nexit 1\n')
        terminal.command("edit")
        terminal.wait("Editor exited unsuccessfully")
        saved = json.loads(paths["state"].read_text())
        assert saved["drafts"][key] == edited, saved
        files = list(editor.parent.glob("t3oxide-draft-*.md"))
        assert len(files) == 1 and files[0].read_text() == recovery, files
        assert not native_payloads(paths)
        assert terminal.close() == 0
    finally:
        terminal.close()

    return ["external editor returns to the same draft and keeps a recovery file on failure"]


def remote_clipboard_image_paste(binary, directory):
    paths = fixture(directory / "remote-clipboard", stream=False)
    terminal = Terminal(binary, paths["config"], paths["state"],
                        environment={"SSH_TTY": "/dev/test-pty"})
    try:
        terminal.wait("Ready for review")
        click_composer(terminal)
        draft = "Keep /paste-image as text · 日本語"
        terminal.paste(draft)
        assert "Remote clipboard paste" not in terminal.text
        terminal.paste("")
        terminal.wait("Remote clipboard paste unavailable. Use Attach image (Ctrl+G).")
        terminal.send(b"\x07")
        terminal.wait("Path on this client")
        terminal.send(ESC)
        click_composer(terminal)
        terminal.send(b"\x1b[118;7u")
        terminal.wait("Remote clipboard paste unavailable. Use Attach image (Ctrl+G).")
        assert terminal.close() == 0
        saved = json.loads(paths["state"].read_text())
        assert saved["drafts"][draft_key("fixture-env", "thread-a")] == draft
        assert not saved.get("draftImages") and not saved.get("pending")
    finally:
        terminal.close()
    return ["SSH clipboard image paste points to Attach image and preserves bracketed text"]


def image_attachment_recovery(binary, directory):
    from hashlib import sha256
    from rust_terminal import native_calls

    root = directory / "images"
    pause = root / "hold-post"
    paths = fixture(root, stream=False, expireFirstMint=True, dropUploadAck=True,
                    dropSendAck=True, uploadPauseFile=str(pause))
    key = draft_key("fixture-env", "thread-a")
    source = root / "draft picture.gif"
    # A one-pixel GIF with a comment extension larger than a companion frame.
    pixel = base64.b64decode("R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7")
    data = pixel[:-1] + b"\x21\xfe" + (b"\xff" + bytes(range(255))) * 1000 + b"\x00;"

    source.write_bytes(data)
    expected_digest = sha256(data).hexdigest()

    def open_thread():
        client = Terminal(binary, paths["config"], paths["state"], columns=110, rows=34)
        client.wait("Ready for review")
        return client

    def attach(client, path):
        click_composer(client)
        client.send(b"\x07")
        client.wait("Path on this client")
        client.paste(str(path))
        client.send(b"\x1d")

    def upload(client):
        client.command("upload-image")
        client.wait("Choose a staged image")
        client.send(ENTER)

    def reconcile(client, label):
        click(client, "Recovery", last=True)
        click(client, label + " · Fixture host", last=True)
        click(client, "Check or retry original action", last=True)

    terminal = open_thread()
    try:
        terminal.paste("draft caption")
        attach(terminal, source)
        terminal.wait("does not advertise")
        terminal.wait(source.name)
        assert not native_calls(paths, "attachments.createUploadUrl")
        saved = json.loads(paths["state"].read_text())
        image, = saved["draftImages"][key].values()
        assert image["digest"] == expected_digest and image["sourcePath"] == str(source)
        assert saved["drafts"][key] == "draft caption"
        assert terminal.close() == 0
        source.unlink()
        host_path = root / "host.json"
        host = json.loads(host_path.read_text())
        host["fixture"]["images"] = True
        private_json(host_path, host)

        terminal = open_thread()
        terminal.wait("251 KiB · Staged")
        upload(terminal)
        terminal.wait("URL expired")
        assert not json.loads(paths["state"].read_text())["pending"]
        assert not json.loads(paths["native"].read_text()).get("uploads")
        pause.touch()
        upload(terminal)
        wait_file(terminal, paths["native"], lambda v: v.get("imageMints") == 2)
        terminal.send(b"\x13")
        wait_file(terminal, paths["native"], lambda v: v["effects"] == 1)
        stop, = native_payloads(paths)
        assert stop["type"] == "run.interrupt"
        assert not json.loads(paths["native"].read_text()).get("uploads")
        pause.unlink()
        terminal.wait("acknowledgement lost")
        saved = json.loads(paths["state"].read_text())
        assert saved_operation(saved)["op"] == "upload-image"
        assert saved["drafts"][key] == "draft caption"
        assert terminal.close() == 0

        terminal = open_thread()
        terminal.wait("Upload pending")
        reconcile(terminal, "Upload image")
        terminal.wait("Uploaded")
        native = json.loads(paths["native"].read_text())
        assert native["uploads"] == {"pending-2": {"method": "POST", "mime": "image/gif",
                                                  "size": len(data), "digest": expected_digest}}
        assert native_calls(paths, "assets.createUrl") == [{"resource": {"_tag": "attachment", "attachmentId": "pending-2"}}]
        click_composer(terminal)
        terminal.send(CTRL_ENTER)
        wait_file(terminal, paths["native"], lambda v: v["dropped"])
        terminal.wait("Fixture lost acknowledgement")
        sent = native_payloads(paths)[-1]
        assert sent["attachments"] == [{"type": "image", "id": "pending-2", "name": source.name,
                                        "mimeType": "image/gif", "sizeBytes": len(data)}]
        assert sent["text"] == "draft caption"
        terminal.paste("next draft")
        newer = root / "new image.gif"
        newer.write_bytes(pixel)
        attach(terminal, newer)
        terminal.wait(newer.name)
        saved = json.loads(paths["state"].read_text())
        assert saved_operation(saved)["id"] == sent["commandId"]
        assert terminal.close() == 0

        # The accepted message survives the sweep of its pending upload source.
        native = json.loads(paths["native"].read_text())
        del native["uploads"]["pending-2"]
        private_json(paths["native"], native)

        terminal = open_thread()
        terminal.wait(newer.name)
        assert native_payloads(paths) == [stop, sent]
        reconcile(terminal, "Send message")
        saved = wait_file(terminal, paths["state"], lambda v: not v["pending"])
        assert saved["drafts"][key] == "next draft"
        remaining, = saved["draftImages"][key].values()
        assert remaining["name"] == newer.name and remaining["generation"] != image["generation"]
        assert native_payloads(paths) == [stop, sent]
        native = json.loads(paths["native"].read_text())
        assert native["effects"] == native["imageMints"] == 2
        requests = [json.loads(line) for line in paths["log"].read_text().splitlines()]
        assert [r["path"] for r in requests if r.get("http") == "POST"
                and r["path"].startswith("/api/attachments/upload/")] == ["/api/attachments/upload/pending-2"]
        click(terminal, "Remove", last=True)
        wait_file(terminal, paths["state"], lambda v: not v["draftImages"].get(key))
        assert terminal.close() == 0
    finally:
        pause.unlink(missing_ok=True)
        terminal.close()
    return ["staged image chip survives restart and missing source; older host preserves draft",
            "expired mint requires explicit upload; independent Stop completes during held POST",
            "lost upload reply reconciles by exact native asset ID without reposting",
            "lost send reply recovers after pending upload expiry; the newer draft and chip survive"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="t3oxide-slt-pty-") as directory:
        checks = run(args.binary.resolve(), Path(directory))
        checks.extend(batch_004_thread_polish(args.binary.resolve(), Path(directory)))
        checks.extend(answers(args.binary.resolve(), Path(directory)))
        checks.extend(question_card_and_modal(args.binary.resolve(), Path(directory)))
        checks.extend(composer_and_transcript_reflow(args.binary.resolve(), Path(directory)))
        checks.extend(remote_clipboard_image_paste(args.binary.resolve(), Path(directory)))
        checks.extend(image_attachment_recovery(args.binary.resolve(), Path(directory)))
        checks.extend(ordered_sends(args.binary.resolve(), Path(directory)))
        checks.extend(commands_pointer_and_copy(args.binary.resolve(), Path(directory)))
        checks.extend(slash_identity_recovery(args.binary.resolve(), Path(directory)))
        checks.extend(prompt_recall(args.binary.resolve(), Path(directory)))
        checks.extend(concurrent_writable_processes(args.binary.resolve(), Path(directory)))
        checks.extend(browse_and_themes(args.binary.resolve(), Path(directory)))
        checks.extend(launcher_and_native_card(args.binary.resolve(), Path(directory)))
        checks.extend(thread_links_and_input(args.binary.resolve(), Path(directory)))
        checks.extend(external_editor_handoff(args.binary.resolve(), Path(directory)))
    print(json.dumps({"scope": "synthetic PTY; native Rex/M4 acceptance remains separate", "checks": checks}, indent=2))


if __name__ == "__main__":
    main()
