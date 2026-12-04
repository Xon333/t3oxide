# t3oxide

A native terminal workspace for T3 Code. Keep conversations open side by side in Rex, answer agent questions, and resume drafts where you left off.

[Install](NATIVE.md) · [Build and connect](#build-and-connect) · [Work in Rex](#work-in-rex) · [Shortcuts](docs/shortcuts.md)

![t3oxide with the Rex Native theme, pinned hubs at the top of Threads, and two Rex tabs with sample conversations](docs/screenshots/rex-native/rex-window.png)

T3 Code owns runs and orchestration. t3oxide provides the Rust terminal client. SLT v0.26.0 handles terminal input and rendering, and the Node adapter connects the client to native T3 data and durable operations.

## Build and connect

```sh
cargo build --locked --release
./target/release/t3oxide envs
./target/release/t3oxide
./target/release/t3oxide --env desk --thread THREAD_ID
./target/release/t3oxide rex --env desk --thread THREAD_ID --title "Release hub"
```

Use a current stable Rust toolchain (declared minimum 1.92), existing environment profiles and Node 22.4+ on adapter hosts. Remote profiles use existing OpenSSH routes. See [installation](NATIVE.md). Building does not install a client or restart T3.

## Work in Rex

`t3oxide rex` opens or reuses the dedicated local Rex session. Use `--session` to name another workspace, `--client` to select a Rex display explicitly, and `--placement split|float` to choose where a conversation opens. Threads and Switch open native tabs. Selecting an already writable source focuses its existing pane by environment and thread ID. Rex owns tab placement, splits, floats, focus and close.

The Launcher shows online environments and live counts above the queue. Pins and running agents share the left column. The right column shows open requests and your open PRs with CI status. Expand **Recently merged** for up to six recent merges. **WEEK** shows a local time for a single run when space permits, or a run count. Select it for schedule details. Select the moon and count (**☾ N**) to open the snoozed thread list. Choose a thread to open its conversation. Select a queue row for details. Press `/` to find a thread, `?` outside an editor for help, or F8 while typing. The launcher refreshes about once a minute. Ctrl+R refreshes it on demand.

GitHub reads use the local `gh` login. Set `T3OXIDE_GITHUB_REPO=owner/repo` to limit the scope. Each PR row shows the repository and number. A green dot marks an open PR. The next mark shows CI status, including ✓ for passed and × for failed. A dim middle dot means that CI status is unavailable. The queue keeps up to 25 rows per category. If a refresh fails, the open pane can still show its cached rows. A dash in the header marks an unknown count. A host without schedule support shows its status in the queue.

The scratchpad under the launcher shares one draft and local backlog across tabs and hubs that use the same state file. Select **Scratchpad** to open a compact float in Rex or expand the editor in a standalone terminal. Esc returns to the launcher. The command `t3oxide rex --view scratchpad` also opens a float. The **Backlog** button shows the number of saved items. Press Cmd+B in the expanded Scratchpad to view them. Type a note and press Ctrl+Enter or **Run**, then **Capture locally**. Use `/backlog` for saved notes, `/pr open`, `/pr ci` or `/pr merged` for pull requests, `/find words` to search threads, and `/open t3-thread://v2/ENV/THREAD` to follow an exact link.

Use `/board [name]` in Scratchpad to open a private Excalidraw board. An empty name opens `scratchpad`. Boards live beside the state file in a separate directory. Local notes and `/backlog` work independently of Leaf.

**Open on GitHub** opens a PR in your browser. Cmd+Y keeps the Rex preview. With optional Leaf 0.20.0, you can also inspect a PR from the launcher or conversation. The client looks for `leaf` on `PATH`. Set `T3OXIDE_LEAF` to an executable path to override it.

In a writable conversation, use Leaf to review a PR, a complete patch or a settled plan. Leaf opens in a Rex float or in the foreground of a standalone terminal. Set `T3OXIDE_LEAF_PLACEMENT=tab` for a Rex tab. Select **Insert review into draft** to append the review. **Actions → Leaf review returns** reopens saved results for the original conversation.

Requests on inactive threads with more than 14 days since their last known native activity stay available in the request list.

The Threads panel starts with pinned hubs and up to eight other pinned threads. Expand **More pins** or **Needs you** to see the remaining loaded pins or attention rows. Expand **Projects** to browse conversations by project. Needs you shows native questions, approvals, child requests and plans awaiting review. A failed run stays in its project unless it also has an open action. Pins follow the native T3 shelf order. The default project lists and the Launcher’s running shelf skip subagents, delegated threads, side chats, workflow steps, and archived, deleted, settled or snoozed conversations. Workflow steps require a companion that forwards the native workflow-step flag. Use Search or the conversation type filter to find subagents. Legacy navigation tags remain available through their own actions. Point `T3OXIDE_HUB_ROUTING` at Fleet's existing manifest or place `hub-routing.json` alongside the profiles to give known hubs their own shelf. Environment icons distinguish equal titles.

The transcript and composer stay primary at 60 columns and below. The Threads panel starts closed in a conversation. F3 toggles it. F4 opens Details with one copy action for exact source identifiers. F5 opens Activity. In Rex, Details and Activity use read-only native floats. The standalone terminal uses in-pane sheets and menus. Rex uses OSC 7501 records for working, needed input, completion and failure. Rex display preferences govern badges, its activity overlay and banners.

In conversations, tool calls fold into expandable cards. Delegate, request, handoff, pull request and diff cards use the structured records supplied by the companion. Open a pending request card to review the current native offer.

Activate a Markdown thread link to open its conversation in a Rex tab. An existing writable pane takes focus. In a standalone terminal, the conversation opens in the current view. Rex can preview file and web links with Cmd+Y. A thread link also carries a browser destination when its environment has a configured `webURL`. Relative Markdown file links use the conversation’s worktree or project directory. Click a file from a local profile to open it on the Rex client. A remote profile shows its host and file path in the status bar. Transcript times use local time when the native item includes a timestamp. Wide tables preserve column alignment. Narrow tables can show fields under their column labels.

Rex Native uses the host terminal's foreground, background and ANSI colors. Use **Actions → Theme** to switch to Violet, Cyan, Lime or [Custom](NATIVE.md#themes). The choice applies at once and new panes reuse it.

Wide conversations show a 32-column context rail with pending requests, the proposed plan, linked PR checks and the latest file change. Press **F6** to hide or show it. Prose wraps at 86 columns. Tables and diffs can use the spare width when the rail closes.

In the composer, type `@query` to search files on the thread’s worktree host. Use the arrow keys to select a result and **Enter** to insert its relative path. **Esc** dismisses the list. Older companions keep ordinary text entry.

Press **Ctrl+G** or choose **Attach image** to select a file on the client. The composer accepts PNG, JPEG, GIF and WebP files up to 10 MiB each. **Uploaded** means the image is ready to send. **Remove** takes it out of the draft. If a host lacks upload support, the file stays staged. Use **Upload staged image** after the host is ready.

## Input

| Input | Action |
| --- | --- |
| Ctrl+F | Switch among loaded threads. Search T3 finds native content. |
| ? or F8 | Show keybindings. F8 works while typing. |
| F1 or Ctrl+P | Open Actions. Search for less frequent commands or Recovery. |
| F2 or Ctrl+Y | Open the native question queue or requests on this conversation. |
| Enter | Insert a newline in a draft. |
| Ctrl+Enter or Ctrl+] | Send the reviewed draft. |
| Ctrl+S | Stop the verified run and hold its native queue. |

Select Model to review the catalog and stage the model, effort and speed together before Apply. Typing `/` starts completion. Esc keeps unsent text, and bracketed paste stays literal. In configured Rex clients, **Enter T3oxide Editing** forwards Mac selection and copy keys. Cmd+Enter remains a Rex pane action.

[Shortcuts](docs/shortcuts.md) · [Architecture and flow map](docs/architecture.md) · [Source reuse](docs/rust-source-reuse.md) · [Verification](docs/rust-verification.md)

## Durable operations

Each writable pane owns one exact draft. Independent panes share an atomic state file. Each mutation is saved with its exact operation ID and payload before dispatch. Recover reconciles that identity explicitly. Stop has a separate recovery lane. Acknowledgement clears the matching operation and preserves newer edits. Closing a pane saves human input and detaches while native work continues. [State and recovery](docs/state-recovery.md)

```sh
scripts/check-rust.sh
scripts/check.sh
scripts/build-rust.sh
```

Run the synthetic release terminal checks after building.

```sh
uv run --no-project --with-requirements tests/requirements-pty.txt \
  python tests/slt_terminal.py --binary dist/t3oxide
```

GitHub Actions runs the Rust and SLT checks on Linux and macOS. It also runs
the adapter and script checks on Linux. Keep these jobs available for every
pull request, including changes outside source paths. To require the jobs on
the default branch, import the [ruleset](.github/rulesets/default-branch.json)
in GitHub once the three checks appear on a pull request.
[GitHub ruleset import](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/creating-rulesets-for-a-repository#importing-a-ruleset)

To check staged Rust formatting and script syntax during a local commit, run
`git -c core.hooksPath=.githooks commit`.

[NOTICE](NOTICE), [dependency notices](LICENSES/rust-third-party.txt) and [locked inventory](docs/dependencies.json) retain source attribution. Restricted selected-source integrations and any replacement work are identified explicitly in the source-reuse record; basic SLT Markdown is not a claim of Mermaid rendering.
