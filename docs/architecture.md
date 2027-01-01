# Terminal client architecture

T3 owns threads, worktrees, provider sessions, permissions, queues and execution. t3oxide is a Rust terminal client. Its Node companion connects to an existing native T3 server over loopback and keeps a host-side operation journal. Neither component is a scheduler. Closing a pane does not stop work T3 has accepted.

| Boundary | Implementation | What must remain true |
| --- | --- | --- |
| Profiles and transport | [profiles](../src/config.rs), [Rust wire](../src/wire.rs), [companion](../adapter/main.mjs), [native transport](../adapter/t3.mjs) | Local process or verified SSH stdio. Match the configured environment, both protocol versions and required features before using a connection. Tokens stay on the adapter host. |
| Navigation | [native shell](../adapter/navigation.mjs), [domain](../src/domain.rs), [dashboard](../src/app/dashboard.rs) | Thread identity includes the environment. Keep hosts independent; slow or missing metadata is not evidence that a thread is idle, settled or absent. Partial pages stay marked partial. |
| Conversation | [projection](../src/projection.rs), [native transport](../adapter/t3.mjs), [transcript](../src/app/transcript.rs) | A bounded snapshot may render before synchronization. Only the native completion marker makes it live. Validate source, revision, row keys and ordering before replacing state; request a fresh base on a gap. |
| UI and input | [SLT event loop](../src/app/slt.rs), [widgets](../src/slt_ui.rs), [Rex](../src/rex.rs) | SLT owns terminal output, input, editor and focus. Workers deliver bounded events; no second stdin reader. Rex owns tabs, splits, floats and key forwarding. A read-only view never takes the writer. |
| Human operations | [operation types](../src/operation.rs), [controller](../src/app/operations.rs), [native commands](../adapter/native.mjs), [journal](../adapter/journal.mjs) | Persist the exact source, ID and payload before dispatch. Stop has an independent lane. An ambiguous reply does not authorize another send. |
| Client state | [state](../src/state.rs), [locking](../src/state/lock.rs), [recovery](state-recovery.md) | Drafts, unassigned legacy inputs, read positions and pending operations are local. Client read state is not native settlement. An acknowledgement must not erase a newer edit. |

The companion can reuse one fresh, binding-matched descriptor for the first connection. It still obtains a ticket, opens a socket, reads the bounded snapshot and subscribes. It discards stale generations; a reconnect does not replay a mutation. Negotiated compressed view frames must fit the decoded byte limit. See [wire and native contract sources](rust-contracts.md) and [fixture and installed-host checks](rust-verification.md).

For installation and physical terminal checks use [the host guide](../NATIVE.md). For creation, preview and recovery use [native workflows](native-workflows.md); for user controls use [shortcuts](shortcuts.md). [Attribution and reuse](rust-source-reuse.md), [notices](../NOTICE) and [dependency checksums](dependencies.json) are separate from implementation guidance.
