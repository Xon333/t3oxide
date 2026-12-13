# Installation and configuration

The reduced Rust terminal client connects to existing T3 Code environments through a small host-local Node companion. The client does not start or own T3. A local profile launches the companion directly; a remote profile launches the same companion through an existing OpenSSH route.

## Build the client

Use a current stable Rust toolchain on Linux or macOS. `Cargo.toml` declares Rust 1.92; the exact toolchain used for validation is recorded in [verification](docs/rust-verification.md). There is no Go build or runtime requirement.

```sh
cargo build --locked --release
./target/release/t3oxide --version
./target/release/t3oxide --help
```

For a user-local installation:

```sh
mkdir -p "$HOME/.local/bin"
install -m 755 target/release/t3oxide "$HOME/.local/bin/t3oxide"
```

Ensure that directory is on your shell's `PATH`. Distributions must retain `NOTICE` and `LICENSES/`. Building or installing the executable does not update a host companion, alter T3 or open a connection.

## Reuse existing environment profiles

The default profile file remains `~/.config/t3oxide/environments.json`. Preserve an existing file. The Rust client reads the established version 1 format:

```json
{
  "version": 1,
  "environments": [
    {
      "id": "desk",
      "label": "Desk T3",
      "environmentId": "EXACT_NATIVE_ENVIRONMENT_ID",
      "sshDestination": null,
      "node": "/absolute/path/to/node",
      "adapter": "/absolute/path/to/t3oxide/current/main.mjs",
      "hostConfig": "/absolute/path/to/t3oxide/host.json",
      "enabled": true,
      "defaultForNew": true
    }
  ]
}
```

Use the absolute paths and native identity returned by the installer on the adapter host.

| Field | Meaning |
| --- | --- |
| `id` | Unique client profile identity used by `--env`. |
| `label` | Human-readable name. |
| `environmentId` | Exact native identity verified during every handshake. |
| `node`, `adapter`, `hostConfig` | Absolute paths on the adapter host. |
| `sshDestination` | Existing SSH alias or destination on the machine running t3oxide. Use `null` for a local companion. No command-line options. |
| `enabled` | Only enabled profiles appear in `envs`. All profiles must validate and have unique profile and native IDs. |
| `defaultForNew` | Optional explicit creation preference; it does not retarget saved operations. |
| `webURL` | Optional HTTP(S) address for browser links. It must be reachable from the browser and contain no credentials, query or fragment. |
| `allowedProviderInstanceIds` | Optional nonempty allowlist of exact provider instances. Absence permits the configured native instance; an empty list is rejected. |

New users can start from `config/environments.example.json`, replacing placeholders and enabling only configured sources. The client does not rewrite profiles. Remote connections use batch authentication, strict host-key checking and a bounded connection timeout. Confirm your SSH route and known host key independently; the client does not create an SSH key or configure a VPN.

Run `t3oxide envs` to list enabled profiles. Replace `desk` below with the first column (`id`) for your profile. Use `doctor` to check the native identity and metadata access.

```sh
t3oxide doctor --env desk --json
t3oxide --env desk
```

An unavailable host is reported independently. It does not make a healthy environment's metadata disappear or authorize a fallback mutation on another host.

The oldest verified companion release is installer build `4d11b0cfabafe6c3`.
The handshake checks companion protocol 1, orchestration protocol 2, the
configured environment ID and a boolean write policy. Later builds can
connect if they also offer inclusive thread lists and read cancellation.
The Threads panel validates project inventory when it loads. The handshake's
`adapterRevision` identifies source. The installer computes a separate package hash.
Saved-data support is independent of the host handshake.
[State formats and recovery](docs/state-recovery.md)

## Prepare a new adapter host

This section is for a new host. Existing installations should preserve their identity, credential and operation journal and follow the update section below.

Use the ordinary account that owns the existing T3 instance, a checkout of this source, an existing Node **22.4 or newer** executable and the instance's loopback URL. The companion has no npm dependencies. It uses the host-local credential for authenticated native HTTP and WebSocket operations; credentials never belong in `environments.json`.

Create a dedicated credential through that installation's own T3 CLI, with `orchestration:read`, `orchestration:operate` and `filesystem:read` scopes. Consult the installed CLI's help because installation paths and supported flags vary. For versions supporting this command form, set `T3_CMD` to the installed executable and its instance options first:

```bash
umask 077
mkdir -p "$HOME/.config/t3oxide"
"${T3_CMD[@]}" auth session issue --token-only --label t3oxide --ttl 30d \
  --scope orchestration:read --scope orchestration:operate --scope filesystem:read \
  > "$HOME/.config/t3oxide/t3.token"
chmod 600 "$HOME/.config/t3oxide/t3.token"
```

The read scope for files supports native project defaults, refs and diff inspection. Keep the credential on the adapter host. Set `HOST_T3_BASE` to the existing instance's loopback origin, then explicitly choose the allowed write policy:

```sh
node scripts/install-host.mjs \
  --base-url "$HOST_T3_BASE" \
  --token-file "$HOME/.config/t3oxide/t3.token" \
  --enable-writes
```

Use `--read-only` in place of `--enable-writes` for read-only access. The installer verifies native identity, protocol and authenticated access before publishing a versioned companion under `~/.local/share/t3oxide/`. It keeps the host configuration private. Copy its output's `environmentId`, `node`, `adapter` and `hostConfig` values into the corresponding client profile, preserving exact spelling.

This is a host-local installation step, not a prerequisite for compiling or exercising fixture tests. The installer does not install Node, start T3 or replace native services.

## Themes

**Rex Native** uses the terminal canvas for buttons and selected rows. A leading bar marks the selected row. Rex supplies ANSI foreground colors and controls native terminal selection. The TUI supplies the editor selection style and message card background. Search for **Theme** in Actions
or use `/theme` to switch to Rex Native, Violet, Cyan, Lime or Custom. The
picker saves your choice in the client state for new panes. Use
`--theme rex-native|violet|cyan|lime|custom` to override it for a launch.
`--theme terminal` also selects Rex Native.

To add a custom theme, create `theme.json` beside `environments.json` (or your
`--config` file) and select **Custom**. Choose Custom again to reload the file.
Use ANSI color names such as `cyan`, `lightblue` and `black`, hex colors such as
`#55aacc`, or `reset` for the terminal default. Omitted roles use Rex Native.

```json
{
  "primary": "lightblue",
  "accent": "#55aacc",
  "selected_bg": "#55aacc",
  "selected_fg": "black"
}
```

Other roles are `secondary`, `text`, `text_dim`, `border`, `bg`, `success`,
`warning`, `error`, `surface`, `surface_hover` and `surface_text`.

## Interaction

Use [Switch, Threads and Needs you](docs/shortcuts.md) to find conversations and requests. Each writable pane has one active conversation. Rex owns tabs, splits and floats. Mouse capture supports navigation, scrolling and Unicode-aware editor selection. Use `--no-mouse` or **Toggle mouse** for native terminal text selection.

**Pin conversation** keeps a source in Pins across reading, runs and settlement. Navigation pins use the native `t3oxide:navigation-pin` tag. Existing native T3 shelf pins retain their separate behavior and are not imported into navigation Pins. Navigation Pin writes require the verified nightly `4179` contract; other server releases remain readable.

Enter inserts a newline. Use Ctrl+Enter, Ctrl+] or the Send button to send explicitly. Ctrl+Enter is the physically verified Rex alternative; the existing Rex Cmd+Enter pane shortcut stays available. Typed slash-command completion consumes Enter when choosing a command. Pasted commands and newlines remain draft text.

Choose **Edit draft externally** from Actions to use `VISUAL` or `EDITOR`. Edited text returns to the original conversation as a draft. An editor failure preserves the original draft and reports any retained temporary file.

Saved launch forms, existing batch receipts and exact pending operations remain available for recovery. Removed Context/batch-creation commands do not reactivate those workflows or execute saved inputs. Source/history and existing state are preserved.

See [Rex shortcuts](docs/shortcuts.md#rex) for placement and the optional editing mode.

## State and migration

The defaults are:

| Data | Location and owner |
| --- | --- |
| Profiles | `~/.config/t3oxide/environments.json`, read by the Rust client. |
| Rust drafts, recovery and UI preferences | `~/.config/t3oxide/rust-state.json`, shared by panes with one editor per exact source. |
| Host credential and configuration | Private files on each adapter host. |
| Exact adapter operation receipts | `operations-v1/` beside the host configuration. |
| Threads, runs, permissions, worktrees and queues | Native T3. |

`--config PATH` and `--state PATH` select explicit client files. A custom state path is useful for an isolated trial; keep it in a separate directory if you want an empty workspace without importing previous terminal state.

When the Rust state file does not exist, the client validates the sibling `go-drafts.json` and supported prompt/inbox sidecars, takes a shared source lock and writes the imported data to the Rust file. The original files' contents are retained. Close the previous client before migration. If the Rust file already exists, it is authoritative and is not reimported. Invalid or unsupported state fails explicitly; it is not replaced with an empty object. Unknown fields survive supported transactions.

Compose and launch edits save after a short idle interval and are flushed before leaving the relevant form, changing source or quitting. Each composer draft is limited to 64 KiB and 9,999 lines. Ordinary operation and Stop recovery records are separate. After a save error, correct the filesystem problem and retry leaving the form; a normal Ctrl+Q will not silently discard edits.

A saved uncertain operation may already have taken effect. Follow [Recovery](docs/shortcuts.md#recovery) to check the original action. Reconnect never resends it. Clearing a local record is a separate explicit choice after checking the native result. It does not undo T3 work.

## Updates and verification on your hosts

Rebuild the Rust executable from the desired revision. To update a configured
companion, run `node scripts/install-host.mjs` on that host from a supported
source revision. With no policy or identity flags, the installer retains the
existing configuration, token-file path and write setting and publishes a
versioned target. Reconnect the client to load the new modules. Retain the
previous compatible target and any installer lock until publication is complete
or reviewed.

Preserve all unresolved client records and `operations-v1/`. Its bounded durable receipts are recovery records, not a disposable cache. Replacing the frontend does not acknowledge or resolve an operation. An HTTP 401 rejects the configured credential; it does not establish expiry. Verify the actual host, endpoint/protocol and credential audience before requesting an authorized repair. Native MCP grants and generic HTTP credentials are separate; never borrow a token across them. Any approved replacement must preserve the intended environment and account, with earlier unknown effects reconciled under their original identities.

Run `doctor` for exact identity and metadata access, then open a conversation and observe a live update. Where writes are enabled, use a disposable native conversation to verify send, Stop and requests under that host's offered capabilities. Those checks require the actual local credential and SSH/terminal environment. The [verification record](docs/rust-verification.md) identifies which results were obtained with fixtures and which remain host-local acceptance checks.

### If Browse shows an environment as unavailable

Use your [profile ID](#reuse-existing-environment-profiles) in place of `desk`.
Run `t3oxide status --env desk` to check the handshake. Then run
`t3oxide doctor --env desk --json` to check the conversation list.
Browse and `doctor` request compact metadata on supported hosts. T3 leaves
out idle children and can omit older settled conversations. Browse also
skips inactive conversations settled more than seven days ago. Use
**Search T3** in Switch to find a child by name or **Settled** in
Conversation filters for older work. These filters leave T3 history intact.

- **Metadata timeout.** The companion started but could not read the list
  within 20 seconds. Check T3 on the companion host. Use Refresh once it responds.
- **Response exceeds the host safety limit.** Older companions reject lists
  over 16 MiB. [Update the companion](#updates-and-verification-on-your-hosts)
  on the affected host. The current version accepts metadata lists up to
  32 MiB. Reducing `--limit`
  only changes the page returned to the client.
