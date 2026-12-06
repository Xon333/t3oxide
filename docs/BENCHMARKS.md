# Release benchmarks

Run from the repository root with Rust, Node 22.4 or newer, and `uv`.
The script builds the locked release and prints JSON.

```sh
scripts/bench-baseline.sh
```

Pass `--binary dist/t3oxide` to reuse a release built from the same commit.
Compare runs on the same machine and keep the JSON with the results.

## Workload

The release client opens a 100 × 32 PTY and starts the real Node companion.
The companion uses HTTP and WebSocket to reach a T3 protocol fixture on
loopback. Each process attaches to the same synthetic conversation.

- **Cold startup** uses a fresh client state directory. **Warm startup**
  relaunches the binary with the state saved by the cold launch.
- **First frame** ends when the terminal displays the Actions control.
  **Connect** ends when the fixture sends the native subscription sync marker.
- **First populated frame** ends when the first fixture message appears.
  Each startup metric starts just before the client process launches.
- **Native update to frame** starts when the fixture sends a WebSocket update
  and ends when its new text appears on screen. Send one update at a time.
- **Size** uses the release executable and the sum of the uncompressed
  adapter modules. Node, installation metadata and licenses are outside the sum.

Each run takes 10 paired startup samples and 30 updates. It reports the median
and nearest-rank p95. The timings include the companion's frame batching and
terminal emulation. Filesystem caches stay enabled. The workload uses no live
T3 server, SSH route, provider or Rex session.

## Measured baseline

- Machine — Apple arm64, MacBookPro18,3, macOS 27.2.1.
- Run — 2026-12-06 at 22:24 UTC on commit
  `85d99a43900b4ea9fb8a6421289a4539164f550d`.
- Command — `scripts/bench-baseline.sh` from a clean checkout.
- Toolchain — Rust 1.99.1, Node 24.22.3, Python 3.13.18.

| Metric | Samples | Median (ms) | p95 (ms) |
| --- | ---: | ---: | ---: |
| Cold first frame | 10 | 11.885 | 16.453 |
| Cold connect | 10 | 94.005 | 98.101 |
| Cold first populated frame | 10 | 120.843 | 126.422 |
| Warm first frame | 10 | 11.840 | 12.217 |
| Warm connect | 10 | 93.486 | 95.165 |
| Warm first populated frame | 10 | 102.931 | 104.664 |
| Native update to frame | 30 | 86.891 | 92.249 |

| Payload | Bytes |
| --- | ---: |
| Stripped release binary | 8,880,272 |
| Uncompressed adapter modules | 221,118 |
