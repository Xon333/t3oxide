//! Native Rex workspace placement. The state lease identifies an existing writer.
//!
//! The session-label lookup and literal launch argv follow Fleet Launcher
//! (Xon333/fleet-terminal@d3107f16, commands/configurator/workspaces.py).
//! Stable-block targeting follows terminal-browser's MIT Rex adapter
//! (zenbu-labs/terminal-browser@690f59f2, pixel/packages/pixel/src/terminal/terminals/rex.ts).

use crate::{
    cli::Args,
    config::Environment,
    domain::{array, flag, plain},
    state::{State, StateLease, ThreadIdentity},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env,
    fs::File,
    io::{Read, Seek},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    str::FromStr,
    thread,
    time::{Duration, Instant},
};

const SHELL: &str = "com.superlogical.terminal.shell";
const SESSION: &str = "t3oxide";

/// A Rex tab, split beside the current block, or floating layer.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Placement {
    #[default]
    Tab,
    Split,
    Float,
}

impl FromStr for Placement {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(match value {
            "tab" => Self::Tab,
            "split" => Self::Split,
            "float" => Self::Float,
            _ => bail!("placement must be tab, split or float"),
        })
    }
}

/// The surface to open in the new terminal.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PaneView {
    #[default]
    Conversation,
    Browse,
    Details,
    Activity,
    Scratchpad,
}

impl PaneView {
    fn name(self) -> &'static str {
        match self {
            Self::Conversation => "conversation",
            Self::Browse => "browse",
            Self::Details => "details",
            Self::Activity => "activity",
            Self::Scratchpad => "scratchpad",
        }
    }

    fn fallback_title(self) -> &'static str {
        match self {
            Self::Conversation => "Conversations",
            Self::Browse => "Threads",
            Self::Details => "Details",
            Self::Activity => "Activity",
            Self::Scratchpad => "Scratchpad",
        }
    }
}

impl FromStr for PaneView {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(match value {
            "conversation" => Self::Conversation,
            "browse" => Self::Browse,
            "details" => Self::Details,
            "activity" => Self::Activity,
            "scratchpad" => Self::Scratchpad,
            _ => bail!("view must be conversation, browse, details, activity or scratchpad"),
        })
    }
}

/// Full IDs from Rex, suitable for later user-directed inspection or selection.
#[derive(Debug, Serialize)]
pub struct OpenResult {
    pub session_id: String,
    pub block_id: Option<String>,
    pub focused_existing: bool,
}

#[derive(Debug)]
struct Rex {
    bin: PathBuf,
    endpoint: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Position {
    session_id: String,
    window_id: String,
    block_id: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct Owner {
    host_id: String,
    block_id: String,
    pid: u32,
}

fn full_block_id(id: &str) -> bool {
    id.strip_prefix("block:")
        .is_some_and(|uuid| uuid::Uuid::parse_str(uuid).is_ok())
}

fn current_rex_block() -> Option<String> {
    env::var("REX_BLOCK")
        .ok()
        .filter(|block| full_block_id(block))
}

/// Check whether Rex supplied the full ID of the current block.
///
/// The launcher verifies the ID with the server before placing a pane.
pub fn is_available() -> bool {
    current_rex_block().is_some()
}

/// Check whether the session's displays can use this Mac's pasteboard.
#[cfg(target_os = "macos")]
pub(crate) fn clipboard_is_local() -> Result<bool> {
    if env::var_os("REX_BLOCK").is_none() {
        return Ok(true);
    }
    let (rex, block) = Rex::current()?;
    let position = rex.position(&block)?;
    let clients = rex.call("client.list", json!({"kinds":["app"]}))?;
    Ok(local_clipboard_displays(&clients, &position.session_id))
}

#[cfg(any(target_os = "macos", test))]
fn local_clipboard_displays(clients: &Value, session: &str) -> bool {
    let displays = array(clients, "clients").iter().filter(|client| {
        let sessions = array(client, "session_ids");
        // Displays with no explicit session list may use attach_all.
        client["connection_state"] != "lost"
            && (sessions.is_empty() || sessions.iter().any(|id| id == session))
    });
    let mut local = false;
    for client in displays {
        // Rex supplies the transport and principal from the actual connection.
        if client["principal"]["kind"] != "peer"
            || client["principal"]["transport"] != "unix"
            || client["info"]["platform"] != "macos"
        {
            return false;
        }
        local = true;
    }
    local
}

/// Open a verified local source file on the client that owns this Rex block.
pub(crate) fn open_local_file(path: &Path) -> Result<()> {
    let output = if is_available() {
        let (rex, block) = Rex::current()?;
        // rex open uses the originating block to choose the display client.
        Command::new(rex.bin)
            .args(["--autostart=false", "open", "--"])
            .env("REX_BLOCK", block)
            .arg(path)
            .output()?
    } else {
        #[cfg(target_os = "macos")]
        {
            if env::var_os("SSH_CONNECTION").is_some() || env::var_os("SSH_TTY").is_some() {
                return Ok(());
            }
            Command::new("open").arg("-R").arg(path).output()?
        }
        #[cfg(not(target_os = "macos"))]
        return Ok(());
    };
    ensure!(
        output.status.success(),
        "Could not open file · {}",
        plain(String::from_utf8_lossy(&output.stderr).trim())
    );
    Ok(())
}

/// Resolve the optional executable once for this client. An explicit override wins.
pub(crate) fn leaf_executable() -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let executable = |path: PathBuf| {
        let metadata = path.metadata().ok()?;
        (metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
            .then(|| std::path::absolute(path).ok())
            .flatten()
    };
    if let Some(path) = env::var_os("T3OXIDE_LEAF").filter(|path| !path.is_empty()) {
        return executable(PathBuf::from(path));
    }
    env::split_paths(&env::var_os("PATH")?).find_map(|dir| executable(dir.join("leaf")))
}

#[derive(Debug)]
pub(crate) struct LeafCommand {
    executable: PathBuf,
    args: Vec<String>,
}

/// A Rex waiter is a read-only CLI child. Closing the TUI releases only the waiter.
pub(crate) struct LeafWait {
    child: Child,
    event: File,
}

impl LeafWait {
    /// Returns the Leaf exit code from Rex's terminal event. Rex uses -1 when
    /// the child has no exit code.
    pub fn try_wait(&mut self) -> Result<Option<i32>> {
        let Some(status) = self.child.try_wait().context("Wait for Rex")? else {
            return Ok(None);
        };
        // A regular file lets us read the completed event without waiting on a pipe.
        self.event.rewind().context("Read Rex wait event")?;
        let mut bytes = Vec::new();
        const MAX_EVENT_BYTES: u64 = 8192;
        (&mut self.event)
            .take(MAX_EVENT_BYTES + 1)
            .read_to_end(&mut bytes)
            .context("Read Rex wait event")?;

        #[derive(Deserialize)]
        struct ChildExited {
            exit_code: i32,
        }
        if bytes.len() as u64 <= MAX_EVENT_BYTES
            && let Ok(event) = serde_json::from_slice::<ChildExited>(&bytes)
        {
            return Ok(Some(event.exit_code));
        }
        bail!("Rex wait failed with {status}: no valid child exit event")
    }
}

impl Drop for LeafWait {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl LeafCommand {
    pub fn new(executable: &Path, args: Vec<String>) -> Self {
        Self {
            executable: executable.to_owned(),
            args,
        }
    }

    /// The caller must release the SLT session before starting a foreground child.
    pub fn foreground(&self) -> Result<std::process::Child> {
        Command::new(&self.executable)
            .args(&self.args)
            .spawn()
            .context("Start Leaf")
    }

    pub fn open_in_rex(&self, wait: bool) -> Result<Option<LeafWait>> {
        let placement = match env::var("T3OXIDE_LEAF_PLACEMENT").as_deref() {
            Err(env::VarError::NotPresent) | Ok("" | "float") => Placement::Float,
            Ok("tab") => Placement::Tab,
            _ => bail!("T3OXIDE_LEAF_PLACEMENT must be float or tab"),
        };
        let (rex, block) = Rex::current()?;
        let anchor = rex.position(&block)?;
        let argv = std::iter::once(path_argument(&self.executable)?)
            .chain(self.args.iter().cloned())
            .collect::<Vec<_>>();
        let layout = json!({"block":{"flavor":SHELL,"label":"Leaf","options":{
            "shell":"none","command":argv,"cwd":path_argument(&env::current_dir()?)?}}});
        let opened = rex.add(
            anchor.session_id.clone(),
            Some(&anchor),
            placement,
            PaneView::Conversation,
            layout,
            "Leaf",
        )?;
        if !wait {
            return Ok(None);
        }
        let block = opened.block_id.context("Missing Leaf block ID")?;
        let event = tempfile::tempfile().context("Capture Rex wait event")?;
        let child = rex
            .command()
            .args(["wait", "--json", "-s", &opened.session_id, &block])
            .stdin(Stdio::null())
            .stdout(event.try_clone().context("Capture Rex wait event")?)
            .stderr(Stdio::null())
            .spawn()
            .context("Start Rex wait for the review")?;
        Ok(Some(LeafWait { child, event }))
    }
}

pub(crate) fn open_github(url: &str) -> Result<()> {
    ensure!(
        crate::github_queue::valid_pr_url(url),
        "Invalid GitHub pull request URL"
    );
    let mut command = if is_available() {
        let (rex, block) = Rex::current()?;
        let mut command = rex.command();
        command.args(["open", "--"]).env("REX_BLOCK", block);
        command
    } else {
        Command::new(if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        })
    };
    let output = command
        .arg(url)
        .output()
        .context("Open GitHub in the browser")?;
    ensure!(
        output.status.success(),
        "Could not open GitHub · {}",
        plain(&String::from_utf8_lossy(&output.stderr))
    );
    Ok(())
}

impl Rex {
    fn local() -> Self {
        Self {
            bin: PathBuf::from("rex"),
            endpoint: None,
        }
    }

    fn current() -> Result<(Self, String)> {
        let block = current_rex_block().context("This terminal has no Rex block")?;
        // Rex supplies the CLI helper directory to the programs it starts.
        let bin = env::var_os("REX_BIN_DIR")
            .map(PathBuf::from)
            .filter(|path| {
                path.is_absolute()
                    && !path.ends_with("Rex.app/Contents/MacOS")
                    && !path.ends_with("Rex Beta.app/Contents/MacOS")
            })
            .map(|path| path.join("rex"))
            .filter(|path| path.is_file())
            .unwrap_or_else(|| PathBuf::from("rex"));
        let endpoint = env::var("REX_SERVER").ok();
        ensure!(
            endpoint
                .as_ref()
                .is_none_or(|endpoint| endpoint.starts_with("unix://")),
            "This Rex block does not use a local Unix socket"
        );
        Ok((Self { bin, endpoint }, block))
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.bin);
        command.args(["--autostart=false", "--timeout=3s"]);
        if let Some(endpoint) = &self.endpoint {
            command.args(["-S", endpoint]);
        }
        for selector in [
            "REX_SERVER",
            "REX_HOME",
            "REX_CLIENT",
            "REX_SESSION",
            "REX_WINDOW",
            "REX_BLOCK",
        ] {
            command.env_remove(selector);
        }
        command
    }

    fn call(&self, method: &str, args: Value) -> Result<Value> {
        run_rex(
            self.command()
                .args(["api", "call", method, &args.to_string()]),
        )
        .with_context(|| format!("Rex {method}"))
    }

    fn position(&self, block: &str) -> Result<Position> {
        let mut result = self.call(
            "target.resolve",
            json!({"context":{"block_id":block},"queries":[block],"kinds":["block"]}),
        )?;
        let position: Position = serde_json::from_value(result["results"][0]["target"].take())
            .context("Rex block is closed or detached")?;
        ensure!(position.block_id == block, "Rex resolved a different block");
        Ok(position)
    }

    fn host_id(&self) -> Result<String> {
        let result = self.call("server.status", json!({}))?;
        field(&result, "host_id")
    }

    fn focus(&self, position: &Position) -> Result<()> {
        let session = &position.session_id;
        let view = self.call("session.view", json!({"session_id":session}))?;
        let floating_layer = array(&view, "windows")
            .iter()
            .find(|window| window["window_id"] == position.window_id)
            .and_then(|window| {
                array(window, "layers").iter().find(|layer| {
                    layer["kind"] == "floating"
                        && array(layer, "blocks")
                            .iter()
                            .any(|block| block["block_id"] == position.block_id)
                })
            });
        if let Some(layer) = floating_layer {
            self.call(
                "session.set_layer_state",
                json!({"session_id":session,"layer_id":layer["layer_id"],"state":"normal","focus":true}),
            )?;
        }
        self.call(
            "session.focus_block",
            json!({"session_id":session,"block_id":position.block_id}),
        )?;
        Ok(())
    }

    fn focus_owner(&self, owner: Value) -> Result<OpenResult> {
        ensure!(
            !owner.is_null(),
            "This conversation is already open in another terminal or is still starting"
        );
        let owner: Owner = serde_json::from_value(owner).context("Invalid Rex pane address")?;
        ensure!(
            full_block_id(&owner.block_id) && self.host_id()? == owner.host_id,
            "This conversation is already open on another Rex host"
        );
        let position = self.position(&owner.block_id)?;
        let process = run_rex(self.command().args([
            "block",
            "call",
            "-s",
            &position.session_id,
            "-b",
            &position.block_id,
            "process",
        ]))?;
        let child = process["child"]["pid"].as_u64();
        let foreground = process["foreground"]["pid"].as_u64();
        let pid = u64::from(owner.pid);
        let same_process = child == Some(pid) || foreground == Some(pid);
        ensure!(
            same_process || same_terminal(pid, child.or(foreground))?,
            "The active draft owner is not in the verified Rex terminal"
        );
        self.focus(&position)?;
        Ok(OpenResult {
            session_id: position.session_id,
            block_id: Some(position.block_id),
            focused_existing: true,
        })
    }

    fn add(
        &self,
        session: String,
        anchor: Option<&Position>,
        placement: Placement,
        view: PaneView,
        layout: Value,
        title: &str,
    ) -> Result<OpenResult> {
        let bounds = if view == PaneView::Scratchpad {
            [0.18, 0.20, 0.64, 0.60]
        } else {
            [0.10, 0.08, 0.80, 0.84]
        };
        let (method, args) = match (placement, anchor) {
            (Placement::Split, Some(anchor)) => (
                "session.new_split",
                json!({"session_id":session,"anchor_id":anchor.block_id,"direction":"horizontal",
                    "side":"after","focus":true,"layout":layout}),
            ),
            (Placement::Float, Some(anchor)) => (
                "session.new_layer",
                json!({"session_id":session,"window_id":anchor.window_id,"bounds":bounds,
                    "focus":true,"layout":layout}),
            ),
            _ => (
                "session.new_window",
                json!({"session_id":session,"window_label":title,"focus":true,"layout":layout}),
            ),
        };
        let result = self.call(method, args)?;
        Ok(OpenResult {
            session_id: session,
            block_id: Some(field(&result["block_ids"], 0)?),
            focused_existing: false,
        })
    }
}

fn same_terminal(owner: u64, child: Option<u64>) -> Result<bool> {
    let Some(child) = child else {
        return Ok(false);
    };
    // Rex can report its macOS login wrapper as both child and foreground.
    // terminal-browser compares the reported process's actual tty via ps.
    let output = Command::new("/bin/ps")
        .args(["-o", "pid=,tty=", "-p", &format!("{owner},{child}")])
        .output()
        .context("Read the Rex processes' terminal")?;
    if !output.status.success() {
        return Ok(false);
    }
    let output = String::from_utf8(output.stdout).context("Read the Rex terminal names")?;
    let tty = |pid: u64| {
        output.lines().find_map(|line| {
            let mut fields = line.split_whitespace();
            (fields.next()?.parse::<u64>().ok()? == pid)
                .then(|| fields.next())
                .flatten()
                .filter(|tty| !tty.starts_with('?') && *tty != "-")
        })
    };
    Ok(tty(owner).is_some_and(|name| tty(child) == Some(name)))
}

fn run_rex(command: &mut Command) -> Result<Value> {
    let output = command.output().context("Start the local Rex CLI")?;
    if !output.status.success() {
        let error = plain(String::from_utf8_lossy(&output.stderr).trim());
        bail!("Rex CLI {}: {error}", output.status);
    }
    serde_json::from_slice(&output.stdout).context("Decode Rex response")
}

fn field(
    value: &Value,
    key: impl serde_json::value::Index + std::fmt::Debug + Copy,
) -> Result<String> {
    value[key]
        .as_str()
        .map(str::to_owned)
        .with_context(|| format!("Rex response missing {key:?}"))
}

/// Record the current Rex block beside the held, exact conversation draft lease.
///
/// # Errors
///
/// Returns an error if the local Rex server cannot verify the current block or
/// if the owner record cannot be saved.
pub(crate) fn publish_owner(lease: &StateLease) -> Result<()> {
    if !is_available() {
        return Ok(());
    }
    let (rex, block_id) = Rex::current()?;
    // Explicit -S selects the safe local socket and makes the CLI ignore
    // ambient block selectors. Resolve the full block ID at the server.
    rex.position(&block_id)?;
    lease.publish_owner(&serde_json::to_value(Owner {
        host_id: rex.host_id()?,
        block_id,
        pid: std::process::id(),
    })?)
}

fn layout(
    args: &Args,
    source: Option<(&Environment, &str)>,
    view: PaneView,
    title: &str,
) -> Result<Value> {
    let binary = env::current_exe().context("Find the running t3oxide binary")?;
    let mut command = Vec::new();
    if let Some(routing) = env::var_os("T3OXIDE_HUB_ROUTING") {
        command.extend([
            "/usr/bin/env".into(),
            format!(
                "T3OXIDE_HUB_ROUTING={}",
                path_argument(Path::new(&routing))?
            ),
        ]);
    }
    if let Some(path) = env::var_os("T3OXIDE_LEAF").filter(|path| !path.is_empty()) {
        if command.is_empty() {
            command.push("/usr/bin/env".into());
        }
        command.push(format!("T3OXIDE_LEAF={}", path_argument(Path::new(&path))?));
    }
    for name in ["T3OXIDE_GITHUB_REPO", "T3OXIDE_LEAF_PLACEMENT"] {
        if let Some(value) = env::var_os(name) {
            if command.is_empty() {
                command.push("/usr/bin/env".into());
            }
            let value = value
                .to_str()
                .context("Rex environment setting must be UTF-8")?;
            command.push(format!("{name}={value}"));
        }
    }
    command.extend([
        path_argument(&binary)?,
        "--state".into(),
        path_argument(&args.state)?,
        "--config".into(),
        path_argument(&args.config)?,
        "--view".into(),
        view.name().into(),
    ]);
    if let Some((environment, thread)) = source {
        command.extend([
            "--env".into(),
            environment.id.clone(),
            "--thread".into(),
            thread.to_owned(),
        ]);
    }
    if !args.theme.is_empty() {
        command.extend(["--theme".into(), args.theme.clone()]);
    }
    if args.no_mouse {
        command.push("--no-mouse".into());
    }
    Ok(
        json!({"block":{"flavor":SHELL,"label":title,"options":{"shell":"none","command":command,
        "cwd":path_argument(&env::current_dir()?)?}}}),
    )
}

fn path_argument(path: &Path) -> Result<String> {
    std::path::absolute(path)?
        .into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("Rex launch paths must be UTF-8"))
}

fn label(title: &str, view: PaneView) -> String {
    let title = plain(title);
    let mut title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return view.fallback_title().into();
    }
    title.truncate(title.floor_char_boundary(128));
    title
}

fn conversation_identity(
    source: Option<(&Environment, &str)>,
    view: PaneView,
) -> Option<ThreadIdentity> {
    source
        .filter(|_| view == PaneView::Conversation)
        .map(|(env, thread)| ThreadIdentity::new(&env.environment_id, thread))
}

fn await_owner(args: &Args, source: Option<&ThreadIdentity>, result: &OpenResult) {
    let (Some(source), Some(block)) = (source, result.block_id.as_deref()) else {
        return;
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline
        && !State::published_draft_owner(&args.state, source)
            .is_some_and(|owner| owner["block_id"] == block)
    {
        thread::sleep(Duration::from_millis(20));
    }
}

/// Open beside the current Rex block or focus the existing conversation owner.
///
/// # Errors
///
/// Returns an error if Rex cannot identify the source block, the existing draft
/// owner is outside Rex, or the native placement fails.
pub fn open(
    args: &Args,
    source: Option<(&Environment, &str)>,
    title: &str,
    placement: Placement,
    view: PaneView,
) -> Result<OpenResult> {
    let (rex, block) = Rex::current()?;
    let _launch = State::rex_launch_lock(&args.state)?;
    let identity = conversation_identity(source, view);
    if let Some(identity) = &identity
        && let Some(owner) = State::draft_owner(&args.state, identity)?
    {
        return rex.focus_owner(owner);
    }
    let anchor = rex.position(&block)?;
    let title = label(title, view);
    let result = rex.add(
        anchor.session_id.clone(),
        Some(&anchor),
        placement,
        view,
        layout(args, source, view, &title)?,
        &title,
    )?;
    await_owner(args, identity.as_ref(), &result);
    Ok(result)
}

fn named_session(rex: &Rex, name: &str) -> Result<Option<String>> {
    let sessions = rex.call("session.list", json!({}))?;
    let mut matches = array(&sessions, "sessions")
        .iter()
        .filter(|session| session["label"] == name);
    let session = matches
        .next()
        .map(|session| field(session, "session_id"))
        .transpose()?;
    ensure!(
        matches.next().is_none(),
        "Several Rex sessions have the label {name:?}"
    );
    Ok(session)
}

fn create_session(
    rex: &Rex,
    args: &Args,
    name: &str,
    source: Option<(&Environment, &str)>,
    view: PaneView,
    title: &str,
) -> Result<OpenResult> {
    let layout = layout(args, source, view, title)?;
    let response = rex.call(
        "session.create",
        json!({"label":name,"initial_windows":[{"window_label":title,"layout":layout}]}),
    )?;
    Ok(OpenResult {
        session_id: field(&response, "session_id")?,
        block_id: Some(field(&response["initial_windows"][0]["block_ids"], 0)?),
        focused_existing: false,
    })
}

fn open_workspace(
    rex: &Rex,
    args: &Args,
    source: Option<(&Environment, &str)>,
) -> Result<OpenResult> {
    let _launch = State::rex_launch_lock(&args.state)?;
    let view = args.rex_view;
    let identity = conversation_identity(source, view);
    if let Some(identity) = &identity
        && let Some(owner) = State::draft_owner(&args.state, identity)?
    {
        return rex.focus_owner(owner);
    }
    let name = args.rex_session.as_deref().unwrap_or(SESSION);
    let title = label(args.rex_title.as_deref().unwrap_or_default(), view);
    let session = named_session(rex, name)?;
    if session.is_none() && args.rex_placement == Placement::Tab {
        let result = create_session(rex, args, name, source, view, &title)?;
        await_owner(args, identity.as_ref(), &result);
        return Ok(result);
    }
    let session = match session {
        Some(session) => session,
        None => {
            create_session(
                rex,
                args,
                name,
                None,
                PaneView::Conversation,
                "Conversations",
            )?
            .session_id
        }
    };
    let snapshot = rex.call("session.view", json!({"session_id":session}))?;
    let active = array(&snapshot, "windows")
        .iter()
        .find(|window| window["window_id"] == snapshot["active_window_id"])
        .and_then(|window| window["focused_block_id"].as_str())
        .map(|block| rex.position(block))
        .transpose()?;
    if source.is_none()
        && view == PaneView::Conversation
        && let Some(active) = active.as_ref()
    {
        return Ok(OpenResult {
            session_id: session,
            block_id: Some(active.block_id.clone()),
            focused_existing: true,
        });
    }
    let result = rex.add(
        session,
        active.as_ref(),
        args.rex_placement,
        view,
        layout(args, source, view, &title)?,
        &title,
    )?;
    await_owner(args, identity.as_ref(), &result);
    Ok(result)
}

pub(crate) fn launch(args: &Args, source: Option<(&Environment, &str)>) -> Result<()> {
    let rex = Rex::local();
    let result = open_workspace(&rex, args, source)?;
    // Print the IDs even if the optional client selection later fails.
    println!("{}", serde_json::to_string(&result)?);
    if let Some(client) = args.rex_client.as_deref() {
        run_rex(rex.command().args([
            "-C",
            client,
            "do",
            "session.select",
            &format!("session_id={}", result.session_id),
            "--json",
        ]))
        .context("Rex workspace is ready; the selected client could not show it")?;
    }
    Ok(())
}

pub(crate) fn program_status(metadata: &Value, requests: &[Value]) -> Option<slt::ProgramStatus> {
    use slt::{ProgramKind, ProgramState, ProgramStatus};

    let status = |state, message| ProgramStatus::new(state).app("t3oxide").message(message);
    // A verified native offer is the only source of a permission or question badge.
    for (offer, kind, message) in [
        (
            "approval_request",
            ProgramKind::Permission,
            "T3 needs approval",
        ),
        (
            "user_input_request",
            ProgramKind::Question,
            "T3 needs a response",
        ),
    ] {
        if requests
            .iter()
            .any(|request| flag(request, "supported") && request["kind"] == offer)
        {
            return Some(status(ProgramState::Blocked, message).kind(kind));
        }
    }
    let runtime = &metadata["runtimeDetails"];
    let lifecycle = runtime["status"]
        .as_str()
        .filter(|status| !status.is_empty())
        .or_else(|| metadata["status"].as_str())?;
    let (state, message) = match lifecycle {
        "preparing" | "queued" | "starting" | "running" => {
            (ProgramState::Working, "T3 conversation is running")
        }
        "completed" => (ProgramState::Done, "T3 conversation completed"),
        "failed" => (ProgramState::Error, "T3 conversation failed"),
        "waiting" if runtime["activitySource"] == "background-work" => {
            (ProgramState::Working, "T3 is waiting for active work")
        }
        _ => return None,
    };
    Some(status(state, message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use slt::{ProgramKind, ProgramState};

    #[test]
    fn clipboard_requires_local_macos_displays_for_the_session() {
        let local = json!({
            "info":{"platform":"macos"},
            "principal":{"kind":"peer","transport":"unix"},
            "connection_state":"connected"
        });
        let mut remote = json!({
            "info":{"platform":"macos"},
            "principal":{"kind":"tailscale","transport":"tcp"},
            "connection_state":"connected"
        });
        assert!(!local_clipboard_displays(&json!({"clients":[]}), "one"));
        assert!(local_clipboard_displays(&json!({"clients":[local]}), "one"));
        remote["session_ids"] = json!(["one"]);
        for clients in [json!([local, remote]), json!([remote, local])] {
            assert!(!local_clipboard_displays(
                &json!({"clients":clients}),
                "one"
            ));
        }
        remote["connection_state"] = json!("lost");
        assert!(local_clipboard_displays(
            &json!({"clients":[local, remote]}),
            "one"
        ));
        assert!(!local_clipboard_displays(
            &json!({"clients":[remote]}),
            "one"
        ));
        remote["connection_state"] = json!("connected");
        remote["session_ids"] = Value::Null;
        assert!(!local_clipboard_displays(
            &json!({"clients":[local, remote]}),
            "one"
        ));
        remote["session_ids"] = json!(["two"]);
        assert!(local_clipboard_displays(
            &json!({"clients":[local, remote]}),
            "one"
        ));
        let mut unknown = local;
        unknown["principal"]["transport"] = Value::Null;
        assert!(!local_clipboard_displays(
            &json!({"clients":[unknown]}),
            "one"
        ));
    }

    #[test]
    fn status_uses_native_lifecycle_and_formal_offers() {
        let metadata = json!({"status":"completed","runtimeDetails":{"status":"running"}});
        assert_eq!(
            program_status(&metadata, &[]).unwrap().state,
            ProgramState::Working
        );
        let unsupported = json!({"supported":false,"kind":"user_input_request"});
        assert!(program_status(&json!({"status":"waiting"}), &[unsupported]).is_none());
        let offer = json!({"supported":true,"kind":"approval_request"});
        let blocked = program_status(&metadata, &[offer]).unwrap();
        assert_eq!(blocked.state, ProgramState::Blocked);
        assert_eq!(blocked.kind, Some(ProgramKind::Permission));
        assert_eq!(blocked.app.as_deref(), Some("t3oxide"));
        assert_eq!(
            program_status(&json!({"status":"completed"}), &[])
                .unwrap()
                .state,
            ProgramState::Done
        );
        assert_eq!(
            program_status(&json!({"status":"failed"}), &[])
                .unwrap()
                .state,
            ProgramState::Error
        );
    }

    #[test]
    fn rex_labels_preserve_unicode_in_one_bounded_line() {
        assert_eq!(label("  a\n\tb\u{001b} ", PaneView::Conversation), "a b");
        assert_eq!(label("", PaneView::Activity), "Activity");
        let title = label(&"あ".repeat(50), PaneView::Browse);
        assert_eq!(title.len(), 126);
    }
}
