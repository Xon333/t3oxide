# t3oxide

T3 owns execution and state. The Node companion owns the versioned connection and host journal; SLT owns terminal input, focus and output. Workers never touch stdin or paint. See [architecture](docs/architecture.md) and [source reuse and licenses](docs/rust-source-reuse.md).

Verify source and revision before writing. Persist exact operation IDs, payloads and drafts before dispatch. Stop is independent. Never auto-retry an uncertain mutation, drop unknown state fields or erase recovery records. Keep credentials, private paths and transcripts out of Git.

Run `scripts/check-rust.sh`, `scripts/check.sh` and the [SLT terminal checks](docs/rust-verification.md). Build with `scripts/build-rust.sh`. Isolate work; merge, install or deploy only with authorization. [Fleet project standard](https://github.com/Xon333/fleet-foundation/blob/main/docs/policy/PROJECT-STANDARD.md).
