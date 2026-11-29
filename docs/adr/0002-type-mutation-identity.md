# Type mutation identity and recovery slots

Status: Accepted

## Context

The controller, wire transport, and journal each classified mutation names.
A boolean separated Stop from ordinary work. A historical Stop can occupy the
ordinary journal slot while its packet still needs Stop transport priority.

## Decision

Use one Rust mutation enum for operation names and a separate journal lane
enum for the persisted slot. Parse operation names at the wire and state
boundaries. Use the saved JSON payload as the acknowledgement identity so
unknown fields and original values survive recovery.

The admission and receipt module owns target checks, provider policy,
pre-dispatch journaling, and acknowledgement handling. T3 owns native effects.
Recovery looks up the original unique slot and uses the saved operation ID.

## Verification

Fixtures cover ambiguous journal slots, legacy Stop, independent Stop
admission, exact-payload reconciliation, and retention of newer drafts.
[Verification](../rust-verification.md)
