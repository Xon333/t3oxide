//! One event-driven client workspace. Background reads never acquire mutation
//! authority; every write is journaled before it reaches the adapter.
mod actions;
mod clipboard;
mod dashboard;
mod files;
mod leaf;
#[cfg(test)]
mod lifecycle_tests;
mod native;
mod operations;
#[cfg(test)]
mod recovery_tests;
mod slt;
mod thread_link;
mod transcript;
mod workspace;

pub(crate) use clipboard::pasteboard_change_count;

use crate::{
    cli::Args,
    config::Environment,
    domain::{
        self, ScheduledTaskFeed, ScheduledTaskStatus, Thread, ThreadPage, array, flag, plain,
        string,
    },
    operation::Mutation,
    projection::Projection,
    rex::{self, PaneView},
    state::{
        LegacyThreadInput, MAX_DRAFT_BYTES, MAX_EDITOR_LINES, PendingLane, State, StateLease,
        ThreadIdentity,
    },
    theme,
    ui::{self, Focus, Mode},
    wire::{self, Connection, Packet},
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use crossbeam_channel::{Receiver, Sender, bounded};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Write,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

fn live_pin_parents(environments: &[Environment], candidates: &Value) -> Vec<(String, String)> {
    let Some(candidates) = candidates.as_array().filter(|refs| {
        refs.len() <= 200 && serde_json::to_vec(refs).is_ok_and(|bytes| bytes.len() <= 16 * 1024)
    }) else {
        return Vec::new();
    };
    let mut live = Vec::new();
    for environment in environments {
        let refs: HashSet<_> = candidates
            .iter()
            .filter_map(|value| {
                let [id, thread] = value.as_array()?.as_slice() else {
                    return None;
                };
                let thread = thread.as_str()?;
                (id == &environment.environment_id && domain::valid_id(thread)).then_some(thread)
            })
            .collect();
        if refs.is_empty() {
            continue;
        }
        let lookup: Vec<_> = refs
            .iter()
            .map(|&id| (&environment.environment_id, id))
            .collect();
        let Ok(connection) = Connection::start(environment.clone()) else {
            continue;
        };
        let Ok(hello) = connection.hello() else {
            continue;
        };
        if !flag(&hello["features"], "linkedPinParents") {
            continue;
        }
        let Ok(value) = connection.request("list", json!({"pinParentLookup": lookup}), None) else {
            continue;
        };
        // Only accept exact identities requested from this verified environment.
        for id in refs {
            let pair = (&environment.environment_id, id);
            if array(&value, "livePinParents").contains(&json!(pair)) {
                live.push((environment.environment_id.clone(), id.to_owned()));
            }
        }
    }
    live
}

pub(super) type Job = Box<dyn FnOnce() + Send + 'static>;
pub(super) struct Pool {
    tx: Sender<Job>,
}
impl Pool {
    fn new(workers: usize, capacity: usize) -> Self {
        let (tx, rx) = bounded::<Job>(capacity);
        for _ in 0..workers {
            let rx = rx.clone();
            thread::spawn(move || {
                while let Ok(job) = rx.recv() {
                    job();
                }
            });
        }
        Self { tx }
    }
    fn submit(&self, job: impl FnOnce() + Send + 'static) -> Result<()> {
        self.tx
            .try_send(Box::new(job))
            .map_err(|_| anyhow!("read queue is full; wait for the current reads"))
    }
}

pub(super) enum ImageStaging {
    Ready(String),
    Notice(&'static str),
}

pub(super) enum Background {
    ClipboardAccess {
        generation: u64,
        draft_version: u64,
        change_count: Option<isize>,
        local: bool,
    },
    StagedImage {
        source: ThreadIdentity,
        result: Result<ImageStaging, String>,
    },
    Files {
        id: String,
        paths: Vec<String>,
    },
    Page {
        profile: usize,
        generation: u64,
        append: bool,
        result: Result<Value, String>,
    },
    ScheduledTasks {
        profile: usize,
        result: Result<ScheduledTaskFeed, ScheduledTaskStatus>,
    },
    Opened {
        generation: u64,
        connection: Result<(Connection, Value), String>,
    },
    Packet {
        generation: u64,
        packet: Packet,
    },
    Disconnected {
        generation: u64,
    },
    Read {
        generation: u64,
        serial: u64,
        kind: ReadKind,
        result: Result<Value, String>,
    },
    Mutation {
        context: MutationContext,
        id: String,
        op: Mutation,
        fields: Value,
        result: Result<Value, String>,
    },
    RexOpened(Result<(), String>),
    LeafWaiting(ThreadIdentity, std::path::PathBuf, rex::LeafWait),
    TerminalClosed,
    GithubReady,
    Saved {
        key: ThreadIdentity,
        version: u64,
        result: Result<(), String>,
    },
}
#[derive(Clone, Copy, Debug)]
pub(super) struct MutationContext {
    generation: u64,
    profile: usize,
    draft_version: Option<u64>,
}
#[derive(Clone, Debug)]
pub(super) enum ReadKind {
    Projects { profile: usize, purpose: NewPurpose },
    Defaults { profile: usize, project: Value },
    Models(ModelScope),
    ModelOption(ModelScope, String),
    Review,
    ReviewItem(leaf::Source),
    Activity,
    Inspect,
    Preview,
    NativeDefaults,
    History { navigation: u64 },
    Watch { navigation: u64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NewPurpose {
    Launch,
    Same,
    Destination,
    NativeDefaults,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ModelScope {
    Current,
    Next,
    Launch,
}
#[derive(Clone, Debug)]
pub(super) enum InputTarget {
    Search,
    LoadedSearch,
    ImagePath(ThreadIdentity),
    LaunchTitle,
    LaunchMessage,
    Question,
    Command,
}
#[derive(Clone, Debug)]
pub(super) enum Intent {
    Leaf(leaf::ReviewAction),
    Workspace(workspace::WorkspaceAction),
    Command(String),
    Lane(String),
    Theme(theme::Choice),
    Environment(Option<usize>),
    Type(String),
    Open(usize, String),
    NewEnvironment(usize, NewPurpose),
    Project(usize, Value, NewPurpose),
    ProjectsMore(usize, u64, NewPurpose),
    Edit(InputTarget),
    LaunchCreate,
    LaunchWorkspace,
    LaunchModels,
    PinDestination,
    ResetDestination,
    Model(usize),
    Option(String),
    OptionValue(String, Value),
    ModelApply,
    ClearOverride,
    Request(Value),
    SavedAnswer(Value),
    Approval(Value, String),
    QuestionOption(Value),
    QuestionNext,
    QuestionBack,
    QuestionSubmit,
    Confirm {
        profile: usize,
        op: Mutation,
        fields: Value,
    },
    ReviewRecovery(Value, PendingLane),
    InspectLegacyThreadInput(LegacyThreadInput),
    RecoveryPayload(Value, PendingLane),
    Recover(Value, PendingLane),
    Forget(Value, PendingLane),
    Inspect(Value),
    ActivityEarlier(String),
    Recall(String),
    NativeScope(String),
    Close,
}
#[derive(Clone, Debug)]
pub(super) struct Choice {
    label: String,
    description: String,
    checked: bool,
    intent: Intent,
}
impl Choice {
    fn new(label: impl Into<String>, description: impl Into<String>, intent: Intent) -> Self {
        Self {
            label: label.into(),
            description: description.into(),
            checked: false,
            intent,
        }
    }
}
#[derive(Clone, Debug)]
pub(super) enum DialogKind {
    ThreadList,
    Menu,
    Question,
    Palette,
    Switcher,
    Text(InputTarget),
    Detail,
}
#[derive(Clone, Debug)]
pub(super) struct Dialog {
    title: String,
    description: String,
    detail: String,
    choices: Vec<Choice>,
    selected: usize,
    scroll: usize,
    kind: DialogKind,
    footer: String,
}
#[derive(Clone, Debug)]
pub(super) struct Launch {
    profile: usize,
    form_key: String,
    lease: Arc<StateLease>,
    project: Value,
    defaults: Value,
    title: String,
    message: String,
    selection: Value,
    workspace: Option<String>,
}
#[derive(Clone, Debug)]
pub(super) struct ModelEdit {
    source: Option<workspace::ViewSource>,
    scope: ModelScope,
    staged: bool,
    catalog: Value,
    original: Value,
    selection: Value,
}
#[derive(Clone, Debug)]
pub(super) struct RequestEdit {
    request: Value,
    index: usize,
    answers: serde_json::Map<String, Value>,
}
enum NavigationTarget {
    Live { saw_sync: bool },
    History,
}
pub(super) struct Navigation {
    token: u64,
    target: NavigationTarget,
    base: u64,
    acknowledged: bool,
}
pub(super) struct Active {
    profile: usize,
    thread: String,
    generation: u64,
    navigation: Option<Navigation>,
    connection: Option<Connection>,
    hello: Value,
    projection: Projection,
    requests: Vec<Value>,
    status: String,
    summary: Option<Thread>,
}
#[derive(Default)]
pub(super) struct Host {
    generation: u64,
    page: ThreadPage,
    error: String,
    loading: bool,
    queued: Option<(bool, bool, String, bool)>,
    request: Option<(bool, bool, String, bool)>,
    windowed: bool,
    appended: bool,
    refresh_loaded: bool,
    projects: Vec<Value>,
    projects_more: bool,
    schedule: ScheduledTaskFeed,
    schedule_requested_at: Option<Instant>,
    schedule_loading: bool,
}
pub(super) type DraftCache = Arc<Mutex<HashMap<ThreadIdentity, (u64, String)>>>;

#[derive(Default)]
struct BrowseProjection {
    rows: Arc<[ui::ThreadView]>,
    row_for_selection: Vec<usize>,
}

pub struct App {
    pub(super) args: Args,
    pub(super) environments: Vec<Environment>,
    pub(super) state: Arc<State>,
    pub(super) hosts: Vec<Host>,
    pub(super) threads: Vec<Thread>,
    pub(super) visible: Vec<(usize, usize)>,
    browse: BrowseProjection,
    pub(super) selected: usize,
    pub(super) active: Option<Active>,
    pub(super) generation: u64,
    pub(super) serial: u64,
    pub(super) navigation_serial: u64,
    pub(super) mode: Mode,
    pub(super) focus: Focus,
    pub(super) filter: String,
    pub(super) server_search: bool,
    pub(super) lane: String,
    pub(super) completed_collapsed: bool,
    pub(super) completed_count: usize,
    pub(super) opened_completion: Option<(usize, String, Option<String>)>,
    pub(super) kind: String,
    pub(super) scope: Option<usize>,
    pub(super) expanded: HashSet<String>,
    pub(super) composer: String,
    pub(super) modal_editor: String,
    pub(super) dialog: Option<Dialog>,
    pub(super) launch: Option<Launch>,
    pub(super) model_edit: Option<ModelEdit>,
    pub(super) request_edit: Option<RequestEdit>,
    pub(super) creation_profile: Option<usize>,
    pub(super) delivery: String,
    pub(super) notice: String,
    pub(super) quit: bool,
    pub(super) mouse: bool,
    theme: theme::Selection,
    pub(super) transcript_scroll: usize,
    pub(super) follow: bool,
    transcript_layout: ui::TranscriptLayout,
    transcript_messages: Arc<[ui::MessageView]>,
    thread_context: Arc<[ui::ContextItem]>,
    transcript_revision: Option<(u64, u64, Option<Arc<str>>)>,
    report_web_urls: Arc<HashMap<String, url::Url>>,
    pub(super) tx: Sender<Background>,
    pub(super) rx: Receiver<Background>,
    pub(super) pool: Pool,
    pub(super) metadata_pool: Pool,
    pub(super) storage_pool: Pool,
    pub(super) draft_cache: DraftCache,
    pub(super) draft_version: u64,
    pub(super) save_at: Option<Instant>,
    pub(super) form_save_at: Option<Instant>,
    pub(super) draft_error: String,
    pending_clipboard_paste: Option<ThreadIdentity>,
    staging_image: Option<ThreadIdentity>,
    pub(super) draft_lease: Option<Arc<StateLease>>,
    scratchpad: crate::scratchpad::Session,
    leaf: Option<std::path::PathBuf>,
    leaf_watch: Vec<(ThreadIdentity, std::path::PathBuf, Option<rex::LeafWait>)>,
    next_leaf_check: Instant,
    foreground_leaf: Option<rex::LeafCommand>,
    rex_pool: Pool,
    hubs: domain::HubRouting,
    companion_started: bool,
    pub(super) recents: VecDeque<(usize, String)>,
    pub(super) return_positions: HashMap<String, (usize, bool)>,
    file_read: Option<files::Pending>,
    file_result: Option<(String, Vec<String>)>,
    pub(super) read_connection: Option<Connection>,
    pub(super) read_cancel: Option<(Connection, String)>,
    pub(super) clipboard_request: Option<String>,
    pub(super) pending_external_edit: bool,
    pub(super) pending_attention: Option<(usize, String, String, String)>,
    pub(super) receipt: Option<Value>,
    pub(super) native_scope: String,
    pub(super) workspace: workspace::WorkspaceState,
}

impl App {
    pub fn new(args: Args, environments: Vec<Environment>, state: Arc<State>) -> Result<Self> {
        workspace::migrate_launch_forms(&state, &environments)?;
        let snapshot = state.snapshot();
        let mode = Mode::Dev;
        let creation_profile = if args.env.is_empty() {
            None
        } else {
            Some(
                environments
                    .iter()
                    .position(|e| e.id == args.env)
                    .context("unknown configured environment")?,
            )
        };
        let (tx, rx) = bounded(128);
        let hosts = (0..environments.len()).map(|_| Host::default()).collect();
        let workspace = workspace::WorkspaceState::new(&snapshot, &environments);
        let report_web_urls = environments
            .iter()
            .filter_map(|environment| {
                let url = crate::config::parse_web_url(environment.web_url.as_deref()?).ok()?;
                Some((environment.environment_id.clone(), url))
            })
            .collect::<HashMap<_, _>>();
        let host_workers = environments.len().clamp(1, 8);
        let hubs = domain::HubRouting::load(&args.config)?;
        Ok(Self {
            mouse: !args.no_mouse,
            theme: theme::Selection::default(),
            args,
            environments,
            state,
            hosts,
            threads: Vec::new(),
            visible: Vec::new(),
            browse: BrowseProjection::default(),
            selected: 0,
            active: None,
            generation: 0,
            serial: 0,
            navigation_serial: 0,
            mode,
            focus: Focus::Navigator,
            filter: String::new(),
            server_search: false,
            lane: "Browse".into(),
            completed_collapsed: false,
            completed_count: 0,
            opened_completion: None,
            kind: "all".into(),
            scope: None,
            expanded: HashSet::new(),
            composer: String::new(),
            modal_editor: String::new(),
            dialog: None,
            launch: None,
            model_edit: None,
            request_edit: None,
            creation_profile,
            delivery: "auto".into(),
            notice: String::new(),
            quit: false,
            transcript_scroll: 0,
            follow: true,
            transcript_layout: ui::TranscriptLayout::default(),
            transcript_messages: Arc::default(),
            thread_context: Arc::default(),
            transcript_revision: None,
            report_web_urls: Arc::new(report_web_urls),
            tx,
            rx,
            pool: Pool::new(2, 16),
            metadata_pool: Pool::new(host_workers, 16),
            storage_pool: Pool::new(1, 4),
            draft_cache: Arc::new(Mutex::new(HashMap::new())),
            draft_version: 0,
            save_at: None,
            form_save_at: None,
            draft_error: String::new(),
            pending_clipboard_paste: None,
            staging_image: None,
            draft_lease: None,
            rex_pool: Pool::new(1, 4),
            hubs,
            scratchpad: Default::default(),
            companion_started: false,
            recents: VecDeque::new(),
            return_positions: HashMap::new(),
            read_connection: None,
            file_read: None,
            file_result: None,
            read_cancel: None,
            clipboard_request: None,
            leaf: rex::leaf_executable(),
            leaf_watch: Vec::new(),
            next_leaf_check: Instant::now(),
            foreground_leaf: None,
            pending_external_edit: false,
            pending_attention: None,
            receipt: None,
            native_scope: "project".into(),
            workspace,
        })
    }

    pub fn run(self) -> Result<()> {
        self.run_slt()
    }

    pub(super) fn is_read_only_pane(&self) -> bool {
        self.args.rex_view != PaneView::Conversation
    }

    fn wait_foreground(
        &mut self,
        child: &mut std::process::Child,
    ) -> Result<std::process::ExitStatus> {
        thread::scope(|scope| {
            let (done, status) = bounded(1);
            scope.spawn(move || {
                let _ = done.send(child.wait());
            });
            loop {
                crossbeam_channel::select_biased! {
                    recv(status) -> result => return Ok(result??),
                    recv(self.rx) -> event => {
                        let Ok(event) = event else { return Ok(status.recv()??) };
                        if let Err(error) = self.handle(event) {
                            self.error(error);
                        }
                    }
                }
            }
        })
    }

    fn external_editor(&mut self) -> Result<()> {
        use std::io::Read;
        let active = self.active.as_ref().context("Open a conversation first")?;
        let profile = active.profile;
        let thread = active.thread.clone();
        let env = self.environments[profile].environment_id.clone();
        let original = self.text().to_owned();
        let mut file = tempfile::Builder::new()
            .prefix("t3oxide-draft-")
            .suffix(".md")
            .tempfile_in(
                self.state
                    .path()
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new(".")),
            )?;
        file.write_all(original.as_bytes())?;
        file.as_file().sync_all()?;
        let path = file.into_temp_path();
        let command = std::env::var("VISUAL")
            .or_else(|_| std::env::var("EDITOR"))
            .unwrap_or_else(|_| "vi".into());
        let argv = shell_words::split(&command).context("VISUAL / EDITOR has invalid quoting")?;
        ensure!(!argv.is_empty(), "VISUAL / EDITOR is empty");
        let mut child = std::process::Command::new(&argv[0])
            .args(&argv[1..])
            .arg(&path)
            .spawn()
            .context("Could not start external editor")?;
        let status = self.wait_foreground(&mut child)?;
        if !status.success() {
            let path = path.keep()?;
            bail!(
                "Editor exited unsuccessfully. Original draft preserved; edited file: {}",
                path.display()
            )
        }
        let mut bytes = Vec::new();
        if let Err(error) = std::fs::File::open(&path)
            .and_then(|f| f.take((MAX_DRAFT_BYTES + 1) as u64).read_to_end(&mut bytes))
        {
            let path = path.keep()?;
            bail!(
                "Edited draft could not be read ({error}); preserved at {}",
                path.display()
            )
        }
        if bytes.len() > MAX_DRAFT_BYTES {
            let path = path.keep()?;
            bail!(
                "Edited draft exceeds 64 KiB; preserved at {}",
                path.display()
            )
        }
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => {
                let path = path.keep()?;
                bail!(
                    "Edited draft is not UTF-8 ({error}); preserved at {}",
                    path.display()
                )
            }
        };
        if text.split('\n').count() > MAX_EDITOR_LINES {
            let path = path.keep()?;
            bail!(
                "Edited draft exceeds the supported line limit; preserved at {}",
                path.display()
            )
        }
        if text != original {
            if self
                .active
                .as_ref()
                .is_some_and(|a| a.profile == profile && a.thread == thread)
            {
                self.replace_text(text);
                self.flush_draft()?;
            } else {
                self.state.set_draft(&env, &thread, &text)?;
            }
        }
        self.notice = "External edit saved to its original conversation. Nothing sent.".into();
        Ok(())
    }

    pub(super) fn error(&mut self, error: impl std::fmt::Display) {
        self.notice = plain(&format!("{error}"));
    }
    pub(super) fn selected_thread(&self) -> Option<&Thread> {
        self.visible
            .get(self.selected)
            .and_then(|(i, _)| self.threads.get(*i))
    }
    pub(super) fn active_env(&self) -> Result<&Environment> {
        self.active
            .as_ref()
            .map(|a| &self.environments[a.profile])
            .context("Open a conversation first")
    }
    pub(super) fn metadata(&self) -> Value {
        self.active
            .as_ref()
            .and_then(|a| a.projection.snapshot())
            .map(|s| s.metadata.clone())
            .unwrap_or(Value::Null)
    }
    pub(super) fn draft_key(&self) -> Option<ThreadIdentity> {
        let active = self.active.as_ref()?;
        Some(ThreadIdentity::new(
            &self.environments[active.profile].environment_id,
            &active.thread,
        ))
    }
    pub(super) fn text(&self) -> &str {
        &self.composer
    }
    pub(super) fn replace_text(&mut self, text: String) {
        self.composer = text;
        self.changed_draft();
    }
    pub(super) fn changed_draft(&mut self) {
        if self.draft_lease.is_some()
            && let Some(key) = self.draft_key()
        {
            let mut cache = self.draft_cache.lock().unwrap();
            self.draft_version = self
                .draft_version
                .max(cache.get(&key).map(|(v, _)| *v).unwrap_or(0))
                .saturating_add(1);
            cache.insert(key, (self.draft_version, self.text().to_owned()));
            self.save_at = Some(Instant::now() + Duration::from_millis(200));
        }
    }
    pub(super) fn flush_draft(&mut self) -> Result<()> {
        self.save_at = None;
        if self.draft_lease.is_some()
            && let Some(key) = self.draft_key()
        {
            let mut cache = self.draft_cache.lock().unwrap();
            let text = self.text();
            // An ACK can reach the worker before the UI consumes its event.
            // Its newer empty cache marker must win over the still drawn editor.
            if let Some((version, cached)) = cache.get(&key)
                && *version > self.draft_version
                && cached.is_empty()
            {
                self.composer.clear();
                self.draft_version = *version;
                self.draft_error.clear();
                return Ok(());
            }
            cache.insert(key.clone(), (self.draft_version, text.to_owned()));
            self.state
                .set_draft(&key.environment, &key.thread, text)
                .context("Draft could not be saved; keep this client open")?;
        }
        self.draft_error.clear();
        Ok(())
    }
    fn schedule_save(&mut self) -> Result<()> {
        self.save_at = None;
        let (Some(key), Some(lease)) = (self.draft_key(), self.draft_lease.as_ref()) else {
            return Ok(());
        };
        let lease = Arc::downgrade(lease);
        let version = self.draft_version;
        let state = self.state.clone();
        let cache = self.draft_cache.clone();
        let tx = self.tx.clone();
        self.storage_pool.submit(move || {
            let result = (|| -> Result<()> {
                let Some(_lease) = lease.upgrade() else {
                    return Ok(());
                };
                let cache = cache.lock().unwrap();
                if let Some((current, text)) = cache.get(&key)
                    && *current == version
                {
                    state.set_draft(&key.environment, &key.thread, text)?;
                }
                Ok(())
            })();
            let _ = tx.send(Background::Saved {
                key,
                version,
                result: result.map_err(|e| e.to_string()),
            });
        })
    }
    pub(super) fn save_ui(&self) -> Result<()> {
        if self.is_read_only_pane() {
            return Ok(());
        }
        self.save_reading_position()?;
        self.save_review_position()
    }

    pub(super) fn active_summary(&self) -> Option<&Thread> {
        let active = self.active.as_ref()?;
        active.summary.as_ref().or_else(|| {
            self.threads
                .iter()
                .find(|row| row.profile == active.profile && row.id == active.thread)
        })
    }

    pub(super) fn set_lane(&mut self, lane: String) -> Result<()> {
        self.lane = lane;
        self.rebuild();
        let pins = self.lane == "Pins";
        for profile in 0..self.environments.len() {
            let (search, query) = self.metadata_query(profile);
            let browse_priority = pins || !search && self.lane == "Browse";
            if self.scope.is_none_or(|scope| scope == profile)
                && (self.hosts[profile].page.navigation_pins_only != pins
                    || self.hosts[profile].page.browse_priority != browse_priority
                    || pins
                    || self.hosts[profile].loading)
            {
                self.refresh_profile(profile, false, search, query, false)?;
            }
        }
        Ok(())
    }

    fn metadata_query(&self, profile: usize) -> (bool, String) {
        let host = &self.hosts[profile];
        host.queued
            .as_ref()
            .or(host.request.as_ref())
            .map(|(_, search, query, _)| (*search, query.clone()))
            .unwrap_or_else(|| (host.page.search, host.page.query.clone()))
    }

    pub(super) fn refresh(&mut self, append: bool, search: bool) -> Result<()> {
        if search {
            ensure!(
                (2..=200).contains(&self.filter.chars().count()) && self.filter.len() <= 800,
                "Server search needs 2–200 characters"
            );
            self.lane = "All".into();
        }
        if !append {
            self.server_search = search;
        }
        for profile in 0..self.environments.len() {
            if self.scope.is_none_or(|p| p == profile) {
                let native_search = if append {
                    self.hosts[profile].page.search
                } else {
                    search
                };
                let query = if append {
                    self.hosts[profile].page.query.clone()
                } else {
                    self.filter.clone()
                };
                if !append
                    && !search
                    && self.lane == "Browse"
                    && query.is_empty()
                    && !self.hosts[profile].schedule_loading
                {
                    self.hosts[profile].schedule_requested_at = None;
                }
                self.refresh_profile(profile, append, native_search, query, false)?;
            }
        }
        self.notice = if search {
            "Searching names and native recent messages…".into()
        } else {
            "Refreshing native conversation metadata…".into()
        };
        Ok(())
    }
    fn refresh_profile(
        &mut self,
        profile: usize,
        append: bool,
        search: bool,
        query: String,
        refresh_loaded: bool,
    ) -> Result<()> {
        let navigation_pins_only = self.lane == "Pins";
        let browse_priority = navigation_pins_only || !search && self.lane == "Browse";
        let pin_environments = if browse_priority {
            self.environments
                .iter()
                .enumerate()
                .filter(|(index, env)| *index != profile && env.enabled)
                .map(|(_, env)| env.clone())
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let refresh_loaded = refresh_loaded && !navigation_pins_only;
        let include_thread = self
            .active
            .as_ref()
            .filter(|active| active.profile == profile)
            .map(|active| active.thread.clone());
        let host = &mut self.hosts[profile];
        if host.loading {
            if !refresh_loaded || host.queued.is_none() {
                host.queued = Some((append, search, query, refresh_loaded));
            }
            return Ok(());
        }
        if append {
            ensure!(
                host.page.search == search
                    && host.page.query == query
                    && host.page.navigation_pins_only == navigation_pins_only
                    && host.page.browse_priority == browse_priority,
                "Thread scope changed. Refresh before loading more conversations."
            );
        }
        let cursor = if append {
            let Some(cursor) = host.page.next_cursor else {
                return Ok(());
            };
            cursor
        } else {
            0
        };
        host.generation += 1;
        let generation = host.generation;
        host.loading = true;
        host.refresh_loaded = refresh_loaded;
        let env = self.environments[profile].clone();
        let hubs = if browse_priority {
            json!(self.hubs.targets(&env.id))
        } else {
            json!([])
        };
        let tx = self.tx.clone();
        let load_schedule = browse_priority
            && !navigation_pins_only
            && !append
            && !refresh_loaded
            && query.is_empty()
            && self.active.is_none()
            && !host.schedule_loading
            && host
                .schedule_requested_at
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(45));
        host.request = Some((append, search, query.clone(), refresh_loaded));
        let task = self.metadata_pool.submit(move || {
            let connection = Connection::start(env).and_then(|connection| {
                let hello = connection.hello()?;
                Ok((connection, hello))
            });
            let result = connection.as_ref().map_err(ToString::to_string).and_then(|(c, hello)| {
                let query = if search { query.as_str() } else { "" };
                let mut fields = json!({
                    "query": query, "serverSearch": search, "limit": 200, "cursor": cursor,
                    "lifecycle": "all", "grouped": false, "includeChildren": true,
                    "navigationPinsOnly": navigation_pins_only, "browsePriority": browse_priority,
                    "dashboardPriority": browse_priority && !navigation_pins_only,
                    "browseHubs": hubs, "includeThreadId": include_thread,
                    "resolvePinParents": !pin_environments.is_empty() && flag(&hello["features"], "linkedPinParents"),
                });
                let mut value = c.request("list", fields.clone(), None).map_err(|error| error.to_string())?;
                let mut last_batch = 0;
                while let Some(candidates) = value.get("pinParents") {
                    let batch = value["pinParentBatch"].as_u64().unwrap_or_default();
                    if batch <= last_batch {
                        return Err("Invalid pin parent scan response".to_owned());
                    }
                    last_batch = batch;
                    fields["pinParentBatch"] = json!(batch);
                    fields["livePinParents"] = json!(live_pin_parents(&pin_environments, candidates));
                    value = c.request("list", fields.clone(), None).map_err(|error| error.to_string())?;
                }
                value["_clientQuery"] = json!(query);
                value["_clientBrowsePriority"] = json!(browse_priority);
                Ok(value)
            });
            let _ = tx.send(Background::Page {
                profile,
                generation,
                append,
                result,
            });
            if load_schedule {
                let result = match &connection {
                    Ok((c, hello)) => native::read_scheduled_tasks(c, hello),
                    Err(_) => Err(ScheduledTaskStatus::Unavailable),
                };
                let _ = tx.send(Background::ScheduledTasks { profile, result });
            }
        });
        if let Err(e) = task {
            host.loading = false;
            host.error = e.to_string();
            return Err(e);
        }
        if load_schedule {
            host.schedule_loading = true;
            host.schedule_requested_at = Some(Instant::now());
        }
        Ok(())
    }

    fn snooze_wake_delay(&mut self, now: time::OffsetDateTime) -> Result<Option<Duration>> {
        if !matches!(self.lane.as_str(), "Browse" | "Pins" | "Needs you") {
            return Ok(None);
        }
        let mut next = None;
        let mut woke = false;
        for profile in 0..self.hosts.len() {
            let host = &mut self.hosts[profile];
            if host.loading || self.scope.is_some_and(|selected| selected != profile) {
                continue;
            }
            if let Some(at) = host.page.next_snooze_wake_at {
                if at <= now {
                    host.page.next_snooze_wake_at = None;
                    let (search, query) = self.metadata_query(profile);
                    self.refresh_profile(profile, false, search, query, false)?;
                    woke = true;
                } else {
                    next = Some(next.map_or(at, |current: time::OffsetDateTime| current.min(at)));
                }
            }
        }
        if woke {
            self.rebuild();
        }
        Ok(next.and_then(|at| (at - now).try_into().ok()))
    }

    pub(super) fn rebuild(&mut self) {
        let previous = self.selected_thread().map(Thread::key);
        self.threads = self
            .hosts
            .iter()
            .flat_map(|h| h.page.threads.iter().cloned())
            .collect();
        // Server matches may come from messages, not titles: do not erase them
        // by applying the loaded-title filter a second time.
        let search = self.server_search;
        let mut expanded = self
            .workspace_expansion()
            .unwrap_or_else(|| self.expanded.clone());
        if search {
            // Each returned row is an explicit search match, including children
            // whose parent also matched. Keep browsing expansion independent.
            expanded.extend(self.threads.iter().map(Thread::key));
        }
        let unread = self
            .threads
            .iter()
            .filter(|thread| {
                self.state.is_thread_unread(
                    &self.environments[thread.profile].environment_id,
                    &thread.id,
                    thread.activity_generation().as_deref(),
                )
            })
            .map(Thread::key)
            .collect();
        self.visible = domain::visible_threads_with_unread(
            &self.threads,
            if search { "" } else { &self.filter },
            &self.lane,
            &self.kind,
            self.scope,
            &expanded,
            &unread,
        );
        self.workspace_order();
        self.selected = previous
            .and_then(|key| {
                self.visible
                    .iter()
                    .position(|(i, _)| self.threads[*i].key() == key)
            })
            .unwrap_or(self.selected)
            .min(self.visible.len().saturating_sub(1));
        self.browse = self.project_browse_rows(&unread);
    }

    fn project_browse_rows(&self, unread: &HashSet<String>) -> BrowseProjection {
        let threads: Vec<_> = self
            .visible
            .iter()
            .map(|(index, _)| {
                let thread = &self.threads[*index];
                let hub = self
                    .hubs
                    .hub_name(thread, &self.environments[thread.profile].id);
                let title = hub.unwrap_or(if thread.title.is_empty() {
                    "Untitled conversation"
                } else {
                    &thread.title
                });
                (thread, title, hub.is_some())
            })
            .collect();

        let mut titles = HashMap::new();
        let mut projects = HashMap::new();
        for (thread, title, _) in &threads {
            for (groups, name) in [
                (&mut titles, *title),
                (&mut projects, thread.project.as_str()),
            ] {
                let first_host = groups.entry(name).or_insert(Some(thread.profile));
                if *first_host != Some(thread.profile) {
                    *first_host = None;
                }
            }
        }
        let mut order: Vec<_> = (0..threads.len()).collect();
        order.sort_by(|left, right| {
            let (left, _, left_hub) = threads[*left];
            let (right, _, right_hub) = threads[*right];
            if left_hub && right_hub {
                left.pin_order(right)
            } else {
                right_hub.cmp(&left_hub)
            }
        });
        let now = time::OffsetDateTime::now_utc();
        let mut row_for_selection = vec![0; order.len()];
        let rows = order
            .into_iter()
            .enumerate()
            .map(|(row, selection)| {
                row_for_selection[selection] = row;
                let (thread, title, hub) = threads[selection];
                let key = thread.key();
                let section = if unread.contains(&key) {
                    "Unread"
                } else {
                    "Completed"
                };
                let available = self.hosts[thread.profile].error.is_empty()
                    && !flag(&thread.raw, "_metadataStale");
                let browse_project = thread.browse_project_at(now);
                let action = thread.action_label_at(now).filter(|_| available);
                ui::ThreadView {
                    key,
                    title: title.to_owned(),
                    source: self.row_source(thread),
                    hide_from_browse_projects: !browse_project && self.kind != "subagents",
                    failed: available && thread.status == "failed",
                    pinned: thread.shelf_pinned_at(now),
                    snooze_wake_at: thread.snooze_wake_at().filter(|at| *at > now),
                    hub,
                    host_badge: titles.get(title) == Some(&None),
                    project_host_badge: projects.get(thread.project.as_str()) == Some(&None),
                    needs_you: action.is_some(),
                    action_label: action.unwrap_or_default().into(),
                    working: available && browse_project && thread.working(),
                    subagent_count: thread.child_count().unwrap_or_default(),
                    section: section.into(),
                }
            })
            .collect();
        BrowseProjection {
            rows,
            row_for_selection,
        }
    }
    pub(super) fn open(&mut self, profile: usize, thread: String) -> Result<()> {
        self.preserve_workspace_position()?;
        ensure!(
            profile < self.environments.len() && domain::valid_id(&thread),
            "Invalid conversation destination"
        );
        self.preserve_open_form()?;
        self.flush_draft()?;
        let env = self.environments[profile].clone();
        let source = ThreadIdentity::new(&env.environment_id, &thread);
        if !self.is_read_only_pane() && self.draft_key().as_ref() != Some(&source) {
            let lease = self.state.claim_draft(&source)?;
            if rex::is_available() {
                let pending = Arc::downgrade(&lease);
                let tx = self.tx.clone();
                self.rex_pool.submit(move || {
                    if let Some(lease) = pending.upgrade()
                        && let Err(error) = rex::publish_owner(&lease)
                    {
                        let _ = tx.send(Background::RexOpened(Err(error.to_string())));
                    }
                })?;
            }
            self.draft_lease = Some(lease);
        }
        self.opened_completion = match self
            .threads
            .iter()
            .find(|row| row.profile == profile && row.id == thread)
        {
            Some(row) => row
                .activity_generation()
                .map(|generation| (profile, thread.clone(), Some(generation)))
                .or_else(|| Some((profile, thread.clone(), None))),
            None => Some((profile, thread.clone(), None)),
        };
        if self.is_read_only_pane() {
            self.opened_completion = None;
        }
        if let Some(old) = self.active.take() {
            let key = domain::thread_key(old.profile, &old.thread);
            self.return_positions
                .insert(key, (self.transcript_scroll, self.follow));
            if let Some(c) = old.connection {
                c.close();
            }
        }
        while self.return_positions.len() > 64 {
            if let Some(k) = self.return_positions.keys().next().cloned() {
                self.return_positions.remove(&k);
            }
        }
        self.cancel_modal_read();
        self.generation += 1;
        let generation = self.generation;
        let (saved, version) = {
            let mut cache = self.draft_cache.lock().unwrap();
            let key = ThreadIdentity::new(&env.environment_id, &thread);
            let saved = if self.is_read_only_pane() {
                String::new()
            } else {
                self.state.draft(&env.environment_id, &thread)
            };
            let version = cache
                .get(&key)
                .filter(|(_, text)| text == &saved)
                .map(|(v, _)| *v)
                .unwrap_or_else(|| {
                    self.draft_version
                        .max(cache.get(&key).map(|(v, _)| *v).unwrap_or(0))
                        .saturating_add(1)
                });
            cache.insert(key, (version, saved.clone()));
            (saved, version)
        };
        let key = domain::thread_key(profile, &thread);
        let restored = self.return_positions.remove(&key);
        self.composer = saved;
        self.transcript_scroll = 0;
        self.follow = true;
        if let Some((scroll, follow)) = restored {
            self.transcript_scroll = scroll;
            self.follow = follow;
        }
        self.draft_version = version;
        let summary = self
            .threads
            .iter()
            .find(|row| row.profile == profile && row.id == thread)
            .cloned();
        self.active = Some(Active {
            summary,
            profile,
            thread: thread.clone(),
            generation,
            navigation: Some(Navigation {
                token: 0,
                target: NavigationTarget::Live { saw_sync: false },
                base: 0,
                acknowledged: false,
            }),
            connection: None,
            hello: Value::Null,
            projection: Projection::default(),
            requests: Vec::new(),
            status: "Connecting".into(),
        });
        self.receipt = None;
        self.dialog = None;
        self.request_edit = None;
        self.launch = None;
        self.focus = Focus::Composer;
        self.recents.retain(|(p, t)| *p != profile || t != &thread);
        self.recents.push_front((profile, thread));
        self.recents.truncate(32);
        // Track a connecting helper immediately so switching sources closes
        // its handshake even when another foreground read is still retiring.
        let connection = Connection::start(env)?;
        self.active.as_mut().unwrap().connection = Some(connection.clone());
        self.save_ui()?;
        let tx = self.tx.clone();
        self.pool.submit(move || {
            let result = match connection.hello() {
                Ok(hello) => Ok((connection, hello)),
                Err(error) => {
                    connection.close();
                    Err(error.to_string())
                }
            };
            if let Err(crossbeam_channel::SendError(Background::Opened {
                connection: Ok((c, _)),
                ..
            })) = tx.send(Background::Opened {
                generation,
                connection: result,
            }) {
                c.close();
            }
        })
    }

    fn handle(&mut self, event: Background) -> Result<()> {
        match event {
            Background::Files { id, paths } => self.file_reply(id, paths),
            Background::LeafWaiting(key, path, waiter) => {
                self.leaf_watch.push((key, path, Some(waiter)));
                self.next_leaf_check = Instant::now();
            }
            Background::RexOpened(result) => result.map_err(anyhow::Error::msg)?,
            Background::TerminalClosed => self.quit = true,
            Background::GithubReady => {}
            Background::Saved {
                key,
                version,
                result,
            } => {
                if self.draft_key().as_ref() == Some(&key) && version == self.draft_version {
                    match result {
                        Ok(()) => self.draft_error.clear(),
                        Err(e) => {
                            self.draft_error = e.clone();
                            self.error(e);
                        }
                    }
                }
            }
            Background::ScheduledTasks { profile, result } => {
                let host = &mut self.hosts[profile];
                host.schedule_loading = false;
                match result {
                    Ok(feed) => host.schedule = feed,
                    Err(ScheduledTaskStatus::Unsupported) => {
                        host.schedule = ScheduledTaskFeed {
                            status: ScheduledTaskStatus::Unsupported,
                            ..ScheduledTaskFeed::default()
                        };
                    }
                    Err(status) => host.schedule.status = status,
                }
            }
            Background::Page {
                profile,
                generation,
                append,
                result,
            } => {
                let host = &mut self.hosts[profile];
                if generation != host.generation {
                    return Ok(());
                }
                host.loading = false;
                host.request = None;
                match result.and_then(|v| {
                    let inventory = (|| -> Result<_> {
                        let projects = v["projects"]
                            .as_array()
                            .context("Host companion returned no valid project inventory; upgrade or repair the host companion")?;
                        ensure!(
                            projects.len() <= 200
                                && serde_json::to_vec(projects)?.len() <= 50 * 1024,
                            "Native project inventory exceeds its bounds"
                        );
                        let more = v["projectsMore"]
                            .as_bool()
                            .context("Missing project inventory completeness")?;
                        let mut ids = HashSet::new();
                        for project in projects {
                            let id = string(project, "id");
                            ensure!(
                                project.is_object()
                                    && domain::valid_id(&id)
                                    && ids.insert(id)
                                    && project["title"]
                                        .as_str()
                                        .is_some_and(|title| title.len() <= 512),
                                "Invalid or duplicate native project identity"
                            );
                        }
                        Ok((projects.clone(), more))
                    })()
                    .map_err(|error| error.to_string())?;
                    let source_id = string(&v, "sourceThreadId");
                    let source = v
                        .get("sourceThread")
                        .filter(|value| !value.is_null())
                        .map(|row| Thread::parse(profile, row.clone()))
                        .transpose()
                        .map_err(|error| error.to_string())?;
                    if source.as_ref().is_some_and(|source| source.id != source_id) {
                        return Err("Attached metadata changed its source".to_owned());
                    }
                    ThreadPage::parse(profile, v)
                        .map(|page| (page, inventory, source_id, source))
                        .map_err(|e| e.to_string())
                }) {
                    Ok((mut page, (projects, projects_more), source_id, source)) => {
                        if let Some(active) = self
                            .active
                            .as_mut()
                            .filter(|active| active.profile == profile)
                            && let Some(row) = source
                                .as_ref()
                                .filter(|row| row.id == active.thread)
                                .or_else(|| page.threads.iter().find(|row| row.id == active.thread))
                        {
                            active.summary = Some(row.clone());
                        }
                        if source.is_none()
                            && let Some(active) = self.active.as_mut().filter(|active| {
                                active.profile == profile && active.thread == source_id
                            })
                            && let Some(row) = &mut active.summary
                        {
                            row.raw["_metadataStale"] = json!(true);
                        }
                        for row in &mut host.page.threads {
                            if let Some(source) =
                                source.as_ref().filter(|source| source.id == row.id)
                            {
                                *row = source.clone();
                            } else if source.is_none() && row.id == source_id {
                                row.raw["_metadataStale"] = json!(true);
                            }
                        }
                        let events: Vec<_> = page
                            .threads
                            .iter()
                            .filter_map(|row| {
                                row.activity_generation().map(|generation| {
                                    let inbox = row.inbox();
                                    let at = ["activityEventAt", "updatedAt"]
                                        .into_iter()
                                        .filter_map(|field| inbox[field].as_str())
                                        .find_map(|value| {
                                            time::OffsetDateTime::parse(
                                                value,
                                                &time::format_description::well_known::Rfc3339,
                                            )
                                            .ok()
                                        });
                                    (row.id.clone(), generation, at)
                                })
                            })
                            .collect();
                        self.state.observe_native_thread_activity(
                            &self.environments[profile].environment_id,
                            &events,
                        )?;
                        host.projects = projects;
                        host.projects_more = projects_more;
                        host.error.clear();
                        let same_scope = host.page.search == page.search
                            && host.page.query == page.query
                            && host.page.navigation_pins_only == page.navigation_pins_only
                            && host.page.browse_priority == page.browse_priority;
                        if host.refresh_loaded && same_scope && !host.page.threads.is_empty() {
                            for fresh in page.threads {
                                if let Some(current) =
                                    host.page.threads.iter_mut().find(|row| row.id == fresh.id)
                                {
                                    *current = fresh
                                } else {
                                    host.page.threads.push(fresh)
                                }
                            }
                            host.page.observed_at = page.observed_at;
                            host.page.next_snooze_wake_at = page.next_snooze_wake_at;
                            if host.page.threads.len() > 1600 {
                                host.page.threads.truncate(1600);
                                host.windowed = true;
                            }
                        } else if append {
                            host.appended = true;
                            for fresh in page.threads.drain(..) {
                                if let Some(current) =
                                    host.page.threads.iter_mut().find(|row| row.id == fresh.id)
                                {
                                    *current = fresh;
                                } else {
                                    host.page.threads.push(fresh);
                                }
                            }
                            host.page.more = page.more;
                            host.page.next_cursor = page.next_cursor;
                            host.page.observed_at = page.observed_at;
                            host.page.next_snooze_wake_at = page.next_snooze_wake_at;
                            if host.page.threads.len() > 1600 {
                                host.page.threads.drain(..host.page.threads.len() - 1600);
                                host.windowed = true;
                            }
                        } else {
                            host.page = page;
                            host.windowed = false;
                            host.appended = false;
                        }
                    }
                    Err(error) => host.error = error,
                }
                let queued = host.queued.take();
                self.rebuild();
                self.observe_completion()?;
                if let Some((append, search, query, refresh_loaded)) = queued {
                    self.refresh_profile(profile, append, search, query, refresh_loaded)?;
                }
                if !self.hosts.iter().any(|host| host.loading)
                    && matches!(
                        self.notice.as_str(),
                        "" | "Refreshing native conversation metadata…"
                            | "Searching names and native recent messages…"
                    )
                {
                    self.notice = self
                        .hosts
                        .iter()
                        .position(|host| !host.error.is_empty())
                        .map(|failed| format!("{} unavailable", self.environments[failed].label))
                        .unwrap_or_default();
                }
            }
            Background::Opened {
                generation,
                connection,
            } => {
                if self
                    .active
                    .as_ref()
                    .is_none_or(|a| a.generation != generation)
                {
                    if let Ok((c, _)) = connection {
                        c.close();
                    }
                    return Ok(());
                }
                let (c, hello) = connection.map_err(|e| anyhow!(e))?;
                let events = c.events();
                let tx = self.tx.clone();
                let thread = self.active.as_ref().unwrap().thread.clone();
                let active = self.active.as_mut().unwrap();
                let transcript_cards = flag(&hello["features"], "transcriptCards");
                active.hello = hello;
                active.connection = Some(c.clone());
                active.status = "Synchronizing".into();
                thread::spawn(move || {
                    while let Ok(packet) = events.recv() {
                        if tx.send(Background::Packet { generation, packet }).is_err() {
                            break;
                        }
                    }
                    let _ = tx.send(Background::Disconnected { generation });
                });
                self.read_on(
                    c,
                    "watch",
                    json!({"threadId":thread,"transcriptCards":transcript_cards}),
                    ReadKind::Watch { navigation: 0 },
                    false,
                )?;
            }
            Background::Packet { generation, packet } => {
                if self
                    .active
                    .as_ref()
                    .is_some_and(|active| active.generation == generation)
                    && self.request_edit.is_some()
                {
                    self.flush_form()?;
                    self.save_question_draft()?;
                }
                let Some(a) = self.active.as_mut().filter(|a| a.generation == generation) else {
                    return Ok(());
                };
                let before = lifecycle_key(&a.projection);
                let profile = a.profile;
                match packet.event.as_str() {
                    "view" => {
                        a.projection.apply_snapshot(packet.data, &a.thread)?;
                    }
                    "delta" => {
                        if let Err(error) = a.projection.apply_delta(packet.data) {
                            a.status = "Resynchronizing".into();
                            self.error(error);
                            self.navigate(false)?;
                            return Ok(());
                        }
                    }
                    "status" => {
                        a.status = string(&packet.data, "state");
                        if packet.data.get("writesEnabled").is_some() {
                            a.hello["writesEnabled"] = packet.data["writesEnabled"].clone();
                        }
                        if let Some(features) = packet.data.get("features") {
                            a.hello["features"] = features.clone();
                        }
                    }
                    _ => {}
                }
                if packet.event != "status"
                    && let Some(s) = a.projection.snapshot()
                {
                    if flag(&s.metadata, "live") && !flag(&s.metadata, "historical") {
                        a.requests = array(&s.metadata, "requests").to_vec();
                        a.status = "Live".into();
                    } else {
                        a.status = string(&s.metadata, "state");
                    }
                    if let Some(edit) = &self.request_edit {
                        let id = string(&edit.request, "id");
                        let rev = string(&edit.request, "revision");
                        if !a
                            .requests
                            .iter()
                            .any(|r| string(r, "id") == id && string(r, "revision") == rev)
                        {
                            self.request_edit = None;
                            self.dialog = None;
                            self.notice =
                                "That request changed; open Requests to review the current offer."
                                    .into();
                        }
                    }
                }
                let after = lifecycle_key(&a.projection);
                let pin_changed = before
                    .as_ref()
                    .zip(after.as_ref())
                    .is_some_and(|(before, after)| before[3] != after[3]);
                if pin_changed {
                    let (search, query) = self.metadata_query(profile);
                    self.refresh_profile(profile, false, search, query, true)?;
                } else if after.is_some()
                    && after != before
                    && !self.server_search
                    && !self.hosts[profile].page.search
                {
                    self.refresh_profile(profile, false, false, String::new(), true)?;
                }
                self.observe_navigation();
                self.observe_completion()?;
                self.restore_reading_position_if_ready();
                self.observe_receipt();
            }
            Background::Disconnected { generation } => {
                if let Some(a) = self.active.as_mut().filter(|a| a.generation == generation) {
                    a.status = "Disconnected · use Reconnect".into();
                    a.hello["writesEnabled"] = json!(false);
                }
            }
            Background::Read {
                generation,
                serial,
                kind,
                result,
            } => {
                if generation != self.generation || serial != 0 && serial != self.serial {
                    return Ok(());
                }
                match result {
                    Ok(value) => self.read_result(kind, value)?,
                    Err(error) => {
                        self.notice = error;
                    }
                }
            }
            Background::ClipboardAccess {
                generation,
                draft_version,
                change_count,
                local,
            } => self.finish_clipboard_access(
                generation,
                draft_version,
                change_count,
                local,
                clipboard::read,
            )?,
            Background::StagedImage { source, result } => {
                self.staging_image = None;
                match result {
                    Ok(ImageStaging::Ready(generation))
                        if self.draft_key().as_ref() == Some(&source) =>
                    {
                        if let Err(error) = self.image_action("upload-image", &generation) {
                            self.notice = format!("Image staged · {error}");
                        }
                    }
                    Ok(ImageStaging::Ready(_)) => {
                        self.notice = "Image staged in its original conversation".into();
                    }
                    Ok(ImageStaging::Notice(notice))
                        if self.draft_key().as_ref() == Some(&source) =>
                    {
                        self.notice = notice.into();
                    }
                    Ok(ImageStaging::Notice(_)) => {}
                    Err(error) => self.error(error),
                }
            }
            Background::Mutation {
                context,
                id,
                op,
                fields,
                result,
            } => match result {
                Ok(value) => self.mutation_done(context, &id, op, &fields, value)?,
                Err(error) => {
                    if let Some(receipt) = &mut self.receipt
                        && receipt["id"] == id
                    {
                        receipt["phase"] = json!("Unconfirmed — review recovery");
                    }
                    self.error(error);
                }
            },
        }
        Ok(())
    }

    pub(super) fn read_on(
        &mut self,
        c: Connection,
        op: &str,
        fields: Value,
        kind: ReadKind,
        modal: bool,
    ) -> Result<()> {
        let op = op.to_owned();
        let tx = self.tx.clone();
        let generation = self.generation;
        if modal {
            self.cancel_modal_read();
        }
        let serial = if modal { self.serial } else { 0 };
        let id = wire::new_id();
        if modal {
            self.read_cancel = Some((c.clone(), id.clone()));
        }
        self.pool.submit(move || {
            let result = c.request(&op, fields, Some(&id)).map_err(|e| e.to_string());
            let _ = tx.send(Background::Read {
                generation,
                serial,
                kind,
                result,
            });
        })
    }
    pub(super) fn read(&mut self, op: &str, fields: Value, kind: ReadKind) -> Result<()> {
        let c = self
            .active
            .as_ref()
            .and_then(|a| a.connection.clone())
            .context("Connection is not ready")?;
        self.read_on(c, op, fields, kind, true)
    }
    pub(super) fn source_read(
        &mut self,
        profile: usize,
        op: &str,
        fields: Value,
        kind: ReadKind,
    ) -> Result<()> {
        self.cancel_modal_read();
        let serial = self.serial;
        let generation = self.generation;
        let op = op.to_owned();
        let tx = self.tx.clone();
        let c = Connection::start(self.environments[profile].clone())?;
        self.read_connection = Some(c.clone());
        self.pool.submit(move || {
            let result: Result<Value> = {
                let value = (|| {
                    c.hello()?;
                    c.request(&op, fields, None).map_err(Into::into)
                })();
                c.close();
                value
            };
            let _ = tx.send(Background::Read {
                generation,
                serial,
                kind,
                result: result.map_err(|e| e.to_string()),
            });
        })
    }
    pub(super) fn cancel_modal_read(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        if let Some((c, id)) = self.read_cancel.take() {
            c.cancel_read(&id);
        }
        if let Some(c) = self.read_connection.take() {
            c.close();
        }
    }
    pub(super) fn navigate(&mut self, earlier: bool) -> Result<()> {
        let a = self.active.as_ref().context("Open a conversation first")?;
        let c = a.connection.clone().context("Connection is not ready")?;
        self.navigation_serial = self.navigation_serial.wrapping_add(1);
        let token = self.navigation_serial;
        let (target, op, fields, kind) = if earlier {
            let cursor = a
                .projection
                .snapshot()
                .map(|s| s.metadata["historyCursor"].clone())
                .filter(|v| v.is_string())
                .context("No earlier page is available")?;
            (
                NavigationTarget::History,
                "history",
                json!({"cursor":cursor}),
                ReadKind::History { navigation: token },
            )
        } else {
            (
                NavigationTarget::Live { saw_sync: false },
                "watch",
                json!({"threadId":a.thread,"transcriptCards":flag(&a.hello["features"], "transcriptCards")}),
                ReadKind::Watch { navigation: token },
            )
        };
        // History/watch acknowledgements belong to navigation, independently of
        // temporary menus. Opening Commands must not cancel a live attachment.
        self.read_on(c, op, fields, kind, false)?;
        if let Some(active) = &mut self.active {
            active.status = "Synchronizing".into();
            active.navigation = Some(Navigation {
                token,
                target,
                base: active
                    .projection
                    .snapshot()
                    .map(|s| s.revision)
                    .unwrap_or(0),
                acknowledged: false,
            });
        }
        self.follow = !earlier;
        self.transcript_scroll = 0;
        Ok(())
    }
    pub(super) fn navigation_ack(&mut self, token: u64) -> bool {
        let Some(nav) = self
            .active
            .as_mut()
            .and_then(|active| active.navigation.as_mut())
            .filter(|nav| nav.token == token)
        else {
            return false;
        };
        nav.acknowledged = true;
        self.observe_navigation();
        if let Err(error) = self.observe_completion() {
            self.error(error);
        }
        self.restore_reading_position_if_ready();
        true
    }
    fn observe_navigation(&mut self) {
        let Some(active) = &mut self.active else {
            return;
        };
        let Some(nav) = &mut active.navigation else {
            return;
        };
        let Some(snapshot) = active.projection.snapshot() else {
            return;
        };
        if snapshot.revision > nav.base {
            let arrived = match &mut nav.target {
                NavigationTarget::Live { saw_sync } => {
                    *saw_sync |= snapshot.metadata["state"] == "synchronizing";
                    *saw_sync && snapshot.is_live()
                }
                NavigationTarget::History => flag(&snapshot.metadata, "historical"),
            };
            if nav.acknowledged && arrived {
                active.navigation = None;
            }
        }
    }

    fn host_status(&self) -> String {
        self.hosts
            .iter()
            .enumerate()
            .map(|(i, h)| {
                format!(
                    "{}: {}",
                    self.environments[i].label,
                    if h.loading {
                        "loading".into()
                    } else if !h.error.is_empty() {
                        format!("unavailable ({})", h.error)
                    } else {
                        format!(
                            "{}{}{}{}",
                            h.page.threads.len(),
                            if h.page.more { "+" } else { "" },
                            if h.windowed {
                                " (loaded window; Refresh starts at newest)"
                            } else {
                                ""
                            },
                            if h.projects_more {
                                " · project inventory incomplete"
                            } else {
                                ""
                            }
                        )
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
    fn modal(&self) -> Option<ui::Modal> {
        use std::hash::{Hash, Hasher};
        self.dialog.as_ref().map(|d| {
            let mut identity = std::collections::hash_map::DefaultHasher::new();
            self.generation.hash(&mut identity);
            if let Some(active) = &self.active {
                let env = &self.environments[active.profile];
                (
                    active.profile,
                    &env.id,
                    &env.environment_id,
                    &active.thread,
                    active.generation,
                )
                    .hash(&mut identity);
            }
            (&d.title, &d.description, &d.detail, &d.footer).hash(&mut identity);
            format!("{:?}", d.kind).hash(&mut identity);
            if let Some(edit) = &self.request_edit {
                (edit.index, edit.request.to_string()).hash(&mut identity);
            }
            for choice in &d.choices {
                (&choice.label, &choice.description, choice.checked).hash(&mut identity);
                // The detail already covers the full workspace patch. Hash only its binding here.
                if let Intent::Leaf(leaf::ReviewAction::Snapshot(source, _)) = &choice.intent {
                    format!("{source:?}").hash(&mut identity);
                } else {
                    format!("{:?}", choice.intent).hash(&mut identity);
                }
            }
            ui::Modal {
                title: d.title.clone(),
                description: d.description.clone(),
                items: d
                    .choices
                    .iter()
                    .map(|c| ui::ModalItem {
                        label: c.label.clone(),
                        description: c.description.clone(),
                        checked: c.checked,
                    })
                    .collect(),
                selected: d.selected,
                scroll: d.scroll,
                detail: d.detail.clone(),
                editor: matches!(
                    d.kind,
                    DialogKind::Text(_) | DialogKind::Palette | DialogKind::Switcher
                ),
                multiline: matches!(
                    d.kind,
                    DialogKind::Text(InputTarget::Question | InputTarget::LaunchMessage)
                ),
                footer: d.footer.clone(),
                question: matches!(d.kind, DialogKind::Question),
                action_stamp: identity.finish(),
            }
        })
    }
    fn view(&mut self) -> ui::View {
        let messages = self.transcript_messages();
        let metadata = self.metadata();
        let env = self.active.as_ref().map(|a| &self.environments[a.profile]);
        let title = match &self.active {
            None => "T3oxide".into(),
            Some(_) => metadata["title"]
                .as_str()
                .filter(|title| !title.is_empty())
                .or_else(|| {
                    self.active_summary()
                        .map(|row| row.title.as_str())
                        .filter(|title| !title.is_empty())
                })
                .unwrap_or("Conversation")
                .to_owned(),
        };
        let selected = self
            .browse
            .row_for_selection
            .get(self.selected)
            .copied()
            .unwrap_or(0);
        let requests = self.active.as_ref().map(|a| a.requests.len()).unwrap_or(0);
        let pending = self.state.recovery_count();
        let status = if let Some(a) = &self.active {
            [
                if a.status == "Live" { "" } else { &a.status },
                if self.delivery == "auto" {
                    ""
                } else {
                    &self.delivery
                },
            ]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
        } else {
            self.host_status()
        };
        let notice = if !self.draft_error.is_empty() {
            format!("Draft not saved: {}", self.draft_error)
        } else if let Some(receipt) = &self.receipt {
            format!("{} · {}", string(receipt, "phase"), self.notice)
        } else {
            self.notice.clone()
        };
        let inspector = vec![
            (
                "Environment".into(),
                env.map(|e| e.label.clone()).unwrap_or_default(),
            ),
            (
                "Thread".into(),
                self.active
                    .as_ref()
                    .map(|a| a.thread.clone())
                    .unwrap_or_default(),
            ),
            ("Workspace".into(), string(&metadata, "workspace")),
            ("Model".into(), string(&metadata, "model")),
            ("Run".into(), string(&metadata, "status")),
            ("Hosts".into(), self.host_status()),
        ];
        ui::View {
            title,
            loading: self.hosts.iter().any(|host| host.loading),
            lane: self.lane.clone(),
            rows: Arc::clone(&self.browse.rows),
            browse_incomplete: self
                .hosts
                .iter()
                .any(|host| host.windowed || host.page.more),
            environments: self
                .environments
                .iter()
                .zip(&self.hosts)
                .enumerate()
                .map(|(profile, (env, host))| ui::EnvironmentStatus {
                    label: env.label.clone(),
                    badge: self.environment_badge(profile),
                    online: host.error.is_empty() && !host.page.observed_at.is_empty(),
                })
                .collect(),
            selected,
            context: self.thread_context.clone(),
            messages,
            transcript_scroll: self.transcript_scroll,
            follow: self.follow,
            status,
            notice,
            inspector,
            requests,
            pending,
        }
    }
}

fn lifecycle_key(projection: &Projection) -> Option<Value> {
    let s = projection.snapshot().filter(|s| s.is_live())?;
    Some(json!([
        s.metadata["activeRunId"],
        s.metadata["status"],
        array(&s.metadata, "requests")
            .iter()
            .map(|r| json!([r["id"], r["revision"]]))
            .collect::<Vec<_>>(),
        s.metadata["navigationPinned"],
        s.metadata["pinnedAt"],
        s.metadata["pinOrderKey"],
        s.metadata["snoozedUntil"]
    ]))
}
