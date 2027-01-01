use super::*;

#[cfg(all(feature = "crossterm", unix))]
static REPLY_READ_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(all(feature = "crossterm", unix))]
struct NonblockingFdGuard<'a, Fd: rustix::fd::AsFd> {
    fd: &'a Fd,
    original: rustix::fs::OFlags,
    changed: bool,
}

#[cfg(all(feature = "crossterm", unix))]
impl<'a, Fd: rustix::fd::AsFd> NonblockingFdGuard<'a, Fd> {
    fn new(fd: &'a Fd) -> rustix::io::Result<Self> {
        let original = rustix::fs::fcntl_getfl(fd)?;
        let changed = !original.contains(rustix::fs::OFlags::NONBLOCK);
        if changed {
            rustix::fs::fcntl_setfl(fd, original | rustix::fs::OFlags::NONBLOCK)?;
        }
        Ok(Self {
            fd,
            original,
            changed,
        })
    }
}

#[cfg(all(feature = "crossterm", unix))]
impl<Fd: rustix::fd::AsFd> Drop for NonblockingFdGuard<'_, Fd> {
    fn drop(&mut self) {
        if self.changed {
            let _ = rustix::fs::fcntl_setfl(self.fd, self.original);
        }
    }
}

#[cfg(feature = "crossterm")]
pub(super) fn read_stdin_reply(
    request: &str,
    timeout: Duration,
    is_complete: impl FnMut(&[u8]) -> bool,
) -> Option<String> {
    crate::event::reply::query(request, timeout, is_complete)
}

#[cfg(unix)]
pub(crate) fn read_pending_input(
    timeout: Duration,
    mut complete: impl FnMut(&[u8]) -> bool,
) -> Vec<u8> {
    let _guard = REPLY_READ_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    read_reply_from_fd(&io::stdin(), Instant::now() + timeout, &mut complete)
}

#[cfg(all(feature = "crossterm", unix))]
pub(super) fn read_reply_from_fd<Fd: rustix::fd::AsFd>(
    fd: &Fd,
    deadline: Instant,
    is_complete: &mut dyn FnMut(&[u8]) -> bool,
) -> Vec<u8> {
    let Ok(_nonblocking) = NonblockingFdGuard::new(fd) else {
        return Vec::new();
    };
    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    let mut ready = [PollFd::new(fd, PollFlags::IN)];
    let mut bytes = Vec::new();
    let mut byte = [0u8; 1];
    while Instant::now() < deadline && bytes.len() < 4096 {
        match rustix::io::read(fd, &mut byte) {
            Ok(0) => break,
            Ok(_) => {
                bytes.push(byte[0]);
                if is_complete(&bytes) {
                    break;
                }
            }
            Err(rustix::io::Errno::AGAIN) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                let Ok(timeout) = Timespec::try_from(remaining) else {
                    break;
                };
                match poll(&mut ready, Some(&timeout)) {
                    Ok(0) => break,
                    Ok(_) | Err(rustix::io::Errno::INTR) => {}
                    Err(_) => break,
                }
            }
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => break,
        }
    }
    bytes
}

#[cfg(all(feature = "crossterm", test))]
pub(super) fn collect_reply(
    rx: &std::sync::mpsc::Receiver<u8>,
    deadline: Instant,
    is_complete: &mut dyn FnMut(&[u8]) -> bool,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        match rx.recv_timeout(deadline - now) {
            Ok(byte) => {
                bytes.push(byte);
                if is_complete(&bytes) || bytes.len() >= 4096 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    bytes
}

#[cfg(feature = "crossterm")]
pub(super) fn osc_reply_complete(bytes: &[u8]) -> bool {
    let len = bytes.len();
    bytes.last() == Some(&b'\x07')
        || (len >= 2 && bytes[len - 2] == 0x1B && bytes[len - 1] == b'\\')
}

#[cfg(feature = "crossterm")]
pub(super) fn da_reply_complete() -> impl FnMut(&[u8]) -> bool {
    move |bytes: &[u8]| {
        let (replies, _) = crate::event::reply::split(bytes);
        replies.iter().filter(|&&byte| byte == b'c').count() >= 2
    }
}

#[cfg(feature = "crossterm")]
pub(super) fn decrpm_reply_complete(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(parse_decrpm_sync_output)
        .is_some()
}

#[cfg(feature = "crossterm")]
pub(super) fn read_da_response(timeout: Duration) -> Option<String> {
    read_stdin_reply("\x1b[?u\x1b[c\x1b[>c", timeout, da_reply_complete())
}

#[cfg(feature = "crossterm")]
pub(super) fn parse_kitty_keyboard_reply(response: &str) -> Option<u32> {
    let mut search = response;
    while let Some(pos) = search.find("\x1b[?") {
        let body = &search[pos + 3..];
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && body.as_bytes().get(digits) == Some(&b'u') {
            return body[..digits].parse().ok();
        }
        search = body;
    }
    None
}

#[cfg(feature = "crossterm")]
pub(super) fn parse_cursor_position_report(response: &str) -> Option<(u32, u32)> {
    let mut found = None;
    let mut search = response;
    while let Some(pos) = search.find("\x1b[") {
        let body = &search[pos + 2..];
        if let Some(end) = body.find(|c: char| !(c.is_ascii_digit() || c == ';'))
            && body.as_bytes()[end] == b'R'
            && let Some((row, col)) = body[..end].split_once(';')
            && let (Ok(row), Ok(col)) = (row.parse::<u32>(), col.parse::<u32>())
        {
            found = Some((row, col));
        }
        search = body;
    }
    found
}

#[cfg(feature = "crossterm")]
pub(super) fn cpr_reply_complete(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(parse_cursor_position_report)
        .is_some()
}

#[cfg(feature = "crossterm")]
pub(super) fn parse_da1(response: &str, caps: &mut Capabilities) {
    let mut search = response;
    while let Some(pos) = search.find("\x1b[?") {
        let body = &search[pos + 3..];
        let end = body
            .find(|c: char| !(c.is_ascii_digit() || c == ';'))
            .unwrap_or(body.len());
        if body.as_bytes().get(end) == Some(&b'c') {
            for attr in body[..end].split(';') {
                if attr == "4" {
                    caps.sixel = true;
                }
            }
        }
        search = &body[end..];
    }
}

#[cfg(feature = "crossterm")]
pub(super) fn parse_da2(response: &str, _caps: &mut Capabilities) {
    let _identity = parse_da2_identity(response);
}

#[cfg(feature = "crossterm")]
pub(super) fn parse_da2_identity(response: &str) -> Option<(u32, u32)> {
    let pos = response.find("\x1b[>")?;
    let body = &response[pos + 3..];
    let end = body.find('c')?;
    let mut parts = body[..end].split(';');
    let id = parts.next()?.trim().parse::<u32>().ok()?;
    let ver = parts.next().and_then(|s| s.trim().parse::<u32>().ok());
    Some((id, ver.unwrap_or(0)))
}

#[cfg(feature = "crossterm")]
pub(super) fn parse_kitty_graphics_ack(response: &str, caps: &mut Capabilities) {
    if let Some(pos) = response.find("\x1b_G") {
        let body = &response[pos + 3..];
        let Some(end) = body.find("\x1b\\") else {
            return;
        };
        let payload = &body[..end];
        if let Some((parameters, "OK")) = payload.split_once(';')
            && parameters.split(',').any(|parameter| parameter == "i=31")
        {
            caps.kitty_graphics = true;
        }
    }
}

#[cfg(feature = "crossterm")]
pub(super) fn parse_xtgettcap_truecolor(response: &str, caps: &mut Capabilities) {
    if let Some(pos) = response.find("\x1bP1+r") {
        let body = &response[pos + 5..];
        if body
            .to_ascii_lowercase()
            .split([';', '\x1b'])
            .any(|seg| seg.starts_with("5463"))
        {
            caps.truecolor = true;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SyncOutputResolution {
    #[doc = " DECRQM confirmed mode ?2026 is recognized (set or reset)."]
    Supported,
    #[doc = " DECRQM explicitly reported mode ?2026 as not recognized (Ps = 0)."]
    Unsupported,
}

pub(super) static SYNC_OUTPUT_RESOLUTION: std::sync::OnceLock<SyncOutputResolution> =
    std::sync::OnceLock::new();

pub(super) fn should_emit_synchronized_update() -> bool {
    synchronized_update_allowed(
        terminal_multiplexer(),
        force_env_enabled("SLT_FORCE_SYNC_OUTPUT"),
        force_env_enabled("SLT_DISABLE_SYNC_OUTPUT"),
        matches!(
            SYNC_OUTPUT_RESOLUTION.get(),
            Some(SyncOutputResolution::Unsupported)
        ),
    )
}

pub(super) fn synchronized_update_allowed(
    multiplexer: Option<MultiplexerKind>,
    forced: bool,
    disabled: bool,
    probe_unsupported: bool,
) -> bool {
    !disabled
        && (forced
            || (!probe_unsupported
                && terminal_protocol_allowed(
                    multiplexer,
                    TerminalProtocol::SynchronizedOutput,
                    false,
                    false,
                )))
}

#[cfg(feature = "crossterm")]
pub(super) fn read_decrpm_response(timeout: Duration) -> Option<String> {
    read_stdin_reply("\x1b[?2026$p", timeout, decrpm_reply_complete)
}

#[cfg(feature = "crossterm")]
pub(super) fn parse_decrpm_sync_output(response: &str) -> Option<bool> {
    let pos = response.find("\x1b[?2026;")?;
    let body = &response[pos + "\x1b[?2026;".len()..];
    let end = body.find("$y")?;
    let ps = body[..end].trim().parse::<u32>().ok()?;
    Some(ps != 0)
}
