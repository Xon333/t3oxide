use std::{
    collections::HashMap,
    fmt, io,
    io::Read,
    os::{fd::AsFd, unix::process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const HOST: &str = "github.com";
const LIST_LIMIT: usize = 25;
const MERGED_DAYS: i64 = 7;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(4);
const PROCESS_POLL: Duration = Duration::from_millis(10);
const MAX_STDOUT: usize = 256 * 1024;
const MAX_STDERR: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueKind {
    ReviewRequested,
    AuthoredOpen,
    FailingCi,
    RecentlyMerged,
}

impl QueueKind {
    const ALL: [Self; 4] = [
        Self::ReviewRequested,
        Self::AuthoredOpen,
        Self::FailingCi,
        Self::RecentlyMerged,
    ];

    fn query(self, login: &str, merged_since: &str) -> String {
        match self {
            Self::ReviewRequested => format!("is:pr is:open review-requested:{login}"),
            Self::AuthoredOpen => format!("is:pr is:open author:{login}"),
            Self::FailingCi => format!("is:pr is:open author:{login} status:failure"),
            Self::RecentlyMerged => format!("is:pr author:{login} merged:>={merged_since}"),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueuePr {
    pub repository: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub ci: CiStatus,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CiStatus {
    Passed,
    Failed,
    Pending,
    NoChecks,
    #[default]
    Unknown,
}

impl CiStatus {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Passed => "CI passed",
            Self::Failed => "CI failed",
            Self::Pending => "CI pending",
            Self::NoChecks => "No CI checks",
            Self::Unknown => "CI status unknown",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueueSnapshot {
    pub total_count: u64,
    pub rows: Vec<QueuePr>,
    pub fetched_at: OffsetDateTime,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum QueueState {
    #[default]
    Idle,
    Live(QueueSnapshot),
    Unavailable {
        error: QueueError,
        cached: Option<QueueSnapshot>,
    },
}

impl QueueState {
    pub fn live_count(&self) -> Option<u64> {
        match self {
            Self::Live(snapshot) => Some(snapshot.total_count),
            _ => None,
        }
    }

    pub fn last_success(&self) -> Option<&QueueSnapshot> {
        match self {
            Self::Idle => None,
            Self::Live(snapshot) => Some(snapshot),
            Self::Unavailable { cached, .. } => cached.as_ref(),
        }
    }

    fn update(&mut self, result: Result<QueueSnapshot, QueueError>) {
        *self = match result {
            Ok(snapshot) => Self::Live(snapshot),
            Err(error) => {
                let cached = match std::mem::take(self) {
                    Self::Idle => None,
                    Self::Live(snapshot) => Some(snapshot),
                    Self::Unavailable { cached, .. } => cached,
                };
                Self::Unavailable { error, cached }
            }
        };
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueError {
    InvalidRepo,
    MissingGh,
    Authentication,
    Offline,
    TimedOut,
    OutputLimit,
    InvalidResponse,
    QueryFailed,
    WorkerFailed,
}

impl fmt::Display for QueueError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::InvalidRepo => "GitHub repository scope must use owner/name",
            Self::MissingGh => "GitHub CLI is unavailable",
            Self::Authentication => "GitHub CLI authentication is unavailable",
            Self::Offline => "GitHub is unreachable",
            Self::TimedOut => "GitHub query timed out",
            Self::OutputLimit => "GitHub response exceeded the size limit",
            Self::InvalidResponse => "GitHub returned an incomplete or invalid response",
            Self::QueryFailed => "GitHub query failed",
            Self::WorkerFailed => "GitHub queue worker failed",
        })
    }
}

impl std::error::Error for QueueError {}

#[derive(Debug)]
pub struct GithubQueue {
    repo: Option<String>,
    gh: PathBuf,
    timeout: Duration,
    account: Option<String>,
    states: [QueueState; QueueKind::ALL.len()],
    pending: Option<Receiver<Result<Refresh, QueueError>>>,
}

impl GithubQueue {
    pub fn new(repo: Option<&str>) -> Result<Self, QueueError> {
        if repo.is_some_and(|repo| !valid_repo(repo)) {
            return Err(QueueError::InvalidRepo);
        }
        Ok(Self {
            repo: repo.map(str::to_owned),
            gh: PathBuf::from("gh"),
            timeout: COMMAND_TIMEOUT,
            account: None,
            states: Default::default(),
            pending: None,
        })
    }

    pub fn state(&self, kind: QueueKind) -> &QueueState {
        &self.states[kind as usize]
    }

    pub fn is_refreshing(&self) -> bool {
        self.pending.is_some()
    }

    pub fn refresh(&mut self, wake: impl FnOnce() + Send + 'static) -> bool {
        if self.is_refreshing() {
            return false;
        }
        let gh = self.gh.clone();
        let repo = self.repo.clone();
        let timeout = self.timeout;
        let (sender, receiver) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("github-queue".into())
            .spawn(move || {
                let result = fetch(&gh, repo.as_deref(), timeout);
                if sender.send(result).is_ok() {
                    wake();
                }
            });
        if worker.is_err() {
            self.apply(Err(QueueError::WorkerFailed));
            return false;
        }
        self.pending = Some(receiver);
        true
    }

    pub fn poll(&mut self) -> bool {
        let Some(pending) = &self.pending else {
            return false;
        };
        let result = match pending.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(QueueError::WorkerFailed),
        };
        self.pending = None;
        self.apply(result);
        true
    }

    fn apply(&mut self, result: Result<Refresh, QueueError>) {
        match result {
            Ok(refresh) => {
                if self.account.as_deref() != Some(&refresh.account) {
                    self.states = Default::default();
                    self.account = Some(refresh.account);
                }
                for (state, result) in self.states.iter_mut().zip(refresh.results) {
                    state.update(result);
                }
            }
            Err(error) => {
                for state in &mut self.states {
                    state.update(Err(error));
                }
            }
        }
    }
}

#[derive(Debug)]
struct Refresh {
    account: String,
    results: [Result<QueueSnapshot, QueueError>; QueueKind::ALL.len()],
}

#[derive(Deserialize)]
struct User {
    login: String,
}

#[derive(Deserialize)]
struct SearchResponse {
    total_count: u64,
    incomplete_results: bool,
    items: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
    repository_url: String,
    number: u64,
    title: String,
}

pub(crate) fn valid_pr_url(url: &str) -> bool {
    url.strip_prefix("https://github.com/")
        .and_then(|path| path.rsplit_once("/pull/"))
        .is_some_and(|(repo, number)| {
            valid_repo(repo)
                && number.bytes().all(|b| b.is_ascii_digit())
                && number.parse::<u64>().is_ok_and(|n| n > 0)
        })
}

fn valid_repo(repo: &str) -> bool {
    repo.split_once('/').is_some_and(|(owner, name)| {
        valid_login(owner)
            && !matches!(name, "" | "." | "..")
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    })
}

fn valid_login(login: &str) -> bool {
    !login.is_empty()
        && login
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

fn fetch(gh: &Path, repo: Option<&str>, timeout: Duration) -> Result<Refresh, QueueError> {
    let User { login } = api(gh, "user", &["--jq", "{login}"], timeout)?;
    if !valid_login(&login) {
        return Err(QueueError::InvalidResponse);
    }
    let merged_since = (OffsetDateTime::now_utc() - time::Duration::days(MERGED_DAYS))
        .replace_nanosecond(0)
        .map_err(|_| QueueError::InvalidResponse)?
        .format(&Rfc3339)
        .map_err(|_| QueueError::InvalidResponse)?;
    let results = QueueKind::ALL.map(|kind| {
        let mut query = format!("q={}", kind.query(&login, &merged_since));
        if let Some(repo) = repo {
            query.push_str(" repo:");
            query.push_str(repo);
        }
        let mut snapshot = search(gh, &query, timeout)?;
        if kind == QueueKind::AuthoredOpen {
            update_ci(gh, &mut snapshot.rows, timeout);
        }
        Ok(snapshot)
    });
    Ok(Refresh {
        account: login,
        results,
    })
}

fn search(gh: &Path, query: &str, timeout: Duration) -> Result<QueueSnapshot, QueueError> {
    let page_size = format!("per_page={LIST_LIMIT}");
    let response: SearchResponse = api(
        gh,
        "search/issues",
        &[
            "-f",
            query,
            "-f",
            &page_size,
            "-f",
            "sort=updated",
            "-f",
            "order=desc",
            "--jq",
            "{total_count, incomplete_results, items: [.items[] | {repository_url, number, title}]}",
        ],
        timeout,
    )?;
    let expected_rows = response.total_count.min(LIST_LIMIT as u64);
    if response.incomplete_results || response.items.len() as u64 != expected_rows {
        return Err(QueueError::InvalidResponse);
    }
    let rows = response
        .items
        .into_iter()
        .map(|item| {
            let repository = item
                .repository_url
                .strip_prefix("https://api.github.com/repos/")
                .filter(|repo| valid_repo(repo))
                .ok_or(QueueError::InvalidResponse)?;
            let number = item.number;
            Ok(QueuePr {
                repository: repository.to_owned(),
                number,
                title: item.title.replace(char::is_control, ""),
                url: format!("https://{HOST}/{repository}/pull/{number}"),
                ci: CiStatus::Unknown,
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(QueueSnapshot {
        total_count: response.total_count,
        rows,
        fetched_at: OffsetDateTime::now_utc(),
    })
}

#[derive(Deserialize)]
struct CiResponse {
    data: HashMap<String, Option<CiRepository>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CiRepository {
    pull_request: Option<CiPullRequest>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CiPullRequest {
    head_ref_oid: String,
    commits: CiCommits,
}

#[derive(Deserialize)]
struct CiCommits {
    nodes: Vec<CiCommitNode>,
}

#[derive(Deserialize)]
struct CiCommitNode {
    commit: CiCommit,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CiCommit {
    oid: String,
    status_check_rollup: Option<CiRollup>,
}

#[derive(Deserialize)]
struct CiRollup {
    state: String,
}

impl CiPullRequest {
    fn status(&self) -> CiStatus {
        let Some(node) = self.commits.nodes.last() else {
            return CiStatus::Unknown;
        };
        if node.commit.oid != self.head_ref_oid {
            return CiStatus::Unknown;
        }
        match node
            .commit
            .status_check_rollup
            .as_ref()
            .map(|rollup| rollup.state.as_str())
        {
            Some("SUCCESS") => CiStatus::Passed,
            Some("FAILURE" | "ERROR") => CiStatus::Failed,
            Some("PENDING" | "EXPECTED") => CiStatus::Pending,
            Some(_) => CiStatus::Unknown,
            None => CiStatus::NoChecks,
        }
    }
}

fn update_ci(gh: &Path, rows: &mut [QueuePr], timeout: Duration) {
    use std::fmt::Write as _;

    if rows.is_empty() {
        return;
    }
    let mut query = String::from("query={");
    for (index, row) in rows.iter().enumerate() {
        let (owner, name) = row
            .repository
            .split_once('/')
            .expect("validated repository");
        let number = row.number;
        write!(
            query,
            r#"p{index}: repository(owner:"{owner}", name:"{name}") {{
                pullRequest(number:{number}) {{
                    headRefOid commits(last:1) {{ nodes {{ commit {{ oid statusCheckRollup {{ state }} }} }} }}
                }}
            }}"#,
        )
        .expect("writing to a String succeeds");
    }
    query.push('}');
    if let Ok(CiResponse { data }) = api(gh, "graphql", &["-f", &query], timeout) {
        for (index, row) in rows.iter_mut().enumerate() {
            if let Some(pr) = data
                .get(&format!("p{index}"))
                .and_then(Option::as_ref)
                .and_then(|repo| repo.pull_request.as_ref())
            {
                row.ci = pr.status();
            }
        }
    }
}

fn api<T: serde::de::DeserializeOwned>(
    gh: &Path,
    endpoint: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<T, QueueError> {
    let method = if endpoint == "graphql" { "POST" } else { "GET" };
    let child = Command::new(gh)
        .args(["api", "--hostname", HOST, "--method", method, endpoint])
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_DEBUG")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                QueueError::MissingGh
            } else {
                QueueError::QueryFailed
            }
        })?;
    let (status, stdout, stderr) = command_output(child, timeout)?;
    if !status.success() {
        return Err(command_error(status, &stderr));
    }
    serde_json::from_slice(&stdout).map_err(|_| QueueError::InvalidResponse)
}

fn command_output(
    mut child: Child,
    timeout: Duration,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), QueueError> {
    let start = Instant::now();
    let (mut output, mut diagnostics) = (Vec::new(), Vec::new());
    let mut stdout = child.stdout.take().expect("gh stdout is piped");
    let mut stderr = child.stderr.take().expect("gh stderr is piped");
    let exit = (|| {
        nonblocking(&stdout)?;
        nonblocking(&stderr)?;
        loop {
            let remaining = timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Err(QueueError::TimedOut);
            }
            drain(&mut stdout, &mut output, MAX_STDOUT)?;
            drain(&mut stderr, &mut diagnostics, MAX_STDERR)?;
            if let Some(status) = child.try_wait().map_err(|_| QueueError::QueryFailed)? {
                return Ok(status);
            }
            thread::sleep(PROCESS_POLL.min(remaining));
        }
    })();
    let status = match exit {
        Ok(status) => status,
        Err(error) => {
            unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
            let _ = child.wait();
            return Err(error);
        }
    };
    drain(&mut stdout, &mut output, MAX_STDOUT)?;
    drain(&mut stderr, &mut diagnostics, MAX_STDERR)?;
    Ok((status, output, diagnostics))
}

fn nonblocking(pipe: &impl AsFd) -> Result<(), QueueError> {
    use std::os::fd::AsRawFd;
    let fd = pipe.as_fd().as_raw_fd();
    if unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) } == -1 {
        return Err(QueueError::QueryFailed);
    }
    Ok(())
}

fn drain(pipe: &mut impl Read, buffer: &mut Vec<u8>, limit: usize) -> Result<(), QueueError> {
    let remaining = limit + 1 - buffer.len();
    match pipe.take(remaining as u64).read_to_end(buffer) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
        Err(_) => return Err(QueueError::QueryFailed),
    }
    if buffer.len() > limit {
        return Err(QueueError::OutputLimit);
    }
    Ok(())
}

fn command_error(status: ExitStatus, stderr: &[u8]) -> QueueError {
    let detail = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    if status.code() == Some(4)
        || ["gh auth login", "gh_token", "http 401", "bad credentials"]
            .iter()
            .any(|marker| detail.contains(marker))
    {
        QueueError::Authentication
    } else if [
        "error connecting",
        "no such host",
        "network is unreachable",
        "connection refused",
        "no route to host",
        "i/o timeout",
        "temporary failure in name resolution",
    ]
    .iter()
    .any(|marker| detail.contains(marker))
    {
        QueueError::Offline
    } else {
        QueueError::QueryFailed
    }
}

#[cfg(test)]
#[path = "github_queue_tests.rs"]
mod tests;
