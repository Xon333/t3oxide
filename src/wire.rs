//! Bounded companion-v1 NDJSON transport. A connection owns only its adapter process.
use crate::config::{Environment, valid_id};
use crate::operation::Mutation;
use anyhow::{Context, Result};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use crossbeam_channel::{Receiver, Sender, bounded};
use flate2::{Decompress, FlushDecompress, Status};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::mem;
use std::os::fd::AsRawFd;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

pub const MAX_FRAME_BYTES: usize = 384 * 1024;
pub const MAX_INPUT_BYTES: usize = 96 * 1024;
const MAX_EVENT_BYTES: usize = 2 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(50);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fault {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub uncertain: bool,
}
impl Fault {
    pub fn new(code: &str, message: impl Into<String>, uncertain: bool) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            uncertain,
        }
    }
}
impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Fault {}

#[derive(Debug)]
struct EventLease {
    bytes: usize,
    total: Arc<AtomicUsize>,
}
impl Drop for EventLease {
    fn drop(&mut self) {
        self.total.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

#[derive(Clone, Debug)]
pub struct Packet {
    pub v: u64,
    pub environment_id: String,
    pub id: String,
    pub event: String,
    pub data: Value,
    pub result: Value,
    pub error: Option<Fault>,
    _lease: Option<Arc<EventLease>>,
}
impl Packet {
    pub fn event(environment_id: &str, event: &str, data: Value) -> Self {
        Self {
            v: 1,
            environment_id: environment_id.into(),
            id: String::new(),
            event: event.into(),
            data,
            result: Value::Null,
            error: None,
            _lease: None,
        }
    }
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

type Reply = std::result::Result<Value, Fault>;
struct Pending {
    reply: Sender<Reply>,
    stop: bool,
    mutation: bool,
    cancellable: bool,
}
struct Frame {
    bytes: Vec<u8>,
    stop: bool,
}
#[derive(Default)]
struct Queues {
    pending: HashMap<String, Pending>,
    regular: VecDeque<Frame>,
    stop: VecDeque<Frame>,
    regular_writes: usize,
    stop_writes: usize,
}
enum ConnectionState {
    Handshaking,
    Verified { writable: bool, view_deflate: bool },
    Closed(Fault),
}
impl ConnectionState {
    fn check_access(&self, op: &str, mutation: Option<Mutation>) -> Result<(), Fault> {
        if op != "hello" && !matches!(self, Self::Verified { .. }) {
            return Err(Fault::new(
                "incompatible",
                "verify the environment handshake before requesting work",
                false,
            ));
        }
        if (mutation.is_some() || op == "image-chunk")
            && !matches!(self, Self::Verified { writable: true, .. })
        {
            return Err(Fault::new(
                "read_only",
                "this verified environment has not enabled human mutations",
                false,
            ));
        }
        Ok(())
    }

    fn verify(&mut self, writable: bool, view_deflate: bool) {
        match self {
            Self::Handshaking | Self::Verified { .. } => {
                *self = Self::Verified {
                    writable,
                    view_deflate,
                };
            }
            Self::Closed(_) => {}
        }
    }
}

struct Transport {
    state: ConnectionState,
    queues: Queues,
    child: Option<Child>,
}
struct Inner {
    environment: Environment,
    transport: Mutex<Transport>,
    handles: AtomicUsize,
    wake: Sender<()>,
    events: Mutex<Option<Sender<Packet>>>,
    event_bytes: Arc<AtomicUsize>,
}
impl Inner {
    fn lock_transport(&self) -> MutexGuard<'_, Transport> {
        self.transport
            .lock()
            .expect("adapter transport lock poisoned")
    }

    fn is_closed(&self) -> bool {
        matches!(self.lock_transport().state, ConnectionState::Closed(_))
    }
}

pub struct Connection {
    inner: Arc<Inner>,
    events: Receiver<Packet>,
}
impl Clone for Connection {
    fn clone(&self) -> Self {
        self.inner.handles.fetch_add(1, Ordering::Relaxed);
        Self {
            inner: self.inner.clone(),
            events: self.events.clone(),
        }
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        if self.inner.handles.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.close();
        }
    }
}

impl Connection {
    pub fn start(environment: Environment) -> Result<Self> {
        environment.validate()?;
        let mut child = environment
            .command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("start configured host adapter")?;
        let input = child.stdin.take().context("adapter input pipe missing")?;
        let output = child.stdout.take().context("adapter output pipe missing")?;
        let diagnostics = child
            .stderr
            .take()
            .context("adapter diagnostics pipe missing")?;
        // Nonblocking writes allow a deadline even when a helper stops consuming stdin.
        let descriptor = input.as_raw_fd();
        // SAFETY: descriptor is a live, owned ChildStdin and F_GETFL/F_SETFL do not take pointers.
        let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
        if flags < 0
            || unsafe { libc::fcntl(descriptor, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0
        {
            let error = io::Error::last_os_error();
            reap_adapter(child);
            return Err(error).context("set bounded adapter pipe writes");
        }
        let (wake, awake) = bounded(1);
        let (events, receiver) = bounded(1024);
        let inner = Arc::new(Inner {
            environment,
            transport: Mutex::new(Transport {
                state: ConnectionState::Handshaking,
                queues: Queues::default(),
                child: Some(child),
            }),
            handles: AtomicUsize::new(1),
            wake,
            events: Mutex::new(Some(events)),
            event_bytes: Arc::new(AtomicUsize::new(0)),
        });
        let writer = inner.clone();
        let writer_started = thread::Builder::new()
            .name("t3oxide-adapter-write".into())
            .spawn(move || {
                // Keep the child with the writer so shutdown can reap it without a shared lock.
                let child = writer
                    .lock_transport()
                    .child
                    .take()
                    .expect("writer starts with the adapter child");
                write_input(&writer, input, awake);
                reap_adapter(child);
            });
        if let Err(error) = writer_started {
            let child = inner
                .lock_transport()
                .child
                .take()
                .expect("failed writer startup leaves the adapter child");
            reap_adapter(child);
            return Err(error).context("start adapter writer");
        }
        let reader = inner.clone();
        let readers_started = thread::Builder::new()
            .name("t3oxide-adapter-read".into())
            .spawn(move || read_output(&reader, output))
            .and_then(|_| {
                thread::Builder::new()
                    .name("t3oxide-adapter-stderr".into())
                    .spawn(move || {
                        let _ = io::copy(&mut BufReader::new(diagnostics), &mut io::sink());
                    })
            });
        if let Err(error) = readers_started {
            finish(
                &inner,
                Fault::new("disconnected", "host adapter could not start", false),
            );
            return Err(error).context("start adapter readers");
        }
        Ok(Self {
            inner,
            events: receiver,
        })
    }

    pub fn events(&self) -> Receiver<Packet> {
        self.events.clone()
    }
    pub fn is_closed(&self) -> bool {
        self.inner.is_closed()
    }
    pub fn is_verified(&self) -> bool {
        matches!(
            self.inner.lock_transport().state,
            ConnectionState::Verified { .. }
        )
    }
    pub fn fault(&self) -> Option<Fault> {
        match &self.inner.lock_transport().state {
            ConnectionState::Closed(fault) => Some(fault.clone()),
            ConnectionState::Handshaking | ConnectionState::Verified { .. } => None,
        }
    }
    pub fn environment(&self) -> &Environment {
        &self.inner.environment
    }

    pub fn close(&self) {
        finish(
            &self.inner,
            Fault::new(
                "disconnected",
                "connection closed; unacknowledged operations remain saved",
                true,
            ),
        );
    }

    pub fn hello(&self) -> Reply {
        self.request("hello", json!({}), None)
    }

    /// Never retries. Mutation callers must first commit the exact packet to State.
    pub fn request(&self, op: &str, fields: Value, id: Option<&str>) -> Reply {
        self.request_with_timeout(op, fields, id, REQUEST_TIMEOUT)
    }

    pub fn request_with_timeout(
        &self,
        op: &str,
        fields: Value,
        id: Option<&str>,
        timeout: Duration,
    ) -> Reply {
        self.request_inner(op, fields, id, timeout, None)
    }

    pub(crate) fn request_cancellable(
        &self,
        op: &str,
        fields: Value,
        id: &str,
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> Reply {
        self.request_inner(op, fields, Some(id), timeout, Some(cancelled))
    }

    fn request_inner(
        &self,
        op: &str,
        fields: Value,
        id: Option<&str>,
        timeout: Duration,
        cancelled: Option<&AtomicBool>,
    ) -> Reply {
        let mutation = Mutation::parse(op);
        let cancellable = mutation.is_none() && !matches!(op, "hello" | "image-chunk");
        if mutation.is_none()
            && !matches!(
                op,
                "hello"
                    | "image-chunk"
                    | "list"
                    | "scheduled-tasks"
                    | "watch"
                    | "history"
                    | "models"
                    | "activity"
                    | "review-item"
                    | "inspect-item"
                    | "projects"
                    | "launch-defaults"
                    | "search-files"
                    | "thread-review"
                    | "thread-preview"
                    | "native-defaults"
            )
        {
            return Err(Fault::new(
                "invalid_request",
                "unsupported companion operation",
                false,
            ));
        }
        let accept_view_deflate = {
            let transport = self.inner.lock_transport();
            transport.state.check_access(op, mutation)?;
            op == "watch"
                && matches!(
                    transport.state,
                    ConnectionState::Verified {
                        view_deflate: true,
                        ..
                    }
                )
        };
        if mutation.is_some() && id.is_none() {
            return Err(Fault::new(
                "invalid_request",
                "mutations require an explicit durable operation identity",
                false,
            ));
        }
        let id = id.map(str::to_owned).unwrap_or_else(new_id);
        if !valid_id(&id, 4096) {
            return Err(Fault::new("invalid_request", "invalid request ID", false));
        }
        let Value::Object(mut object) = fields else {
            return Err(Fault::new(
                "invalid_request",
                "request fields must be an object",
                false,
            ));
        };
        object.insert("v".into(), json!(1));
        object.insert("id".into(), json!(id));
        object.insert("op".into(), json!(op));
        if accept_view_deflate {
            object.insert("acceptViewDeflate".into(), json!(true));
        }
        object.insert(
            "environmentId".into(),
            json!(self.inner.environment.environment_id),
        );
        let mut bytes = serde_json::to_vec(&object)
            .map_err(|_| Fault::new("invalid_request", "request could not be encoded", false))?;
        if bytes.len() > MAX_INPUT_BYTES {
            return Err(Fault::new(
                "too_large",
                "request exceeds 96 KiB; nothing sent",
                false,
            ));
        }
        bytes.push(b'\n');
        let (reply, response) = bounded(1);
        {
            let mut transport = self.inner.lock_transport();
            if matches!(transport.state, ConnectionState::Closed(_)) {
                return Err(Fault::new(
                    "disconnected",
                    "not connected; nothing sent",
                    false,
                ));
            }
            transport.state.check_access(op, mutation)?;
            // A queued worker can reach admission after the composer has changed.
            if cancelled.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                return Err(Fault::new("cancelled", "File search dismissed.", false));
            }
            let queues = &mut transport.queues;
            let stop = mutation == Some(Mutation::Stop);
            let count = queues.pending.values().filter(|p| p.stop == stop).count();
            if queues.pending.contains_key(&id)
                || (stop && (count >= 1 || queues.stop_writes >= 1))
                || (!stop && (count >= 8 || queues.regular_writes >= 8))
            {
                return Err(Fault::new(
                    "backpressure",
                    "request lane is full; nothing sent",
                    false,
                ));
            }
            queues.pending.insert(
                id.clone(),
                Pending {
                    reply,
                    stop,
                    mutation: mutation.is_some(),
                    cancellable,
                },
            );
            let frame = Frame { bytes, stop };
            if stop {
                queues.stop.push_back(frame);
                queues.stop_writes += 1;
            } else {
                queues.regular.push_back(frame);
                queues.regular_writes += 1;
            }
        }
        let _ = self.inner.wake.try_send(());
        let result = match response.recv_timeout(timeout) {
            Ok(result) => result,
            Err(_) => match response.try_recv() {
                Ok(result) => result,
                Err(_) => {
                    if cancellable {
                        self.cancel_read(&id);
                    }
                    Err(Fault::new(
                        if self.is_closed() {
                            "disconnected"
                        } else {
                            "timeout"
                        },
                        if mutation.is_some() {
                            "no acknowledgement; acceptance is unknown—recover only the saved operation ID"
                        } else {
                            "read did not complete; refresh to acquire current native state"
                        },
                        mutation.is_some(),
                    ))
                }
            },
        };
        self.inner.lock_transport().queues.pending.remove(&id);
        if op == "hello" {
            let hello = result?;
            if hello["protocol"] != 1
                || hello["orchestrationProtocol"] != 2
                || hello["environmentId"].as_str()
                    != Some(self.inner.environment.environment_id.as_str())
                || !hello["writesEnabled"].is_boolean()
            {
                let fault = Fault::new(
                    "incompatible",
                    "adapter handshake does not match companion v1 / orchestration v2 / configured environment",
                    false,
                );
                finish(&self.inner, fault.clone());
                return Err(fault);
            }
            if hello["features"]["readCancellation"] != true
                || hello["features"]["inclusiveThreadList"] != true
            {
                let fault = Fault::new(
                    "upgrade-required",
                    "host companion upgrade required: install build 4d11b0cfabafe6c3 or later with inclusive thread lists and read cancellation",
                    false,
                );
                finish(&self.inner, fault.clone());
                return Err(fault);
            }
            self.inner.lock_transport().state.verify(
                hello["writesEnabled"] == true,
                hello["features"]["viewDeflate"] == true,
            );
            return Ok(hello);
        }
        result
    }

    pub fn cancel_read(&self, id: &str) {
        if !valid_id(id, 4096) {
            return;
        }
        let mut transport = self.inner.lock_transport();
        if !matches!(transport.state, ConnectionState::Verified { .. }) {
            return;
        }
        let queues = &mut transport.queues;
        let Some(pending) = queues.pending.get(id).filter(|pending| pending.cancellable) else {
            return;
        };
        // A stalled remote read must not occupy a foreground worker after the
        // human dismisses it. Never release or cancel a mutation/hello waiter.
        let _ = pending.reply.try_send(Err(Fault::new(
            "cancelled",
            "read dismissed; no native mutation was cancelled",
            false,
        )));
        if queues.regular_writes >= 16 {
            return;
        }
        let mut bytes = serde_json::to_vec(
            &json!({"v":1,"environmentId":self.inner.environment.environment_id,
            "id":new_id(),"op":"cancel-read","requestId":id}),
        )
        .expect("JSON control frame");
        bytes.push(b'\n');
        queues.regular.push_back(Frame { bytes, stop: false });
        queues.regular_writes += 1;
        drop(transport);
        let _ = self.inner.wake.try_send(());
    }
}

fn finish(inner: &Inner, fault: Fault) {
    let mut transport = inner.lock_transport();
    if matches!(transport.state, ConnectionState::Closed(_)) {
        return;
    }
    transport.state = ConnectionState::Closed(fault.clone());
    let queues = mem::take(&mut transport.queues);
    drop(transport);

    for pending in queues.pending.into_values() {
        let mut failure = fault.clone();
        failure.uncertain = pending.mutation;
        let _ = pending.reply.try_send(Err(failure));
    }
    let _ = inner.wake.try_send(());
    // End the event stream after buffered frames, even if public handles remain.
    let events = inner
        .events
        .lock()
        .expect("adapter event lock poisoned")
        .take();
    drop(events);
}

fn reap_adapter(mut child: Child) {
    // Only the adapter child belongs to this connection. Native T3 runs keep their owner.
    let _ = child.kill();
    let _ = child.wait();
}

fn write_input(inner: &Inner, mut input: ChildStdin, awake: Receiver<()>) {
    loop {
        let frame = {
            let mut transport = inner.lock_transport();
            if matches!(transport.state, ConnectionState::Closed(_)) {
                return;
            }
            let queues = &mut transport.queues;
            queues
                .stop
                .pop_front()
                .or_else(|| queues.regular.pop_front())
        };
        let Some(frame) = frame else {
            let _ = awake.recv();
            continue;
        };
        let deadline = Instant::now() + WRITE_TIMEOUT;
        let mut bytes = frame.bytes.as_slice();
        while !bytes.is_empty() && !inner.is_closed() {
            match input.write(bytes) {
                Ok(0) => {
                    finish(
                        inner,
                        Fault::new("disconnected", "adapter input ended during a frame", true),
                    );
                    return;
                }
                Ok(n) => bytes = &bytes[n..],
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        finish(
                            inner,
                            Fault::new(
                                "timeout",
                                "adapter input stalled; unacknowledged operations remain saved",
                                true,
                            ),
                        );
                        return;
                    }
                    let mut descriptor = libc::pollfd {
                        fd: input.as_raw_fd(),
                        events: libc::POLLOUT,
                        revents: 0,
                    };
                    // SAFETY: one live descriptor, valid pointer to one pollfd, finite 50ms wait.
                    unsafe {
                        libc::poll(&mut descriptor, 1, 50);
                    }
                }
                Err(_) => {
                    finish(
                        inner,
                        Fault::new(
                            "disconnected",
                            "adapter input closed; acceptance is unknown",
                            true,
                        ),
                    );
                    return;
                }
            }
        }
        let mut transport = inner.lock_transport();
        let queues = &mut transport.queues;
        if frame.stop {
            queues.stop_writes = queues.stop_writes.saturating_sub(1);
        } else {
            queues.regular_writes = queues.regular_writes.saturating_sub(1);
        }
    }
}

fn read_frame(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut frame = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return if frame.is_empty() {
                Ok(None)
            } else {
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "adapter output ended with an incomplete frame",
                ))
            };
        }
        let newline = available.iter().position(|b| *b == b'\n');
        let count = newline.unwrap_or(available.len());
        if frame.len() + count > MAX_FRAME_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "adapter frame exceeds 384 KiB",
            ));
        }
        frame.extend_from_slice(&available[..count]);
        reader.consume(count + usize::from(newline.is_some()));
        if newline.is_some() {
            return Ok(Some(frame));
        }
    }
}

fn parse_output_frame(
    frame: &[u8],
    environment_id: &str,
    accepts_deflate: impl FnOnce() -> bool,
) -> Result<(Value, usize), Fault> {
    let parse = |bytes: &[u8]| -> Result<Value, Fault> {
        let value: Value = serde_json::from_slice(bytes).map_err(|_| {
            Fault::new(
                "incompatible",
                "adapter frame is not valid UTF-8 JSON",
                true,
            )
        })?;
        if !value.is_object() || value["v"] != 1 || value["environmentId"] != environment_id {
            return Err(Fault::new(
                "identity_mismatch",
                "adapter protocol or environment identity does not match",
                true,
            ));
        }
        Ok(value)
    };
    let outer = parse(frame)?;
    let Some(envelope) = outer.get("viewDeflate") else {
        return Ok((outer, frame.len()));
    };
    let invalid = || Fault::new("incompatible", "invalid compressed adapter view", true);
    if !accepts_deflate() || outer.get("id").is_some() || outer.get("event").is_some() {
        return Err(invalid());
    }
    let size = envelope["bytes"]
        .as_u64()
        .filter(|&bytes| bytes > 0 && bytes <= MAX_FRAME_BYTES as u64)
        .ok_or_else(invalid)? as usize;
    let body = envelope["body"].as_str().ok_or_else(invalid)?;
    let compressed = STANDARD.decode(body).map_err(|_| invalid())?;
    // Allow room to detect output past the declared size and require stream completion.
    let mut decoded = vec![0; size + 1];
    let mut inflater = Decompress::new(true);
    let status = inflater
        .decompress(&compressed, &mut decoded, FlushDecompress::Finish)
        .map_err(|_| invalid())?;
    if status != Status::StreamEnd
        || inflater.total_in() != compressed.len() as u64
        || inflater.total_out() != size as u64
    {
        return Err(invalid());
    }
    let packet = parse(&decoded[..size])?;
    if !matches!(packet["event"].as_str(), Some("view" | "delta")) || packet.get("id").is_some() {
        return Err(invalid());
    }
    Ok((packet, size.max(frame.len())))
}

fn read_output(inner: &Inner, output: impl Read) {
    let mut reader = BufReader::with_capacity(32 * 1024, output);
    #[cfg(feature = "bench-trace")]
    let trace = crate::bench_trace::enabled();
    #[cfg(feature = "bench-trace")]
    let (mut received_bytes, mut transcript_bytes, mut saw_snapshot, mut saw_live) =
        (0, 0, false, false);
    loop {
        let frame = match read_frame(&mut reader) {
            Ok(Some(frame)) => frame,
            Ok(None) => {
                finish(
                    inner,
                    Fault::new("disconnected", "host adapter ended", true),
                );
                return;
            }
            Err(error) => {
                finish(inner, Fault::new("incompatible", error.to_string(), true));
                return;
            }
        };
        if frame.is_empty() {
            continue;
        }
        #[cfg(feature = "bench-trace")]
        let parse_start = trace.then(Instant::now);
        let (value, logical_bytes) =
            match parse_output_frame(&frame, &inner.environment.environment_id, || {
                matches!(
                    inner.lock_transport().state,
                    ConnectionState::Verified {
                        view_deflate: true,
                        ..
                    }
                )
            }) {
                Ok(frame) => frame,
                Err(error) => {
                    finish(inner, error);
                    return;
                }
            };
        #[cfg(feature = "bench-trace")]
        if let Some(start) = parse_start.filter(|_| !saw_live) {
            let parse_ns = start.elapsed().as_nanos();
            received_bytes += frame.len() + 1;
            let data = &value["data"];
            let event = value["event"].as_str();
            if matches!(event, Some("view" | "delta")) {
                transcript_bytes += frame.len() + 1;
                if event == Some("view") && !saw_snapshot {
                    saw_snapshot = true;
                    crate::bench_trace::record(
                        format!("snapshot {} {parse_ns}\n", frame.len() + 1).as_bytes(),
                    );
                }
                if data["live"] == true || data["metadata"]["live"] == true {
                    saw_live = true;
                    crate::bench_trace::record(
                        format!("live {received_bytes} {transcript_bytes}\n").as_bytes(),
                    );
                }
            }
        }
        let id = value["id"].as_str().filter(|id| valid_id(id, 4096));
        let event = value["event"]
            .as_str()
            .filter(|event| valid_id(event, 4096));
        if id.is_some() == event.is_some() {
            finish(
                inner,
                Fault::new(
                    "incompatible",
                    "adapter packet needs exactly one reply or event identity",
                    true,
                ),
            );
            return;
        }
        if let Some(id) = id {
            let result = if value.get("error").is_some_and(|v| !v.is_null()) {
                match serde_json::from_value::<Fault>(value["error"].clone()) {
                    Ok(fault)
                        if fault.code.len() <= 256 && fault.message.len() <= MAX_FRAME_BYTES =>
                    {
                        Err(fault)
                    }
                    _ => {
                        finish(
                            inner,
                            Fault::new("incompatible", "invalid adapter failure", true),
                        );
                        return;
                    }
                }
            } else if value["result"].is_object() {
                Ok(value["result"].clone())
            } else {
                finish(
                    inner,
                    Fault::new(
                        "incompatible",
                        "adapter acknowledgement is not an object",
                        true,
                    ),
                );
                return;
            };
            if let Some(pending) = inner.lock_transport().queues.pending.get(id) {
                let _ = pending.reply.try_send(result);
            }
        } else if let Some(event) = event {
            if !value["data"].is_object() {
                finish(
                    inner,
                    Fault::new("incompatible", "adapter event data is not an object", true),
                );
                return;
            }
            if event == "status"
                && let Some(writable) = value["data"]["writesEnabled"].as_bool()
                && let ConnectionState::Verified {
                    writable: current, ..
                } = &mut inner.lock_transport().state
            {
                *current = writable;
            }
            let previous = inner.event_bytes.fetch_add(logical_bytes, Ordering::AcqRel);
            let lease = Arc::new(EventLease {
                bytes: logical_bytes,
                total: inner.event_bytes.clone(),
            });
            if previous + logical_bytes > MAX_EVENT_BYTES {
                drop(lease);
                finish(
                    inner,
                    Fault::new(
                        "backpressure",
                        "event consumer stalled; reconnect for a fresh snapshot",
                        true,
                    ),
                );
                return;
            }
            let mut packet = Packet::event(
                &inner.environment.environment_id,
                event,
                value["data"].clone(),
            );
            packet._lease = Some(lease);
            let delivered = inner
                .events
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|events| events.try_send(packet).is_ok());
            if !delivered {
                finish(
                    inner,
                    Fault::new(
                        "backpressure",
                        "event consumer stalled; reconnect for a fresh snapshot",
                        true,
                    ),
                );
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Cursor;

    #[test]
    fn compressed_view_validates_negotiation_identity_and_decoded_bounds() {
        let env = "fixture-env";
        let packet = json!({"v":1,"environmentId":env,"event":"view","data":{"items":[]}});
        let serialized = serde_json::to_vec(&packet).unwrap();
        let wrap = |body: &[u8], size: usize| {
            serde_json::to_vec(&json!({
                "v":1, "environmentId":env, "viewDeflate":{"bytes":size,"body":STANDARD.encode(body)}
            }))
            .unwrap()
        };
        let compress = |payload: &[u8]| {
            let mut writer = ZlibEncoder::new(Vec::new(), Compression::fast());
            writer.write_all(payload).unwrap();
            writer.finish().unwrap()
        };
        let body = compress(&serialized);
        let size = serialized.len();
        let frame = wrap(&body, size);
        let (decoded, bytes) = parse_output_frame(&frame, env, || true).unwrap();
        assert_eq!(decoded, packet);
        assert_eq!(bytes, size.max(frame.len()));
        assert!(parse_output_frame(&frame, env, || false).is_err());
        assert!(parse_output_frame(&frame, "wrong-env", || true).is_err());
        for invalid_frame in [
            wrap(&body, size - 1),
            wrap(&body, size + 1),
            wrap(&body, MAX_FRAME_BYTES + 1),
            wrap(&body[..body.len() - 1], size),
            wrap(&[&body[..], &[0]].concat(), size),
        ] {
            assert!(parse_output_frame(&invalid_frame, env, || true).is_err());
        }
        for invalid_packet in [
            json!({"v":1,"environmentId":"wrong-env","event":"view","data":{}}),
            json!({"v":1,"environmentId":env,"id":"reply","result":{}}),
        ] {
            let serialized = serde_json::to_vec(&invalid_packet).unwrap();
            let invalid_frame = wrap(&compress(&serialized), serialized.len());
            assert!(parse_output_frame(&invalid_frame, env, || true).is_err());
        }
    }

    #[test]
    fn reader_rejects_unterminated_or_oversized_frames() {
        assert!(read_frame(&mut Cursor::new(b"{\"v\":1}")).is_err());
        assert!(read_frame(&mut Cursor::new(vec![b'x'; MAX_FRAME_BYTES + 1])).is_err());
        assert_eq!(
            read_frame(&mut Cursor::new(b"{}\n")).unwrap(),
            Some(b"{}".to_vec())
        );
    }
    #[test]
    fn late_verification_keeps_the_first_close_fault() {
        let fault = Fault::new("disconnected", "host adapter ended", true);
        let mut state = ConnectionState::Closed(fault.clone());
        state.verify(true, false);
        assert!(matches!(state, ConnectionState::Closed(closed) if closed == fault));
    }

    #[test]
    fn event_budget_is_released_only_after_last_packet_clone() {
        let total = Arc::new(AtomicUsize::new(100));
        let mut packet = Packet::event("env", "view", json!({}));
        packet._lease = Some(Arc::new(EventLease {
            bytes: 100,
            total: total.clone(),
        }));
        let other = packet.clone();
        drop(packet);
        assert_eq!(total.load(Ordering::Relaxed), 100);
        drop(other);
        assert_eq!(total.load(Ordering::Relaxed), 0);
    }
}

#[cfg(test)]
mod process_tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    fn helper(mode: &str) -> (PathBuf, Environment) {
        let directory = std::env::temp_dir().join(format!("t3oxide-wire-test-{}", new_id()));
        fs::create_dir(&directory).unwrap();
        let script = directory.join("adapter.mjs");
        fs::write(&script, r#"
import readline from 'node:readline';
const mode = process.argv.at(-1);
const output = object => process.stdout.write(JSON.stringify({v:1,environmentId:'native',...object})+'\n');
for await (const line of readline.createInterface({input:process.stdin})) {
 const r=JSON.parse(line);
 if (r.op==='hello') {
   output({event:'status',data:{state:'connected',writesEnabled:true}});
   output({id:r.id,result:{protocol:mode==='wrong-protocol'?99:1,orchestrationProtocol:2,environmentId:'native',writesEnabled:true,features:{readCancellation:mode!=='old-no-cancel',inclusiveThreadList:mode!=='old-no-inclusive'}}});
 } else if(r.op==='send') {
   output({event:'status',data:{state:'held',id:r.id,message:r.message}});
   if (mode==='ack-exit') { output({id:r.id,result:{sequence:42,operationId:r.id}});process.exit(0); }
 } else if(r.op==='stop') output({id:r.id,result:{sequence:43,operationId:r.id}});
 else if(r.op==='list') {
   if(mode==='cancel') { output({event:'status',data:{state:'read-held',id:r.id}}); }
   else if(mode==='foreign') process.stdout.write(JSON.stringify({v:1,environmentId:'other',id:r.id,result:{}})+'\n');
   else if(mode==='oversize') process.stdout.write('x'.repeat(384*1024+1)+'\n');
   else output({id:r.id,result:{threads:[],received:r}});
 } else if(r.op==='cancel-read') output({event:'status',data:{state:'cancelled-read',requestId:r.requestId}});
}
"#).unwrap();
        let node = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|p| p.join("node"))
            .find(|p| p.is_file())
            .expect("Node is required for adapter tests");
        // Configuration is an opaque host path to the transport; the test helper
        // uses its basename as a scenario selector and never reads user state.
        let mode_path = directory.join(mode);
        let env = Environment {
            id: "test-profile".into(),
            label: "Test".into(),
            environment_id: "native".into(),
            ssh_destination: None,
            node: node.to_string_lossy().into(),
            adapter: script.to_string_lossy().into(),
            host_config: mode_path.to_string_lossy().into(),
            web_url: None,
            enabled: true,
            default_for_new: false,
            allowed_provider_instance_ids: None,
        };
        // Normalize the absolute --config argument to the scenario name.
        let script_text = fs::read_to_string(&script).unwrap().replace(
            "process.argv.at(-1);",
            "process.argv.at(-1).split('/').at(-1);",
        );
        fs::write(&script, script_text).unwrap();
        (directory, env)
    }
    fn wait_state(events: &Receiver<Packet>, state: &str) -> Packet {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let packet = events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("expected fixture event");
            if packet.data["state"] == state {
                return packet;
            }
        }
    }
    #[test]
    fn stop_overtakes_an_unacknowledged_ordinary_request_without_rewriting_id() {
        let (directory, env) = helper("hold");
        let connection = Connection::start(env).unwrap();
        connection.hello().unwrap();
        let events = connection.events();
        let sending = connection.clone();
        let pending = thread::spawn(move || {
            sending.request_with_timeout(
                "send",
                json!({"threadId":"a","message":"exact 🦀"}),
                Some("saved-send"),
                Duration::from_millis(500),
            )
        });
        let held = wait_state(&events, "held");
        assert_eq!(held.data["id"], "saved-send");
        assert_eq!(held.data["message"], "exact 🦀");
        let stopped = connection
            .request_with_timeout(
                "stop",
                json!({"threadId":"a"}),
                Some("saved-stop"),
                Duration::from_secs(2),
            )
            .unwrap();
        assert_eq!(stopped["operationId"], "saved-stop");
        let failure = pending.join().unwrap().unwrap_err();
        assert!(failure.uncertain);
        connection.close();
        drop(connection);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn handshake_rejects_early_connected_status_and_wrong_protocol() {
        let (directory, env) = helper("wrong-protocol");
        let connection = Connection::start(env).unwrap();
        assert!(connection.hello().is_err());
        assert!(!connection.is_verified());
        let error = connection
            .request("send", json!({"threadId":"a"}), Some("durable"))
            .unwrap_err();
        assert!(!error.uncertain);
        connection.close();
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn older_companion_is_rejected_before_dispatch_with_upgrade_message() {
        for mode in ["old-no-cancel", "old-no-inclusive"] {
            let (directory, env) = helper(mode);
            let connection = Connection::start(env).unwrap();
            let failure = connection.hello().unwrap_err();
            assert_eq!(failure.code, "upgrade-required");
            assert!(failure.message.contains("4d11b0cfabafe6c3"));
            assert!(!connection.is_verified());
            assert!(
                !connection
                    .request("send", json!({"threadId":"a"}), Some("durable"))
                    .unwrap_err()
                    .uncertain
            );
            connection.close();
            fs::remove_dir_all(directory).unwrap();
        }
    }

    #[test]
    fn read_timeout_cancels_original_id() {
        let (directory, env) = helper("cancel");
        let connection = Connection::start(env).unwrap();
        connection.hello().unwrap();
        let events = connection.events();
        let error = connection
            .request_with_timeout(
                "list",
                json!({}),
                Some("read-original"),
                Duration::from_millis(60),
            )
            .unwrap_err();
        assert!(!error.uncertain);
        let cancelled = wait_state(&events, "cancelled-read");
        assert_eq!(cancelled.data["requestId"], "read-original");
        connection.close();
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn explicit_cancel_releases_waiter_and_cannot_cancel_a_mutation() {
        let (directory, env) = helper("cancel");
        let connection = Connection::start(env).unwrap();
        connection.hello().unwrap();
        let events = connection.events();
        let worker = connection.clone();
        let (result, received) = bounded(1);
        let thread = thread::spawn(move || {
            result
                .send(worker.request_with_timeout(
                    "list",
                    json!({}),
                    Some("dismissed"),
                    Duration::from_secs(30),
                ))
                .unwrap();
        });
        wait_state(&events, "read-held");
        connection.cancel_read("dismissed");
        let error = received
            .recv_timeout(Duration::from_millis(250))
            .unwrap()
            .unwrap_err();
        assert_eq!(error.code, "cancelled");
        assert!(!error.uncertain);
        thread.join().unwrap();
        let worker = connection.clone();
        let (result, received) = bounded(1);
        let thread = thread::spawn(move || {
            result
                .send(worker.request_with_timeout(
                    "send",
                    json!({"threadId":"a","message":"original"}),
                    Some("saved-write"),
                    Duration::from_secs(30),
                ))
                .unwrap();
        });
        wait_state(&events, "held");
        connection.cancel_read("saved-write");
        assert!(received.recv_timeout(Duration::from_millis(50)).is_err());
        connection.close();
        assert!(
            received
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap_err()
                .uncertain
        );
        thread.join().unwrap();
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn shutdown_retires_pending_reads_and_mutations() {
        let (directory, env) = helper("cancel");
        let connection = Connection::start(env).unwrap();
        connection.hello().unwrap();
        let events = connection.events();
        let timeout = Duration::from_secs(3);
        thread::scope(|scope| {
            let read = scope.spawn(|| {
                connection.request_with_timeout("list", json!({}), Some("read"), timeout)
            });
            wait_state(&events, "read-held");
            let write = scope.spawn(|| {
                connection.request_with_timeout(
                    "send",
                    json!({"threadId":"a","message":"saved"}),
                    Some("write"),
                    timeout,
                )
            });
            wait_state(&events, "held");
            connection.close();

            let read_error = read.join().unwrap().unwrap_err();
            let write_error = write.join().unwrap().unwrap_err();
            assert_eq!(read_error.code, "disconnected");
            assert_eq!(write_error.code, "disconnected");
            assert!(!read_error.uncertain);
            assert!(write_error.uncertain);
        });
        assert!(connection.is_closed());
        assert!(!connection.is_verified());
        assert!(matches!(
            events.recv_timeout(timeout),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected)
        ));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn identity_mismatch_and_oversized_frames_fail_closed() {
        for mode in ["foreign", "oversize"] {
            let (directory, env) = helper(mode);
            let connection = Connection::start(env).unwrap();
            connection.hello().unwrap();
            assert!(connection.request("list", json!({}), None).is_err());
            assert!(connection.is_closed());
            connection.close();
            fs::remove_dir_all(directory).unwrap();
        }
    }
    #[test]
    fn final_ack_survives_immediate_adapter_exit() {
        let (directory, env) = helper("ack-exit");
        let connection = Connection::start(env).unwrap();
        connection.hello().unwrap();
        let reply = connection
            .request(
                "send",
                json!({"threadId":"a","message":"saved"}),
                Some("exact-op"),
            )
            .unwrap();
        assert_eq!(reply["operationId"], "exact-op");
        assert_eq!(reply["sequence"], 42);
        connection.close();
        fs::remove_dir_all(directory).unwrap();
    }
}
