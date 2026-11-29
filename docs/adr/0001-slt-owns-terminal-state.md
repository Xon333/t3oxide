# Keep terminal state in SLT

Status: Accepted

## Context

The client needs one terminal loop for conversations and native questions.
The old Ratatui renderer and test input loop could report success while the
shipped SLT path behaved differently. The controller still passed every edit
through a second editor model.

## Decision

SLT owns input, rendering, focus, caret, selection, and undo. The controller
keeps exact draft text for autosave and dispatch. It reads scrolling geometry
from SLT and preserves a coordinate only with the original source and content
evidence. The state store owns durable text and recovery records.

Retire the unused terminal path after moving relevant checks to SLT. Enforce
byte and logical line bounds before SLT changes a selection or its undo history.
Keep the installed adapter protocol and saved state formats.

## Verification

Use the SLT test backend and the real PTY suite for input and reading behavior.
The integration suite checks draft bytes and operation identities after restart.
[Verification](../rust-verification.md)
