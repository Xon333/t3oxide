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

## macOS arm64 baseline

- Machine — Apple arm64, MacBookPro18,3, macOS 27.2.1.
- Run — 2026-12-06 at 22:27 UTC on commit
  `289c14d9c983b2e971f2777859a8661d392a6fbe`.
- Command — `scripts/bench-baseline.sh` from a clean checkout.
- Toolchain — Rust 1.99.1, Node 24.22.3, Python 3.13.18.

| Metric | Samples | Median (ms) | p95 (ms) |
| --- | ---: | ---: | ---: |
| Cold first frame | 10 | 12.025 | 16.638 |
| Cold connect | 10 | 93.343 | 93.937 |
| Cold first populated frame | 10 | 120.555 | 133.597 |
| Warm first frame | 10 | 11.579 | 11.881 |
| Warm connect | 10 | 93.233 | 94.586 |
| Warm first populated frame | 10 | 102.941 | 104.085 |
| Native update to frame | 30 | 89.233 | 93.323 |

| Payload | Bytes |
| --- | ---: |
| Stripped release binary | 8,880,272 |
| Uncompressed adapter modules | 221,118 |

## Linux x86_64 baseline

- Machine — Intel Core i5-8265U, Debian 13, Linux 7.1.8.
- Run — 2026-12-06 at 22:36 UTC on commit
  `289c14d9c983b2e971f2777859a8661d392a6fbe`.
- Command — `t3-check -- bash -ec 'scripts/bench-baseline.sh --binary "$TMPDIR/target/release/t3oxide"'`.
  The run reused the locked release built for verification.
- Toolchain — Rust 1.99.1, Node 24.22.3, Python 3.13.5.

| Metric | Samples | Median (ms) | p95 (ms) |
| --- | ---: | ---: | ---: |
| Cold first frame | 10 | 24.811 | 33.668 |
| Cold connect | 10 | 168.382 | 222.962 |
| Cold first populated frame | 10 | 194.280 | 237.134 |
| Warm first frame | 10 | 25.733 | 34.873 |
| Warm connect | 10 | 168.430 | 245.184 |
| Warm first populated frame | 10 | 181.863 | 256.274 |
| Native update to frame | 30 | 84.114 | 87.449 |

The stripped release binary measured 10,777,792 bytes. The uncompressed
adapter modules measured 221,118 bytes.

## Heavy thread experiment

Run `scripts/bench-baseline.sh --heavy` on baseline commit `0150af1` and
the compression commit `344e83f`. The command builds a release with numeric
timing probes. The reference runs used a MacBookPro18,3 (arm64), Rust 1.99.1,
Node 24.22.3 and Python 3.13.18.

The deterministic fixture generates 385 native-shaped visible rows (3,920,346
bytes of row JSON), including Markdown, ANSI test logs and source IDs. The
initial native window returned 45 rows with compact IDs and deduplicated
message bodies. Two pending offers are available independently of scrollback.
The fixture follows the pinned T3 v2 history and snapshot contracts. It uses
generated text and a loopback server.

Each run starts the real companion and opens the conversation in a 100 × 32
PTY. Ten cold/warm pairs alternate a fresh state directory with a relaunch
using that directory. The thread-connection count includes NDJSON framing,
hello, watch and transcript events through the first live revision. The
independent workspace metadata connection is outside this count. The native
HTTP metric counts the response body. The client snapshot parse includes
decompression when enabled. The draw probe measures the first populated SLT
callback, including event handling and layout. The visible frame measurement
also includes subprocess startup, scheduling, terminal output and emulation.

| Metric | Before | After | Reduction |
| --- | ---: | ---: | ---: |
| Initial thread connection through live sync (bytes) | 58,640 | 11,334 | 80.67% |
| Initial transcript events through live sync (bytes) | 56,932 | 9,607 | 83.13% |
| First transcript snapshot (bytes) | 47,438 | 7,440 | 84.32% |
| Native bounded HTTP response body (bytes) | 517,303 | 517,303 | 0.00% |
| Cold first populated frame, median (ms) | 127.528 | 131.180 | -2.86% |
| Cold first populated frame, p95 (ms) | 132.134 | 132.492 | -0.27% |
| Warm first populated frame, median (ms) | 122.046 | 121.777 | 0.22% |
| Warm first populated frame, p95 (ms) | 122.408 | 122.507 | -0.08% |
| Cold snapshot parse, median (ms) | 0.112 | 0.209 | -86.61% |
| Warm snapshot parse, median (ms) | 0.115 | 0.206 | -79.13% |
| Cold first draw callback, median (ms) | 10.196 | 11.098 | -8.85% |
| Warm first draw callback, median (ms) | 1.687 | 1.678 | 0.53% |
| Cold parse + draw, median (ms) | 10.316 | 11.301 | -9.55% |
| Warm parse + draw, median (ms) | 1.795 | 1.880 | -4.74% |
| Native update to visible frame, median (ms) | 93.664 | 93.735 | -0.08% |

A lower value gives a positive reduction. The isolated 8 KiB tail trial reduced
initial thread-connection bytes to 26,063 (55.55%). Its cold and warm medians
were 129.836 ms and 121.771 ms. The lossless zlib trial gave the largest
measured reduction with the original 48 KiB latest transcript budget. The
native snapshot still dominates the bytes fetched during an open, and the
loopback run shows no material first-frame speedup.

For a follow-up under 400 handwritten lines, carry the negotiated encoder,
bounded Rust decoder and focused fallback and history checks. Keep the heavy
workload and probes in the benchmark substrate. The generated lockfile and
dependency attribution accompany the dependency.
