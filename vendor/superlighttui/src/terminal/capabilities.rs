use super::*;

#[doc = " Image-rendering primitives the terminal can drive, used to build the"]
#[doc = " automatic blitter ladder. Each flag is conservative: when the runtime probe"]
#[doc = " returns no answer the defaults assume only the universally available"]
#[doc = " primitives (half-block + quadrants)."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlitterSupport {
    #[doc = " `▀` upper-half block — available on any ANSI terminal."]
    pub half: bool,
    #[doc = " `▖▗▘▝` quadrant blocks — available on any Unicode-capable terminal."]
    pub quad: bool,
    #[doc = " `🬀`..`🬻` sextants (Unicode 13+) — off by default until a renderer"]
    #[doc = " confirms support. This issue wires the capability slot; a sextant"]
    #[doc = " renderer is a separate feature."]
    pub sextant: bool,
}

impl Default for BlitterSupport {
    fn default() -> Self {
        Self {
            half: true,
            quad: true,
            sextant: false,
        }
    }
}

#[doc = " Read-only snapshot of negotiated terminal capabilities, populated once at"]
#[doc = " session enter via DA1/DA2/XTGETTCAP."]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capabilities {
    #[doc = " 24-bit color confirmed (XTGETTCAP `Tc`/`RGB` or `COLORTERM`)."]
    pub truecolor: bool,
    #[doc = " Sixel graphics confirmed (DA1 attribute `4`)."]
    pub sixel: bool,
    #[doc = " iTerm2 OSC 1337 inline-image protocol confirmed (env identity for"]
    #[doc = " iTerm2 / WezTerm / Tabby / mintty; issue #265)."]
    pub iterm2: bool,
    #[doc = " Kitty graphics protocol confirmed: the terminal answered the startup"]
    #[doc = " Kitty graphics query (`APC G a=q`) with an `OK` ack. When the query is"]
    #[doc = " not acknowledged, falls back to the `TERM` / `TERM_PROGRAM` identity of"]
    #[doc = " known Kitty-graphics hosts (Kitty, Ghostty, WezTerm), subject to"]
    #[doc = " multiplexer / remote-session gating; `SLT_FORCE_KITTY` forces it on and"]
    #[doc = " `SLT_DISABLE_KITTY` always clears it."]
    pub kitty_graphics: bool,
    #[doc = " Kitty keyboard protocol confirmed: the terminal answered the startup"]
    #[doc = " progressive-enhancement query (`CSI ? u`) with `CSI ? <flags> u`"]
    #[doc = " (issue #448). `false` when the terminal stayed silent, when startup"]
    #[doc = " queries are skipped (Windows, multiplexers, unidentified PTYs), or when"]
    #[doc = " `SLT_DISABLE_KITTY_KEYBOARD=1` is set."]
    pub kitty_keyboard: bool,
    #[doc = " Synchronized output (DECSET 2026) confirmed."]
    pub sync_output: bool,
    #[doc = " Set of cell-art blitters the terminal can drive."]
    pub blitters: BlitterSupport,
}

#[doc = " Descending image-render preference. The first capability that is available"]
#[doc = " wins; app code never selects a [`Blitter`] directly."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blitter {
    #[doc = " Kitty graphics protocol (highest fidelity)."]
    Kitty,
    #[doc = " Sixel graphics protocol."]
    Sixel,
    #[doc = " iTerm2 OSC 1337 inline-image protocol (issue #265). Pixel-accurate on"]
    #[doc = " Tabby, older iTerm2, and WezTerm's iTerm2-compat mode."]
    Iterm2,
    #[doc = " Unicode sextant cell art."]
    Sextant,
    #[doc = " Half-block cell art (universal fallback)."]
    HalfBlock,
}

impl Capabilities {
    #[doc = " Resolve the best available image blitter for this terminal."]
    pub fn best_blitter(&self) -> Blitter {
        if self.kitty_graphics {
            Blitter::Kitty
        } else if self.sixel {
            Blitter::Sixel
        } else if self.iterm2 {
            Blitter::Iterm2
        } else if self.blitters.sextant {
            Blitter::Sextant
        } else {
            Blitter::HalfBlock
        }
    }
}

#[doc = " Return the process-global negotiated [`Capabilities`], probing the terminal"]
#[doc = " exactly once on first call and caching the result."]
#[cfg(feature = "crossterm")]
#[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
pub fn capabilities() -> Capabilities {
    use std::sync::OnceLock;
    if !io::stdout().is_terminal() {
        return Capabilities::default();
    }
    static CACHED: OnceLock<Capabilities> = OnceLock::new();
    *CACHED.get_or_init(probe_capabilities)
}

#[cfg(feature = "crossterm")]
pub(super) fn probe_capabilities() -> Capabilities {
    let mut caps = Capabilities::default();
    if automatic_terminal_queries_allowed() {
        if let Some(resp) = read_da_response(Duration::from_millis(90)) {
            parse_da1(&resp, &mut caps);
            parse_da2(&resp, &mut caps);
            caps.kitty_keyboard = parse_kitty_keyboard_reply(&resp).is_some();
        }

        if let Some(resp) = read_osc_response(
            "\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\",
            Duration::from_millis(30),
            &[b"\x1b_G"],
        ) {
            parse_kitty_graphics_ack(&resp, &mut caps);
        }

        if let Some(resp) = read_osc_response(
            "\x1bP+q5463\x1b\\",
            Duration::from_millis(30),
            &[b"\x1bP1+r", b"\x1bP0+r"],
        ) {
            parse_xtgettcap_truecolor(&resp, &mut caps);
        }

        if let Some(resp) = read_decrpm_response(Duration::from_millis(30)) {
            match parse_decrpm_sync_output(&resp) {
                Some(true) => {
                    caps.sync_output = true;
                    let _ = SYNC_OUTPUT_RESOLUTION.set(SyncOutputResolution::Supported);
                }
                Some(false) => {
                    let _ = SYNC_OUTPUT_RESOLUTION.set(SyncOutputResolution::Unsupported);
                }
                None => {}
            }
        }
    }

    if matches!(ColorDepth::detect(), ColorDepth::TrueColor) {
        caps.truecolor = true;
    }

    if !caps.sixel && term_is_sixel_host() {
        caps.sixel = true;
    }

    if !caps.kitty_graphics && term_is_kitty_graphics_host() {
        caps.kitty_graphics = true;
    }

    if term_is_iterm_host() {
        caps.iterm2 = true;
    }

    if force_env_enabled("SLT_DISABLE_KITTY") {
        caps.kitty_graphics = false;
    }
    if force_env_enabled("SLT_DISABLE_SIXEL") {
        caps.sixel = false;
    }
    if force_env_enabled("SLT_DISABLE_ITERM") {
        caps.iterm2 = false;
    }
    if force_env_enabled("SLT_DISABLE_KITTY_KEYBOARD") {
        caps.kitty_keyboard = false;
    }

    caps
}

pub(super) fn kitty_keyboard_push_decision(
    requested: bool,
    policy_allowed: bool,
    probe_ran: bool,
    confirmed: bool,
    forced: bool,
) -> bool {
    requested && policy_allowed && (forced || confirmed || !probe_ran)
}

#[cfg(feature = "crossterm")]
pub(super) fn term_is_iterm_host() -> bool {
    if force_env_enabled("SLT_DISABLE_ITERM") {
        return false;
    }
    let term_program = std::env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    term_is_iterm_host_env(
        &term_program,
        terminal_multiplexer(),
        terminal_is_remote(),
        force_env_enabled("SLT_FORCE_ITERM"),
    )
}

#[cfg(feature = "crossterm")]
pub(super) fn term_is_iterm_host_env(
    term_program: &str,
    multiplexer: Option<MultiplexerKind>,
    remote: bool,
    forced: bool,
) -> bool {
    if !terminal_protocol_allowed(multiplexer, TerminalProtocol::Iterm2, forced, false) {
        return false;
    }
    forced || (!remote && matches!(term_program, "iterm.app" | "wezterm" | "tabby" | "mintty"))
}

#[cfg(feature = "crossterm")]
pub(super) fn term_is_sixel_host() -> bool {
    if force_env_enabled("SLT_DISABLE_SIXEL") {
        return false;
    }
    let term = std::env::var("TERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let term_program = std::env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    term_is_sixel_host_env(
        &term,
        &term_program,
        terminal_multiplexer(),
        terminal_is_remote(),
        force_env_enabled("SLT_FORCE_SIXEL"),
    )
}

#[cfg(feature = "crossterm")]
pub(super) fn term_is_sixel_host_env(
    term: &str,
    term_program: &str,
    multiplexer: Option<MultiplexerKind>,
    remote: bool,
    forced: bool,
) -> bool {
    if !terminal_protocol_allowed(multiplexer, TerminalProtocol::Sixel, forced, false) {
        return false;
    }
    if forced || matches!(multiplexer, Some(MultiplexerKind::Zellij)) {
        return true;
    }
    const KNOWN_SIXEL_TERMS: &[&str] = &["mlterm", "foot", "yaft", "xterm-256color-sixel"];
    const KNOWN_SIXEL_TERM_PROGRAMS: &[&str] = &["foot", "mlterm", "wezterm", "ghostty"];
    KNOWN_SIXEL_TERMS.contains(&term)
        || term.contains("sixel")
        || (!remote && KNOWN_SIXEL_TERM_PROGRAMS.contains(&term_program))
}

#[cfg(feature = "crossterm")]
pub(super) fn term_is_kitty_graphics_host() -> bool {
    if force_env_enabled("SLT_DISABLE_KITTY") {
        return false;
    }
    let term = std::env::var("TERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let term_program = std::env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    term_is_kitty_graphics_host_env(
        &term,
        &term_program,
        terminal_multiplexer(),
        terminal_is_remote(),
        force_env_enabled("SLT_FORCE_KITTY"),
    )
}

#[cfg(feature = "crossterm")]
pub(super) fn term_is_kitty_graphics_host_env(
    term: &str,
    term_program: &str,
    multiplexer: Option<MultiplexerKind>,
    remote: bool,
    forced: bool,
) -> bool {
    if !terminal_protocol_allowed(multiplexer, TerminalProtocol::KittyGraphics, forced, false) {
        return false;
    }
    forced
        || term.contains("kitty")
        || (!remote && matches!(term_program, "ghostty" | "wezterm" | "kitty"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MultiplexerKind {
    Tmux,
    Screen,
    Zellij,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TerminalProtocol {
    Queries,
    SynchronizedOutput,
    KittyGraphics,
    Sixel,
    Iterm2,
    KittyKeyboard,
    #[doc = " Taskbar progress (`OSC 9;4`, issue #468)."]
    Progress,
    #[doc = " Program status (`OSC 7501`, issue #468)."]
    ProgramStatus,
}

pub(super) fn terminal_protocol_allowed(
    multiplexer: Option<MultiplexerKind>,
    protocol: TerminalProtocol,
    forced: bool,
    disabled: bool,
) -> bool {
    if disabled {
        return false;
    }
    if forced {
        return true;
    }
    match multiplexer {
        None => true,
        Some(MultiplexerKind::Zellij) => {
            matches!(
                protocol,
                TerminalProtocol::Sixel | TerminalProtocol::KittyKeyboard
            )
        }
        Some(MultiplexerKind::Tmux | MultiplexerKind::Screen) => false,
    }
}

#[cfg(feature = "crossterm")]
pub(super) fn terminal_multiplexer() -> Option<MultiplexerKind> {
    let term = std::env::var("TERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    terminal_multiplexer_env(
        &term,
        std::env::var_os("TMUX").is_some(),
        std::env::var_os("STY").is_some(),
        std::env::var_os("ZELLIJ").is_some(),
        std::env::var_os("ZELLIJ_SESSION_NAME").is_some(),
    )
}

pub(super) fn terminal_multiplexer_env(
    term: &str,
    has_tmux: bool,
    has_sty: bool,
    has_zellij: bool,
    has_zellij_session: bool,
) -> Option<MultiplexerKind> {
    let term = term.to_ascii_lowercase();
    if term.starts_with("tmux") {
        Some(MultiplexerKind::Tmux)
    } else if term.starts_with("screen") {
        if has_tmux && !has_sty {
            Some(MultiplexerKind::Tmux)
        } else {
            Some(MultiplexerKind::Screen)
        }
    } else if has_zellij || has_zellij_session {
        Some(MultiplexerKind::Zellij)
    } else if has_tmux {
        Some(MultiplexerKind::Tmux)
    } else if has_sty {
        Some(MultiplexerKind::Screen)
    } else {
        None
    }
}

#[cfg(feature = "crossterm")]
pub(super) fn tmux_vs16_padding_bug(multiplexer: Option<MultiplexerKind>) -> bool {
    matches!(multiplexer, Some(MultiplexerKind::Tmux))
        && tmux_version_misplaces_vs16_padding(
            &std::env::var("TERM_PROGRAM").unwrap_or_default(),
            &std::env::var("TERM_PROGRAM_VERSION").unwrap_or_default(),
        )
}

pub(super) fn tmux_version_misplaces_vs16_padding(term_program: &str, version: &str) -> bool {
    if !term_program.eq_ignore_ascii_case("tmux") {
        return true;
    }
    let version = version.strip_prefix("next-").unwrap_or(version);
    let leading = |part: &str| -> Option<u32> {
        let end = part
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(part.len());
        part[..end].parse().ok()
    };
    let mut parts = version.split('.');
    match parts.next().and_then(leading) {
        Some(major) => (major, parts.next().and_then(leading).unwrap_or(0)) < (3, 5),
        None => true,
    }
}

#[cfg(feature = "crossterm")]
fn terminal_is_remote() -> bool {
    crate::context::session_is_remote()
}

#[cfg(feature = "crossterm")]
pub(super) fn terminal_kitty_keyboard_allowed() -> bool {
    kitty_keyboard_allowed_env(
        terminal_multiplexer(),
        force_env_enabled("SLT_FORCE_KITTY_KEYBOARD"),
        force_env_enabled("SLT_DISABLE_KITTY_KEYBOARD"),
    )
}

pub(super) fn kitty_keyboard_allowed_env(
    multiplexer: Option<MultiplexerKind>,
    forced: bool,
    disabled: bool,
) -> bool {
    terminal_protocol_allowed(
        multiplexer,
        TerminalProtocol::KittyKeyboard,
        forced,
        disabled,
    )
}

#[cfg(feature = "crossterm")]
pub(super) fn force_env_enabled(name: &str) -> bool {
    std::env::var(name)
        .ok()
        .is_some_and(|value| truthy_env_value(&value))
}

#[cfg(feature = "crossterm")]
fn truthy_env_value(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[cfg(feature = "crossterm")]
pub(super) fn terminal_queries_allowed() -> bool {
    if cfg!(windows) {
        return false;
    }
    let term = std::env::var("TERM").unwrap_or_default();
    terminal_query_allowed(
        io::stdout().is_terminal(),
        io::stdin().is_terminal(),
        &term,
        terminal_multiplexer(),
        force_env_enabled("SLT_FORCE_TERMINAL_QUERIES"),
        force_env_enabled("SLT_DISABLE_TERMINAL_QUERIES"),
    )
}

#[cfg(feature = "crossterm")]
pub(super) fn automatic_terminal_queries_allowed() -> bool {
    if !terminal_queries_allowed() {
        return false;
    }
    force_env_enabled("SLT_FORCE_TERMINAL_QUERIES") || terminal_query_host_is_identified()
}

#[cfg(feature = "crossterm")]
fn terminal_query_host_is_identified() -> bool {
    const IDENTITY_VARS: &[&str] = &[
        "TERM_PROGRAM",
        "WT_SESSION",
        "VTE_VERSION",
        "KONSOLE_VERSION",
        "KITTY_WINDOW_ID",
    ];
    let remote = terminal_is_remote();
    if !remote
        && IDENTITY_VARS
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
    {
        return true;
    }

    let term = std::env::var("TERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    terminal_query_host_is_identified_env(&term, false, remote)
}

pub(super) fn terminal_query_host_is_identified_env(
    term: &str,
    has_identity_var: bool,
    remote: bool,
) -> bool {
    (has_identity_var && !remote)
        || matches!(
            term.to_ascii_lowercase().as_str(),
            "alacritty" | "foot" | "foot-extra" | "mlterm" | "wezterm" | "xterm-kitty"
        )
}

pub(super) fn terminal_query_allowed(
    stdout_is_terminal: bool,
    stdin_is_terminal: bool,
    term: &str,
    multiplexer: Option<MultiplexerKind>,
    forced: bool,
    disabled: bool,
) -> bool {
    if !stdout_is_terminal || !stdin_is_terminal {
        return false;
    }
    terminal_protocol_allowed(multiplexer, TerminalProtocol::Queries, forced, disabled)
        && (forced || (!term.is_empty() && !term.eq_ignore_ascii_case("dumb")))
}

pub(super) fn progress_host_env(
    term_program: &str,
    term_program_version: &str,
    has_wt_session: bool,
    conemu_ansi: bool,
) -> bool {
    if has_wt_session || conemu_ansi {
        return true;
    }
    match term_program.to_ascii_lowercase().as_str() {
        "ghostty" => true,
        "iterm.app" => {
            let mut parts = term_program_version
                .split('.')
                .map(|part| part.parse::<u32>().unwrap_or(0));
            let major = parts.next().unwrap_or(0);
            let minor = parts.next().unwrap_or(0);
            (major, minor) >= (3, 6)
        }
        _ => false,
    }
}

#[cfg(feature = "crossterm")]
pub(super) fn terminal_progress_host() -> bool {
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    progress_host_env(
        &var("TERM_PROGRAM"),
        &var("TERM_PROGRAM_VERSION"),
        std::env::var_os("WT_SESSION").is_some(),
        var("ConEmuANSI").eq_ignore_ascii_case("on"),
    )
}
