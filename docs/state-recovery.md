# State and recovery

T3 owns conversations, runs, requests, execution, permissions, queues, worktrees
and native inbox disposition. The Rust client stores human input, unresolved
client operation identities and bounded presentation preferences. It does not
persist a second transcript, execution queue or task scheduler.

## Files and ownership

The client reads the existing version 1 `environments.json` profile file. Its
state file defaults to `~/.config/t3oxide/rust-state.json`; `--state` selects an
explicit alternative. The existing profile format and exact `environmentId`
binding remain unchanged. Independent panes share one compatible state file.
A short transaction lock covers reload, validation and publication of each
update. An update reads the latest on-disk value before applying its change.
It writes a private temporary file, fsyncs it, renames it atomically and then
fsyncs the directory. The file is limited to 2 MiB and a draft to 64 KiB.
Capacity errors preserve the prior state.

An OS lock reserves each exact native `[environmentId, threadId]` editor.
It also reserves that source's question form and model override. The lock
releases when the process releases the source or exits. Launch forms have
locks on their exact form keys. Rex can focus a verified pane using the writer's
live owner record. A short per-source admission lock keeps an ownership probe
from blocking the editor claim. Read-only floats skip editor ownership. Older clients take
the original state lock exclusively. Compatible clients hold it shared while
using a separate transaction lock.

When the Rust file is absent, the client can import the adjacent `go-drafts.json`
and its prompt-recall and inbox-preference sidecars. The import holds the Go
writer lock until it publishes the new Rust file. It validates known records and
preserves unknown fields. Invalid input stops the import. Ambiguous source keys
go to Recovery. The original files stay available, and an existing Rust file
takes precedence over them on startup.

## Thread identity migration

The client writes `threadIdentityVersion: 1` and stores draft, one-message
model, and imported launch keys as JSON pairs `[environmentId, threadId]`.
The second field names the original local source for a historical launch or
batch form. The client migrates an older Rust file under the transaction lock and
publishes the result in one atomic write. The Go main file and sidecars remain
unchanged. Use a separate copy of the pre-migration file for an older client.

The migration binds a slash-joined key only when it can establish one identity.
It recognizes older project launch forms with a saved defaults revision and
exact project source. For ambiguous keys, **Recovery** shows the original key
and value under **Unassigned**. Copy saved text from there, check its intended
destination, and restore it manually. The client retains the original record
and never assigns it using the current profile list.

The migration preserves exact operation payloads and their original lanes,
including an older Stop saved in the ordinary lane. The host journal and
native operation identities keep their existing format. An unsupported version
or an invalid migration reports an error and preserves the original file.

The on-demand host adapter retains its existing `operations-v1/` journal beside
its host configuration. That journal contains original operation fingerprints
and durable native receipts. It is recovery state, not disposable cache. Neither
client startup nor reconnect deletes it or replays writes.

## Human input

Ordinary drafts are qualified by exact native environment and thread. Launch
forms are also bound to their profile, native environment and project. Changing
a browsing scope leaves the exact draft destination and creation pin intact.
The on-demand question form uses the same verified source as the conversation.

Typing and bracketed paste schedule a 200 ms durable save. Source changes,
explicit actions and orderly exit flush relevant input. Native Rex close delivers a hangup, which wakes the SLT loop for the same orderly flush. Storage has
its own bounded worker, so an unavailable host cannot occupy the draft-saving
queue. Failed saves stay visible; sending requires a successful draft checkpoint.
A hard process kill before the debounce expires can lose the last unsaved edit;
no client can promise persistence before it writes.

A send captures the draft's edit generation as well as its exact bytes. Its
acknowledgement clears only that submitted generation. The submitted draft detaches before dispatch. A newer draft, even one
with identical text, is retained in the same atomic transaction that retires the
operation, records sent-prompt recall and consumes the matching one-message
model override. This closes the crash window between acknowledging a message
and restoring newer human input. Late acknowledgements remain bound to their
original source and cannot clear another environment's equal thread ID.

Prompt recall retains human-authored input with source identity and outcome. It
is not a transcript archive. Restoring or clearing a draft never sends it. A
source-qualified editor cache preserves caret, selection and undo within a
running client only when its bytes still equal the canonical draft. Durable
reading anchors use the native row identity and text digest; changed or absent
rows do not restore a misleading offset. Native diff reading positions also
require matching source and content evidence and never imply review completion.

External editing uses `VISUAL`, then `EDITOR`, then `vi`, with an argument parser
and no local shell. The terminal is restored while the editor runs; background
native events continue to drain. Text returns to the original source without
sending. Invalid UTF-8, oversized edits or unsuccessful editor exits preserve a
private recovery file and report its path.

## Mutation admission and receipts

Every mutation is saved before dispatch with its exact operation ID, original
payload, native environment and target. There is one ordinary pending lane and
one independent Stop lane per exact conversation. Historical environment slots remain readable by their original operation ID and lane. A pending operation owns its source across panes; other sources can proceed. Stop targets the reviewed native run
and requests native queue hold. A stalled ordinary action cannot consume Stop
admission. Requests can be answered only against the exact currently offered ID,
revision and decision schema; a generic reply or Reviewed action is not approval.

Ordinary conversation mutations require a verified writable connection and a
current live projection. History navigation disables them immediately. A fresh
snapshot and the matching navigation acknowledgement must establish the new
view before writes become available. Temporary dialogs do not cancel this
attachment acknowledgement. A sequence gap triggers fresh synchronization.

Host acknowledgement is distinct from an observed message, a provider response
and completed work. The receipt display correlates native message and run
identities before changing those labels. Thread visibility actions retain the
adapter's expected-revision preflight. The current native API does not provide
atomic compare-and-swap for visibility changes: another native client can still
race after that preflight. No stronger guarantee is claimed.

## Composer images

Each image has a private copy beside the client state file. Its record binds that copy to the exact environment, thread, draft generation, source path and SHA-256 digest. Upload uses acknowledged 48 KiB chunks. The host checks the size and digest before minting the native upload URL. Stop keeps its reserved lane during transfer.

The host saves the mint intent in `operations-v1-images/`. It records the native attachment ID before posting the bytes, and saves the receipt before replying. The signed URL stays in memory. An expired ticket leaves the private copy available through **Upload staged image**. For a lost reply, use **Recovery** to check the original upload. Recovery reads its host receipt or asks T3 about its exact asset ID. If the mint has no recorded identity, review and clear that operation before starting another upload.

Sending binds only the submitted images to the send operation. Acknowledgement retires those copies and preserves newer input. A rejected or explicitly cleared send exposes its images for **Restore image** or **Remove image**. If T3 has expired a previously uploaded asset, **Upload staged image** can upload the private copy again.

## Lost acknowledgements

A connection can fail after T3 accepted an operation. The original remains
pending. Startup and Reconnect perform reads only. Recover presents the exact
source, operation ID and payload before an explicit same-ID reconciliation.
A removed environment can be inspected but cannot silently use another profile.
A negative retry response does not prove the original attempt was rejected.

A definite first-attempt rejection may retire an operation that never took
effect. An uncertain result remains saved. Clearing a recovery record requires
explicit review and confirmation; it does not resend, undo or cancel native work,
and it preserves the human draft. Clearing never invents an acknowledged receipt.

A native launch records its new thread ID and complete reviewed defaults before
dispatch. Reconciliation uses that same ID and original payload. Matching native
evidence or the adapter's durable matching receipt establishes acceptance; a
matching title alone does not. A late launch acknowledgement retires only its
matching saved form. It cannot erase a newer form, replace a changed workspace
selection or redirect a user who moved to another conversation or opened another
dialog. Saved and imported forms remain accessible through Saved launch forms.

## Retained inputs from removed workflows

Native attention and work status are read from source-qualified metadata. Viewing,
scrolling and searching do not answer or settle a task. The reduced client does
not create a local task queue, rank dependencies, accumulate Context/fael records
or append orchestration instructions to the human prompt.

Previously saved launch forms, batch receipts and exact pending launch operations
remain accessible as recovery evidence. A historical batch form stays read-only; ordinary New saves in a separate native-conversation form slot so it cannot replace that input or inherit its batch binding. Acknowledgements retain the exact original form key. Opening historical inputs never submits remaining
human text automatically or restarts a batch-task creation loop. Unknown effects
retain their original identity and require explicit reconciliation. Removed catalog
entries do not delete drafts, preference fields, receipts or historical files.

Local image-review feedback is independent of client drafts and native questions.
The existing optional Rex utility keeps its own deck binding, comments, drafts and
history. A deliberate exact-file read/return to the original thread is separate
from a native send or approval; closing a review does not mean native delivery.

## Verification boundary

See [Rust verification](rust-verification.md) for executable test evidence and
[contracts](rust-contracts.md) for pinned native sources. The implementation work
uses disposable state and synthetic native endpoints; it does not touch installed
services or user files. Any later installation must preserve existing state and
journals. Replacing an executable does not undo a native effect or resolve an
uncertain operation.
