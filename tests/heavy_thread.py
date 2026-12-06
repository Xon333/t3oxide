"""Synthetic T3 v2 thread records and source-identity history pages.

Shapes and history budgets follow the revision pinned in docs/rust-contracts.md.
All messages, file paths and command output are generated.
"""

import base64
from datetime import datetime, timedelta, timezone
import json


MARKER = "Heavy fixture ready"
STAMP = datetime(2026, 11, 30, tzinfo=timezone.utc)
PAGE_BYTES = 1_048_576
THREAD = "thread-a"


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


def stamp(seconds):
    return (STAMP + timedelta(seconds=seconds)).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def test_output(turn, command):
    suites = ("catalog", "ledger", "routing", "filters", "queue", "recovery", "import", "render")
    checks = ("round_trip", "missing_record", "stale_index", "empty_page", "large_batch",
              "dedupe", "unicode_path", "abort_pending", "restore_cursor", "stable_order")
    lines = []
    for index in range(135 + (turn + command) % 70):
        suite = suites[(turn + command + index // 11) % len(suites)]
        check = checks[(index * 7 + turn + command) % len(checks)]
        lines.append(
            f"test {suite}::scenario_{turn:02}_{index // 10:02}::{check} "
            f"... \x1b[32mok\x1b[0m ({(index * 37 + turn * 541 + command) % 12809}µs)"
        )
    return "\n".join(lines)


def report(turn):
    sections = ("Read path", "Index consistency", "Retry behavior", "Release evidence",
                "Cursor recovery", "Cancellation", "Cache invalidation", "Fixture coverage")
    blocks = [f"## Report for batch {turn:02}\n\n"
              "I reproduced the stale cursor on a fixture with mixed writes and reads. "
              "The repair uses the saved source ID across page boundaries.\n"]
    for index, section in enumerate(sections):
        module = section.lower().replace(" ", "_")
        blocks.append(
            f"### {section}\n\n"
            f"Checked `src/{module}/batch_{turn:02}.rs` against the previous recorded run. "
            "The query returns the last confirmed cursor after the page commit. "
            "A caller can cancel while work is pending and resume from its confirmed position.\n\n"
            "| Check | Rows | Result |\n| --- | ---: | --- |\n"
            f"| Same source | {turn * 31 + index * 17} | Pass |\n"
            f"| Stale revision | {turn + index} | Rejected |\n\n"
            "```rust\n"
            f"let page = store.read_page(batch_{turn:02}, View::{section.title().replace(' ', '')})?;\n"
            "assert_eq!(page.cursor(), checkpoint.cursor());\n"
            "```\n\n"
            "- Confirm the durable row before returning its receipt.\n"
            "- Keep the original cursor when the request fails.\n"
        )
    return "\n".join(blocks)


class HeavyThread:
    def __init__(self, projection, approval):
        self.rows = []
        self.messages = {}
        self.projection = projection
        for field in ("attempts", "nodes", "subagents", "providerSessions", "providerThreads",
                      "providerTurns", "plans", "checkpointScopes", "checkpoints",
                      "contextHandoffs", "contextTransfers"):
            projection[field] = []
        projection["updatedAt"] = stamp(500)
        projection["thread"].update(title="Heavy protocol fixture", updatedAt=stamp(500))
        for turn in range(64):
            run = "run-a" if turn == 63 else f"run-{turn:02}"
            self.append(run, "user_message", text=f"Check the cursor repair in batch {turn:02}.",
                        createdBy="user", creationSource="web", inputIntent="turn_start", attachments=[])
            for command in range(4):
                self.append(run, "command_execution", input=f"cargo test --locked batch_{turn:02}::case_{command}",
                            output=test_output(turn, command), exitCode=0)
            self.append(run, "assistant_message", text=report(turn), streaming=False)
        self.append("run-a", "assistant_message", text=MARKER, streaming=False)
        projection["visibleTurnItems"] = self.rows
        self.full_bytes = len(encode(self.rows))

        question = {"id": "question", "threadId": THREAD, "type": "user_input_request",
                    "requestId": "request-question",
                    "questions": [{"id": "scope", "header": "Scope", "required": True,
                                   "question": "Which fixture group should run next?",
                                   "options": [{"label": "Fast", "description": "Run the short checks"},
                                               {"label": "Full", "description": "Run all checks"}]}]}
        projection["turnItems"] = [approval, question]
        projection["runtimeRequests"].append(
            {"id": "request-question", "kind": "user_input", "status": "pending",
             "responseCapability": {"type": "message"}}
        )

    def append(self, run, kind, **fields):
        position = len(self.rows)
        item_id = f"item-{position:04}"
        item = {"id": item_id, "threadId": THREAD, "runId": run, "type": kind, "ordinal": position,
                "nodeId": None, "providerThreadId": None, "providerTurnId": None,
                "parentItemId": None, "nativeItemRef": None, "title": None, "status": "completed",
                "startedAt": stamp(position), "completedAt": stamp(position), "updatedAt": stamp(position),
                **fields}
        if kind in ("user_message", "assistant_message"):
            message_id = f"msg-{position:04}"
            item["messageId"] = message_id
            self.messages[message_id] = {"id": message_id, "threadId": THREAD, "runId": run,
                                         "role": kind.split("_")[0], "text": item["text"],
                                         "createdAt": stamp(position), "updatedAt": stamp(position),
                                         "attachments": []}
        self.rows.append({"sourceThreadId": THREAD, "sourceItemId": item_id,
                          "position": position, "visibility": "local", "item": item})

    def page(self, end, sequence, *, bounded=False, view=None):
        start, size, turns = end, 0, 0
        while start > 0:
            row = self.rows[start - 1]
            row_size = len(encode(row)) + (len(encode(row["item"])) if bounded else 0)
            if start < end and (size + row_size > PAGE_BYTES or turns >= (10 if bounded else 20)):
                break
            turns += row["item"]["type"] == "user_message"
            size += row_size
            start -= 1
        rows = self.rows[start:end]
        if view == "conversation":
            rows = [row for row in rows if row["item"]["type"] != "command_execution"]
        cursor = None
        if start:
            anchor = self.rows[start]
            cursor = base64.urlsafe_b64encode(encode({
                "v": 1, "seq": sequence, "st": THREAD,
                "si": anchor["sourceItemId"], "p": anchor["position"],
            })).rstrip(b"=").decode()
        return [dict(row, position=i) for i, row in enumerate(rows)], cursor

    def snapshot(self, sequence):
        rows, cursor = self.page(len(self.rows), sequence, bounded=True)
        messages = []
        for row in rows:
            item = row["item"]
            if item.get("messageId"):
                messages.append(dict(self.messages[item["messageId"]], text=item["text"]))
                row["item"] = {key: value for key, value in item.items() if key != "text"}
                row["item"]["textOmitted"] = True
        indices = {}

        def ref(value):
            return indices.setdefault(value, len(indices)) if isinstance(value, str) else value

        def compact(record):
            return {
                key: ref(value) if key == "id" or key.endswith("Id")
                else [ref(entry) for entry in value] if key.endswith("Ids") and isinstance(value, list)
                else compact(value) if key == "item" else value
                for key, value in record.items()
            }

        projection = dict(self.projection, visibleTurnItems=rows, messages=messages)
        projection = {key: [compact(row) for row in value] if isinstance(value, list)
                      else compact(value) if isinstance(value, dict) else value
                      for key, value in projection.items()}
        return {"snapshotSequence": sequence, "turnItemsOmitLocalVisible": True,
                "projection": projection, "ids": list(indices),
                "historyCursor": cursor, "hasMoreHistory": cursor is not None}

    def history(self, cursor, sequence, view):
        anchor = json.loads(base64.urlsafe_b64decode(cursor + "=" * (-len(cursor) % 4)))
        assert anchor["v"] == 1 and anchor["st"] == THREAD and anchor["seq"] <= sequence
        end = next(row["position"] for row in self.rows if row["sourceItemId"] == anchor["si"])
        rows, next_cursor = self.page(end, sequence, view=view)
        return {"items": rows, "snapshotSequence": sequence, "nextCursor": next_cursor,
                "hasMoreHistory": next_cursor is not None}
