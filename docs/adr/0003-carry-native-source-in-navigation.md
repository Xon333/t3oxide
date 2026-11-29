# Carry native source in navigation rows

Status: Accepted

## Context

The same native thread ID can exist on two hosts. SLT previously rebuilt a
separate lookup table for the same rows and returned a row index on activation.
The adapter recalculated the activity marker during sort comparisons and again
when rendering the page.

## Decision

Each displayed conversation row carries its exact source. SLT returns that
source for highlight and open actions. The controller verifies the environment
and resolves the source against its current selection or attachment. Transcript
keys also carry the attachment generation.

The adapter computes one activity record per eligible thread. Sorting and row
projection reuse that value. Its run classification distinguishes live work
from queued work so a queued turn can still show the previous native reply.

## Verification

Fixtures reorder rows with equal native thread IDs on different hosts.
The adapter fixture checks the activity result and the number of source reads
during sorting and page projection. [Verification](../rust-verification.md)
