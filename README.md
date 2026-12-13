# t3oxide

A native Rust terminal workspace for T3 Code and Rex.

[Install](NATIVE.md) · [Live demos](https://otishz.com/t3oxide/) · [Shortcuts](docs/shortcuts.md) · [Architecture](docs/architecture.md) · [Recovery](docs/state-recovery.md)

![t3oxide Dashboard in Rex showing hubs, active agents, requests, and upcoming runs](docs/screenshots/rex-native/launcher.png)

![t3oxide in Rex with a wide thread and 32-column context rail](docs/screenshots/rex-native/rex-window.png)

## Highlights

- **Launcher & Queue** — Online environments, pinned hubs, running agents, open requests, snoozed threads (`☾ N`), schedule counts (`WEEK`), and `gh` PR/CI status (`✓` / `×`) in one view (`Ctrl+R` refreshes on demand).
- **Rex Workspace** — `t3oxide rex` creates or reuses a named session. [Rex actions](docs/shortcuts.md#rex) open conversations in tabs, splits or floats. Rex displays activity badges and banners.
- **Context Rail (`F6`)** — 32-column rail on wide threads for pending requests, proposed plans, linked PR checks, and latest file changes.
- **Composer & Attachments** — Host-backed `@file` completion, image uploads (`Ctrl+G`, PNG/JPEG/GIF/WebP ≤ 10 MiB), `/` commands, and staged model/effort/speed selection.
- **Shared Scratchpad** — Persistent float (`t3oxide rex --view scratchpad`) for drafts, `/backlog` (`Cmd+B`), `/pr`, `/find`, and `/board`.
- **Durable State** — Shared drafts with one editor per conversation, atomic saves, exact operation IDs and explicit recovery. T3 runs continue after detach.
- **Themes & Links** — `Rex Native` (terminal palette) plus Violet, Cyan, Lime, and [Custom](NATIVE.md#themes); clickable Markdown thread, file, and web links (`Cmd+Y` preview in Rex).

## In action

| Context rail & `@file` completion | Scratchpad & `/backlog` float | Composer image attachment |
| --- | --- | --- |
| ![Context rail and fuzzy @file completion](docs/screenshots/rex-native/rail-files.webp) | ![Scratchpad float running /backlog](docs/screenshots/rex-native/scratchpad-backlog.webp) | ![Uploading an image attachment in the composer](docs/screenshots/rex-native/image-attach.webp) |

Animated clips: [otishz.com/t3oxide](https://otishz.com/t3oxide/)

## Quickstart

Requires stable Rust (`>= 1.92`), Node `>= 22.4` on adapter hosts, and existing OpenSSH routes for remote profiles. [Configure a profile](NATIVE.md#reuse-existing-environment-profiles) first.

```sh
cargo build --locked --release
./target/release/t3oxide envs
./target/release/t3oxide
```

## Core shortcuts

| Key | Action |
| --- | --- |
| `Ctrl+F` | Switch threads / search T3 |
| `?` or `F8` | Keybindings (`F8` works while typing) |
| `F1` or `Ctrl+P` | Actions & Recovery |
| `F2` / `Ctrl+Y` | Requests across projects / in this conversation |
| `F6` | Toggle 32-column context rail |
| `Ctrl+G` | Attach image (`PNG`, `JPEG`, `GIF`, `WebP`) |
| `Ctrl+Enter` / `Ctrl+S` | Send draft / stop active run |

On local macOS, use Cmd+V for an image if your terminal forwards an empty paste. If the terminal sends no event, press **Ctrl+Alt+V**, choose **Paste image** in Actions, or run `/paste-image` through **Enter command**. Text paste stays in the editor. In SSH and remote Rex sessions, use **Attach image** with a file on the machine running t3oxide.

Full reference: [docs/shortcuts.md](docs/shortcuts.md)

## Development & checks

```sh
scripts/check-rust.sh
scripts/check.sh
scripts/build-rust.sh
uv run --no-project --with-requirements tests/requirements-pty.txt \
  python tests/slt_terminal.py --binary dist/t3oxide
```

Use `git -c core.hooksPath=.githooks commit` for local formatting and script checks.

---

T3 Code owns runs and orchestration; t3oxide provides the Rust/SLT (`v0.26.0`) terminal client and Node adapter.

[Architecture](docs/architecture.md) · [State & recovery](docs/state-recovery.md) · [Source reuse](docs/rust-source-reuse.md) · [Verification](docs/rust-verification.md) · [NOTICE](NOTICE) · [Third-party licenses](LICENSES/rust-third-party.txt) · [Dependencies](docs/dependencies.json)
