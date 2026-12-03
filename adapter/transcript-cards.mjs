import { outputText } from './tool-output.mjs';

// Display fields from the authenticated T3 turn item. Never serialize an
// entire tool envelope, request answer, or provider record into the transcript.
const T3_TOOLS = new Map([
  ['delegate_task', ['delegate', 'Delegate task']],
  ['task_status', ['delegate', 'Delegated task status']],
  ['task_cancel', ['delegate', 'Cancel delegated task']],
  ['pull_request_create', ['pr', 'Create pull request']],
  ['pull_request_list', ['pr', 'List pull requests']],
  ['pull_request_merge', ['pr', 'Merge pull request']],
  ['pull_request_read', ['pr', 'Read pull request']],
  ['pull_request_respond', ['pr', 'Reply on pull request']],
  ['pull_request_review', ['pr', 'Review pull request']],
  ['pull_request_update', ['pr', 'Update pull request']],
  ['link_pull_request', ['pr', 'Link pull request']],
  ['link_pull_requests', ['pr', 'Link pull requests']],
  ['unlink_pull_request', ['pr', 'Unlink pull request']],
  ['unlink_pull_requests', ['pr', 'Unlink pull requests']],
  ['list_thread_pull_requests', ['pr', 'Linked pull requests']],
  ['watch_pull_request', ['pr', 'Watch pull request']],
  ['unwatch_pull_request', ['pr', 'Stop watching pull request']],
  ['request_secret', ['request', 'Secret request']],
  ['t3_environment_link', ['request', 'Environment link request']],
  ['t3_environment_links', ['tool', 'Linked environments']],
  ['t3_thread_configure', ['tool', 'Thread settings']],
  ['t3_thread_handoff', ['rollover', 'Thread handoff']],
]);

const TOOL_FIELDS = ['file_path', 'filePath', 'path', 'command', 'pattern', 'query', 'url',
  'urls', 'repository', 'repo_full_name', 'number', 'pr_number', 'skill', 'name', 'title',
  'prompt', 'task', 'summary'];
const PRIVATE_TOOLS = new Set(['request_secret', 't3_environment_link', 't3_environment_links',
  't3_thread_configure']);
const STATUSES = new Set(['idle', 'pending', 'running', 'waiting', 'completed', 'failed',
  'cancelled', 'interrupted', 'saved', 'declined', 'linked', 'updated', 'unknown']);
const string = value => typeof value === 'string' ? value : '';
const list = value => Array.isArray(value) ? value : [];
const lines = (...parts) => parts.filter(Boolean).join('\n');

function t3ToolName(value) {
  const name = string(value);
  const namespace = /^(?:mcp__)?(?:t3[-_]code(?:[-_]direct)?|t3code)(?:__|[.:/])(.+)$/u.exec(name);
  if (namespace) return namespace[1];
  if (name.startsWith('mcp__codex_apps__t3code_')) return name.slice('mcp__codex_apps__t3code_'.length);
  // OpenCode 2 uses this per-thread MCP prefix.
  if (/^t3-code-thread_[\w-]+$/u.test(name)) {
    return [...T3_TOOLS.keys()].find(tool => name.endsWith('_' + tool));
  }
  return T3_TOOLS.has(name) ? name : undefined;
}

function safeUrl(value) {
  if (typeof value !== 'string') return '';
  // PR links and tool URLs can carry credentials or signed parameters.
  return /^(https?:\/\/[^/\s?#@]+(?:\/[^\s?#]*)?)(?:[?#]|$)/u.exec(value)?.[1] ?? '';
}

export function transcriptToolInput(item) {
  const name = t3ToolName(item.toolName);
  if (PRIVATE_TOOLS.has(name)) return '';
  const input = item.input;
  if (typeof input === 'string') return input;
  if (input === null || typeof input !== 'object' || Array.isArray(input)) return '';
  const fields = TOOL_FIELDS.map(key => {
    const value = input[key];
    if (key === 'url') return safeUrl(value);
    if (key === 'urls') return list(value).map(safeUrl).filter(Boolean).join('\n');
    return Number.isSafeInteger(value) ? String(value) : string(value);
  });
  const model = name === 'delegate_task' ? string(input.target?.model) : '';
  const body = T3_TOOLS.get(name)?.[0] === 'pr' ? string(input.body) : '';
  const continuation = name === 't3_thread_handoff' ? string(input.continuationPrompt) : '';
  const compactSummary = input.truncated === true ? string(input.summary) : '';
  if (compactSummary) return compactSummary;
  return lines(...fields, model, body, continuation);
}

export const privateToolReceipt = item => item.type === 'dynamic_tool' && PRIVATE_TOOLS.has(t3ToolName(item.toolName));

function prUrls(item) {
  const values = [item.input?.url, item.output?.url, ...list(item.input?.urls).slice(0, 32)];
  const urls = values.map(safeUrl).filter(url => url.length <= 2048 &&
    /^https:\/\/github\.com\/[\w-]+\/[\w.-]+\/pull\/[1-9]\d*$/u.test(url));
  return [...new Set(urls)].slice(0, 8);
}

function dynamicTool(item) {
  const name = t3ToolName(item.toolName);
  const readsDiff = name === 'pull_request_read' && list(item.input?.include).includes('diff');
  const known = readsDiff || ['mcp__github__get_pr_diff','mcp__codex_apps__github_get_pr_diff'].includes(item.toolName)
    ? ['diff', 'Read pull request diff'] : T3_TOOLS.get(name) ??
      (item.toolName === 'mcp__github__fetch_pr' ? ['pr', 'Read pull request'] : undefined);
  const [kind, title] = known ?? ['tool', string(item.toolName) || 'Tool'];
  if (privateToolReceipt(item)) return {kind, title, private:true};
  const input = transcriptToolInput(item);
  // Current T3 also sends compact receipt fields in place of output bodies.
  const output = item.output;
  const readBudget = {nodes:4096, depth:0, truncated:false};
  const text = outputText(output, readBudget, false);
  const outcome = kind !== 'tool' ? string(output?.summary) || string(output?.title) : '';
  const receipt = lines(output?.isError === true && 'Tool reported an error', outcome,
    string(output?.taskId) && 'Task: ' + output.taskId,
    string(output?.threadId ?? output?.thread?.threadId) &&
      'Thread: ' + (output.threadId ?? output.thread.threadId),
    output?.status === 'rolled_back' && 'Rolled back',
    Number.isSafeInteger(output?.linkedCount) && 'Linked: ' + output.linkedCount,
    Number.isSafeInteger(output?.unlinkedCount) && 'Unlinked: ' + output.unlinkedCount,
    (kind === 'pr' || kind === 'diff') && safeUrl(output?.url),
    kind === 'diff' && string(output?.diff?.patch));
  const excerpt = kind === 'tool' ? input || text : outcome || receipt || text || input;
  return {kind, title, body:lines(input, text, receipt), excerpt,
    prUrls: (kind === 'pr' || kind === 'diff') ? prUrls(item) : undefined,
    titleOverride: name === 'delegate_task'
      ? [string(item.input?.title) || string(item.title) || title, string(item.input?.target?.model)].filter(Boolean).join(' · ')
      : '',
    limited:readBudget.truncated || (input === '' && item.input != null) ||
      item.input?.truncated === true || item.outputOmitted === true};
}

function questionText(question) {
  return lines(string(question?.header), string(question?.question),
    list(question?.options).map(option => lines(string(option?.label), string(option?.description), string(option?.preview))).join('\n'));
}

export const multiFileChange = item => item.type === 'file_change' && list(item.changes).length > 1;
export const WORKSPACE_REVIEW_HINT = 'Multiple files changed. Open Changes and pull requests for workspace review.';

function fileChanges(item) {
  const details = list(item.changes).map(change => [
    string(change?.operation), string(change?.oldPath), string(change?.path),
  ].filter(Boolean).join(' ')).join('\n');
  const counts = Number.isSafeInteger(item.additions) || Number.isSafeInteger(item.deletions)
    ? '+' + (item.additions ?? 0) + ' −' + (item.deletions ?? 0) : '';
  return lines(string(item.fileName), multiFileChange(item) && WORKSPACE_REVIEW_HINT,
    details, counts, string(item.diffStr));
}

function describe(item, subagent) {
  switch (item.type) {
    case 'dynamic_tool': return dynamicTool(item);
    case 'command_execution': return {kind:'tool', title:'Command',
      body:lines(string(item.input) || string(item.command), string(item.output),
        Number.isSafeInteger(item.exitCode) && 'Exit code: ' + item.exitCode),
      excerpt:string(item.input) || string(item.command), limited:item.outputOmitted === true};
    case 'file_search': return {kind:'tool', title:'File search', excerpt:string(item.pattern),
      body:lines(string(item.pattern), list(item.results).map(result =>
        lines([string(result?.fileName), result?.line, result?.column].filter(Boolean).join(':'), string(result?.preview))).join('\n'))};
    case 'web_search': return {kind:'tool', title:'Web search', excerpt:list(item.patterns).map(string).join(', '),
      body:lines(list(item.patterns).map(string).join('\n'), list(item.results).map(result =>
        lines(string(result?.title), safeUrl(result?.url), string(result?.snippet))).join('\n'))};
    case 'todo_list': return {kind:'tool', title:'Tasks',
      body:lines(string(item.explanation), list(item.steps).map(step =>
        [string(step?.status), string(step?.text)].filter(Boolean).join(' ')).join('\n'))};
    case 'subagent': return {kind:'delegate', title:'Subagent',
      body:lines(string(item.prompt), string(item.progress), string(item.result)),
      excerpt:string(item.progress) || string(item.result) || string(item.prompt),
      titleOverride:[string(item.title) || string(subagent?.title) || 'Subagent',
        string(subagent?.modelSelection?.model) || string(subagent?.model)].filter(Boolean).join(' · '),
      limited:item.promptOmitted === true || item.resultOmitted === true};
    case 'approval_request': return {kind:'request', title:'Approval request', requestId:item.requestId,
      body:lines(string(item.prompt) || string(item.title), string(item.reason),
        list(item.options).map(option => lines(string(option?.label), string(option?.warning))).join('\n'))};
    case 'user_input_request': return {kind:'request', title:'Input request', requestId:item.requestId,
      body:lines(string(item.prompt), list(item.questions).map(questionText).filter(Boolean).join('\n\n')) || string(item.title)};
    case 'secret_request': return {kind:'request', title:'Secret request', status:item.secretStatus, private:true};
    case 'link_request': return {kind:'request', title:'Environment link request', status:item.linkStatus, private:true};
    case 'handoff': return {kind:'rollover', title:'Context handoff',
      body:lines(string(item.summary), string(item.toModel), string(item.strategy))};
    case 'compaction': return {kind:'rollover', title:'Context compaction', body:string(item.summary)};
    case 'file_change': return {kind:'diff', title:'File change', body:fileChanges(item),
      excerpt:multiFileChange(item) ? WORKSPACE_REVIEW_HINT : string(item.fileName)};
    case 'checkpoint': return {kind:'diff', title:'Checkpoint',
      body:list(item.files).map(file => [
        string(file?.kind), string(file?.path),
        Number.isSafeInteger(file?.additions) && '+' + file.additions,
        Number.isSafeInteger(file?.deletions) && '−' + file.deletions,
      ].filter(Boolean).join(' ')).join('\n'),
      limited:item.filesOmitted === true || (item.filesTotal?.count ?? 0) > list(item.files).length};
    default: return null;
  }
}

export function transcriptCard(item, subagent) {
  const card = describe(item, subagent);
  if (!card) return null;
  const status = card.status ?? item.status;
  return {...card, title:card.titleOverride ||
    (!card.private && card.kind !== 'request' && string(item.title)) || card.title,
    badge:STATUSES.has(status) ? status : ''};
}
