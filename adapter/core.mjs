// Narrow T3 control/view adaptation. Upstream provenance and MIT notice: ../NOTICE.
import { createHash } from 'node:crypto';
import { multiFileChange, transcriptCard } from './transcript-cards.mjs';

// Native status is execution evidence; a retained run/provider identity alone is not.
const EXECUTING = new Set(['preparing','starting','running']);
const LIVE = new Set([...EXECUTING,'waiting']);
const ACTIVE = new Set([...LIVE,'queued']);
const KNOWN = new Set([...ACTIVE,'idle','completed','failed','cancelled','interrupted','rolled_back']);

export const isActiveRunStatus = status => ACTIVE.has(status);
export const isLiveRunStatus = status => LIVE.has(status);

// Native commands/monitors may be persistent servers. Only an explicit wait
// or a native subagent/background task holds the owner's completion.
function backgroundHolds(tasks) {
  return Array.isArray(tasks) && tasks.some(task => task?.awaited === true ||
    ['subagent','background_task'].includes(task?.kind));
}

// The bounded projection carries native provider rosters and active work rows.
// Apply the native settled-run gate; persistent commands alone never hold it.
function projectionBackgroundHolds(p) {
  const last = p.runs.at(-1);
  const watched = (p.thread.pullRequests ?? []).some(link => link.watch !== undefined && link.source !== 'stack-dismissed');
  if (!last) return watched;
  if (!['completed','interrupted','cancelled','waiting'].includes(last.status)) return false;
  const providers = (p.providerThreads ?? []).filter(thread =>
    p.thread.activeProviderThreadId == null || thread.id === p.thread.activeProviderThreadId);
  if (providers.some(thread => backgroundHolds(thread.pendingBackgroundTasks))) return true;
  if (watched) return true;
  const rolledBack = new Set(p.runs.filter(run => run.status === 'rolled_back').map(run => run.id));
  return (p.turnItems ?? []).some(item => ['pending','running','waiting'].includes(item.status) &&
    !rolledBack.has(item.runId) && (item.type === 'subagent' ||
      item.type === 'dynamic_tool' && item.input?.persistent !== true));
}

export function shellRuntime(t, childRequest = false) {
  const nativeStatus = t.activityRunStatus ?? t.status ?? 'unknown';
  const failed = t.status === 'failed' || nativeStatus === 'failed';
  const backgroundHolding = !failed && backgroundHolds(t.pendingBackgroundTasks);
  const request = t.pendingRuntimeRequest;
  const requestAttention = Boolean(request && request.kind !== 'auth_refresh' &&
    (request.kind !== 'user_input' || request.blocking !== false || backgroundHolding || !EXECUTING.has(nativeStatus)));
  const settledRun = t.latestRunId && !ACTIVE.has(t.status) && t.activeRunId !== t.latestRunId;
  const pendingReview = t.interactionMode === 'plan' && t.hasActionableProposedPlan === true && Boolean(settledRun);
  const attention = failed || requestAttention || childRequest || pendingReview;
  const identity = Boolean(t.activeRunId || t.latestRunId || t.activeProviderThreadId);
  const workingKnown = backgroundHolding || KNOWN.has(nativeStatus) && (!ACTIVE.has(nativeStatus) || identity);
  const working = !attention && workingKnown && (backgroundHolding || ACTIVE.has(nativeStatus));
  return {working, workingKnown, attention, backgroundHolding, pendingReview,
    status:failed ? 'failed' : backgroundHolding ? 'waiting' : ACTIVE.has(nativeStatus) && !identity ? 'unreported' : nativeStatus};
}

export function childRunLive(t) {
  return isLiveRunStatus(t.activityRunStatus === undefined ? t.status : t.activityRunStatus);
}

// Mirror T3's snooze wake rules using the authoritative shell fields.
export function effectiveSnoozeUntil(t, childRequest, now) {
  const wake = Date.parse(t.snoozedUntil);
  if (!(wake > now)) return '';
  const request = t.pendingRuntimeRequest;
  if (childRequest || t.pendingGuestMessageCount > 0) return '';
  if (request && (request.kind !== 'user_input' ||
      !(Date.parse(request.createdAt) <= Date.parse(t.snoozedAt)))) return '';
  const status = t.activityRunStatus ?? t.status;
  const failedAt = t.status === 'failed' ? t.latestRunCompletedAt : t.updatedAt;
  if (['error','failed'].includes(status) &&
      (t.snoozedAt == null || Date.parse(failedAt) > Date.parse(t.snoozedAt))) return '';
  return t.snoozedUntil;
}
// T3-owned navigation intent is independent of native shelf disposition.
export const NAVIGATION_PIN_TAG = 't3oxide:navigation-pin';
export const navigationPinned = t => Array.isArray(t.tags) && t.tags.includes(NAVIGATION_PIN_TAG);

export const SOURCE = '0e7346ccd9427c06161e222319e718e6bd70887f';
export const LIMIT = Object.freeze({ frame: 384 * 1024, input: 96 * 1024,
  upstream: 16 * 1024 * 1024, shell: 32 * 1024 * 1024, text: 24 * 1024, view: 144 * 1024,
  items: 80, latestItems: 24, latestView: 48 * 1024, threads: 200, prompt: 64 * 1024 });
export class Fault extends Error {
  constructor(code, message, uncertain = false) { super(message); this.code = code; this.uncertain = uncertain; }
}
export function requireThat(ok, message, code = 'invalid_request') {
  if (!ok) throw new Fault(code, message);
}
export function identifier(value, name = 'id') {
  // Native T3 item/run identities embed escaped thread and request identities.
  // Real delegated-thread responses exceed 256 bytes; keep them intact.
  requireThat(typeof value === 'string' && value.length > 0 && Buffer.byteLength(value) <= 4096 && !/[\x00-\x1f]/u.test(value), `Invalid ${name}.`);
  return value;
}
export function text(value, max = LIMIT.prompt) {
  requireThat(typeof value === 'string' && Buffer.byteLength(value) <= max, 'Text exceeds the supported byte limit.');
  return value;
}
export function clip(value, bytes = LIMIT.text) {
  const raw = Buffer.from(typeof value === 'string' ? value : '', 'utf8');
  if (raw.length <= bytes) return { text: raw.toString(), truncated: false };
  let end = bytes;
  while (end > 0 && (raw[end] & 0xc0) === 0x80) end--;
  return { text: raw.subarray(0, end).toString(), truncated: true };
}
export function stable(value) {
  if (Array.isArray(value)) return value.map(stable);
  if (value && typeof value === 'object') return Object.fromEntries(Object.keys(value).sort().map(k => [k, stable(value[k])]));
  return value;
}
export function hash(value) { return createHash('sha256').update(JSON.stringify(stable(value))).digest('hex'); }
export function validateDescriptor(d, expected) {
  requireThat(d && d.environmentId === expected, 'The endpoint is not the configured T3 environment.', 'identity_mismatch');
  requireThat(d.orchestrationProtocolVersion === 2, 'This adapter requires T3 orchestration protocol 2. Update the host adapter, not the native client.', 'incompatible');
  requireThat(typeof d.serverVersion === 'string', 'Missing T3 server version.', 'incompatible');
  return d;
}
export function targetThread(snapshot, expected) {
  const p = snapshot?.projection;
  requireThat(p?.thread?.id === expected && Array.isArray(p.visibleTurnItems) && Array.isArray(p.runtimeRequests) && Array.isArray(p.runs), 'Unsupported bounded T3 snapshot.', 'incompatible');
  return p;
}
const READABLE = new Set(['user_message', 'assistant_message', 'proposed_plan', 'system_notice', 'notification', 'error']);
export function messageRow(row, subagents) {
  const item = row?.item;
  if (!item) return null;
  const sourceThreadId = row.sourceThreadId ?? item.threadId;
  const subagent = item.type === 'subagent' ? subagents?.get(item.subagentId) : undefined;
  const card = transcriptCard(item, subagent?.threadId === sourceThreadId ? subagent : undefined);
  if (!card && !READABLE.has(item.type) && item.type !== 'run_interrupt_result') return null;
  const source = identifier(sourceThreadId, 'source thread');
  const id = identifier(row.sourceItemId ?? item.id, 'source item');
  const body = card ? card.body ?? '' :
    item.text ?? item.markdown ?? item.message ?? item.summary ?? item.failure?.message ?? '';
  const runId = optionalIdentifier(item.runId, 'run id');
  const requestId = card && optionalIdentifier(card.requestId, 'request id');
  const displayed = clip(body);
  const title = card && clip(card.title, 256);
  const summary = card && clip((card.excerpt ?? body).split(/\r?\n/, 1)[0], 768);
  const recordedAt = item.createdAt ?? item.startedAt ?? item.updatedAt;
  return { key: `${source}/${id}`, sourceThreadId: source, itemId: id,
    ...(runId ? { runId } : {}),
    ...(typeof recordedAt === 'string' && recordedAt.length <= 64 ? { recordedAt } : {}),
    messageId: item.messageId ?? null, kind: item.type,
    position: Number.isSafeInteger(row.position) && row.position >= 0 ? row.position : 0,
    ...(typeof item.updatedAt === 'string' && item.updatedAt.length <= 128 &&
      ((item.type === 'proposed_plan' && item.streaming === false && item.status === 'completed') ||
       (card?.kind === 'diff' && item.status === 'completed' && item.type !== 'checkpoint' && !multiFileChange(item)))
      ? {reviewRevision:item.updatedAt} : {}),
    ...displayed, truncated: displayed.truncated || Boolean(card?.limited),
    ...(card ? {card: {kind:card.kind, title:title.text, badge:card.badge, summary:summary.text,
      ...(card.prUrls?.length ? {prUrls:card.prUrls} : {}),
      ...(requestId ? {requestId} : {})}} : {}),
    streaming: item.streaming === true,
    attachmentCount: Array.isArray(item.attachments) ? item.attachments.length : 0 };
}
function optionalIdentifier(value, name) {
  if (value != null) { try { return identifier(value, name); } catch {} }
  return undefined;
}
function encodedRow(row, encodings) {
  if (!encodings) return JSON.stringify(row);
  if (!encodings.has(row)) encodings.set(row, JSON.stringify(row));
  return encodings.get(row);
}
function fitRow(row, encodings) {
  while (Buffer.byteLength(encodedRow(row, encodings)) + 3 > LIMIT.view) {
    requireThat(row.text.length > 0, 'Message metadata exceeds the view budget.', 'too_large');
    row = { ...row, ...clip(row.text, Math.floor(Buffer.byteLength(row.text) / 2)), truncated: true };
  }
  return row;
}
const latestBudget = Object.freeze({ items: LIMIT.latestItems, view: LIMIT.latestView });
export const HISTORY_BUDGET = Object.freeze({ items: LIMIT.items, view: LIMIT.view });
function projectedPage(rows, budget, subagents, includeCards = true) {
  let omitted = false;
  const result = []; let bytes = 2;
  for (let i = rows.length - 1; i >= 0; i--) {
    if (!includeCards && !READABLE.has(rows[i]?.item?.type)) continue;
    const candidate = messageRow(rows[i], subagents);
    if (!candidate) continue;
    if (result.length >= budget.items) { omitted = true; break; }
    const row = fitRow(candidate);
    const cost = Buffer.byteLength(JSON.stringify(row)) + 1;
    // The page target must not shorten a single row beyond its existing cap:
    // there is no continuation cursor for the remainder of a message.
    if (result.length && bytes + cost > budget.view) { omitted = true; break; }
    result.unshift(row); bytes += cost;
  }
  return {items:result, omitted, bytes:bytes - Number(result.length > 0)};
}
export function boundedRows(rows, budget = latestBudget) {
  return projectedPage(rows, budget).items;
}
// Adapted from pinned upstream threadHistoryPaging.ts encodeThreadHistoryCursor.
// Only this host compatibility boundary constructs anchors; clients treat them
// as opaque. Identity is authoritative (page positions are renumbered upstream).
export function historyAnchor(row, sequence) {
  requireThat(Number.isSafeInteger(sequence) && sequence >= 0, 'Missing history sequence.', 'incompatible');
  return Buffer.from(JSON.stringify({ v: 1, seq: sequence, st: row.sourceThreadId,
    si: row.itemId, p: row.position ?? 0 })).toString('base64url');
}
export function trimView(v, encodings) {
  const budget = v.historical ? HISTORY_BUDGET : latestBudget;
  let bytes = 2; const kept = [];
  for (const candidate of [...v.items].reverse()) {
    const row = fitRow(candidate, encodings);
    const cost = Buffer.byteLength(encodedRow(row, encodings)) + 1;
    if (kept.length >= budget.items || kept.length && bytes + cost > budget.view) break;
    kept.unshift(row); bytes += cost;
  }
  if (kept.length < v.items.length) {
    v.limited = true; v.hasMore = true;
    v.historyCursor = historyAnchor(kept[0], v.sequence);
  }
  if (bytes > budget.view) v.limited = true;
  v.items = kept; return v;
}
export function pageRows(rows, sequence, cursor, hasMore, budget = latestBudget, subagents, includeCards = true) {
  const {items, omitted:trimmed, bytes} = projectedPage(rows, budget, subagents, includeCards);
  // The native page can end in more tool calls than the whole client budget.
  // Carry one preceding receipt as context, outside the paged row identities.
  let precedingTurn;
  if (trimmed && includeCards && items.every(row => row.card?.kind === 'tool')) {
    const source = items[0].sourceThreadId;
    for (let i = rows.length - 1; i >= 0; i--) {
      const row = rows[i], item = row.item;
      if ((row.sourceThreadId ?? item?.threadId) !== source) break;
      if (!item || ['command_execution','file_search','web_search','todo_list'].includes(item.type)) continue;
      const label = {assistant_message:'Earlier agent message', compaction:'Earlier compaction',
        handoff:'Earlier handoff', run_interrupt_result:'Earlier receipt'}[item.type];
      const projected = messageRow(row, subagents);
      if (projected?.card?.kind === 'tool') continue;
      if (!projected) continue;
      const heading = label ?? (projected.card?.kind === 'pr' ? 'Earlier pull request' : '');
      if (heading && projected.text && !projected.streaming) {
        const excerpt = clip(projected.text, 768);
        precedingTurn = {label:heading, key:projected.key, sourceThreadId:source, text:excerpt.text,
          truncated:excerpt.truncated || projected.truncated};
      }
      break;
    }
  }
  return { items, ...(precedingTurn ? {precedingTurn} : {}), historyCursor: trimmed ? historyAnchor(items[0], sequence) : cursor ?? null,
    hasMore: trimmed || hasMore === true,
    limited: trimmed || bytes > budget.view };
}
const DECISIONS = new Set(['accept', 'acceptForSession', 'acceptAlways', 'decline', 'cancel']);
export function requests(p) {
  const candidates = new Map([...(p.turnItems ?? []), ...p.visibleTurnItems.map(r => r.item)]
    .filter(i => i?.requestId).map(i => [i.requestId, i]));
  const thread = p.thread;
  const hidden = thread?.archivedAt || thread?.deletedAt || thread?.settledOverride === 'settled' ||
    (thread && effectiveSnoozeUntil(thread, false, Date.now()));
  const nested = thread?.lineage?.relationshipToParent === 'subagent' || thread?.lineage?.sideChat || thread?.delegatedFrom;
  // Share the previous eight-offer byte budget across the page. A single large
  // question can use spare capacity without growing the transport frame.
  const pending = p.runtimeRequests.filter(r => r.status === 'pending').slice(0, 8);
  const reservedPerOffer = 12 * 1024;
  let formBudget = 8 * reservedPerOffer;
  return pending.map((r, index) => {
    const item = candidates.get(r.id);
    const complete = { request: r, item: item ?? null };
    const questions = item?.questions ?? [];
    const firstQuestion = Array.isArray(questions)
      ? questions.find(q => typeof q?.question === 'string' && q.question.trim())?.question : undefined;
    const body = item?.prompt ?? firstQuestion ?? item?.title ?? '';
    const short = clip(body, 12 * 1024);
    const standardApproval = ['command', 'file-read', 'file-change'].includes(item?.requestKind);
    const options = item?.options ?? (standardApproval ? [{ decision: 'accept', label: 'Approve once' }, { decision: 'decline', label: 'Decline' }] : []);
    const supported = ['live', 'message'].includes(r.responseCapability?.type) && item &&
      ['approval_request', 'user_input_request'].includes(item.type) &&
      (item.type !== 'approval_request' || options.length > 0);
    const formBytes = Buffer.byteLength(JSON.stringify({ options, questions }));
    const available = formBudget - (pending.length - index - 1) * reservedPerOffer;
    const tooLarge = formBytes > Math.min(LIMIT.prompt, available);
    if (!tooLarge) formBudget -= formBytes;
    // A clipped preview can still point to the full prompt on its question page.
    const missingPrompt = short.truncated && !(item?.type === 'user_input_request' && body === firstQuestion);
    const safeOptions = options.filter(o => DECISIONS.has(o.decision)).map(o => ({ decision: o.decision, label: o.label, ...(o.warning ? {warning: o.warning} : {}) }));
    return { id: r.id, revision: hash(complete), kind: item?.type ?? r.kind,
      ...(hidden || (nested && (item?.type !== 'approval_request' || !childRunLive(thread) ||
        thread.creationSource === 'provider')) ? {hiddenFromOwnerQueue:true} : {}),
      prompt: short.text, supported: Boolean(supported && !missingPrompt && !tooLarge),
      options: tooLarge ? [] : safeOptions,
      questions: tooLarge ? [] : questions,
      limitation: !supported ? 'Use full T3 for this request type.' :
        missingPrompt || tooLarge ? 'Full request exceeds this compact view; review in T3.' : null };
  });
}
// Native provider children do not necessarily own an app run. Display their
// correlated provider activity without inventing a run ID or Stop capability.
export function activity(p) {
  const active = [...p.runs].reverse().find(r => ['preparing', 'starting', 'running', 'waiting'].includes(r.status));
  if (active && active.status !== 'waiting') return { status: active.status, activeRunId: active.id, source: 'app-run' };
  if (projectionBackgroundHolds(p)) return {status:'waiting',activeRunId:active?.id ?? null,source:'background-work',backgroundHolding:true};
  if (active) return { status: active.status, activeRunId: active.id, source: 'app-run' };
  const last = p.runs.at(-1);
  const nativeChild = p.thread.lineage?.relationshipToParent === 'subagent';
  const provider = (p.providerThreads ?? []).find(t => t.id === p.thread.activeProviderThreadId &&
    (t.appThreadId == null || t.appThreadId === p.thread.id));
  if (nativeChild && (!last || provider && provider.id !== last.providerThreadId)) {
    if (!provider) return { status: 'unreported', activeRunId: null, source: 'unreported' };
    const turns = (p.providerTurns ?? []).filter(t => t.providerThreadId === provider.id)
      .sort((a,b) => (b.ordinal ?? 0) - (a.ordinal ?? 0));
    const turn = turns[0];
    let status = turn?.status;
    if (status === 'pending') status = 'preparing';
    if (!status) status = ({active:'running',idle:'idle',error:'failed'})[provider.status] ?? 'unreported';
    if (['preparing','running'].includes(status) && p.runtimeRequests.some(r => r.status === 'pending')) status = 'waiting';
    return { status, activeRunId: null, source: 'provider-turn', providerThreadId: provider.id, providerTurnId: turn?.id ?? null };
  }
  return { status: last?.status ?? 'idle', activeRunId: null, source: last ? 'app-run' : 'none' };
}
export function pullRequests(t) {
  const links = Array.isArray(t.pullRequests) ? t.pullRequests :
    [t.linkedPullRequest, t.branchPullRequest].filter(Boolean);
  const result = [], seen = new Set();
  for (const p of links.slice(0, 32)) {
    if (p.source === 'stack-dismissed') continue;
    let url;
    try { url = new URL(p.url); } catch { continue; }
    if (!['https:', 'http:'].includes(url.protocol) || url.username || url.password ||
        Buffer.byteLength(p.url) > 2048 || !Number.isSafeInteger(p.number) || p.number <= 0 || seen.has(p.url)) continue;
    seen.add(p.url);
    result.push({url:p.url, number:p.number, repository:clip(p.repository, 512).text,
      title:clip(p.snapshot?.title, 512).text, state:clip(p.snapshot?.state, 64).text,
      ...(p.snapshot?.checksState ? {checksState:clip(p.snapshot.checksState,64).text} : {}),
      syncedAt:clip(p.snapshot?.syncedAt, 64).text});
  }
  return result;
}
export function view(snapshot, expected, includeCards = true) {
  const p = targetThread(snapshot, expected);
  const path = p.thread.worktreePath;
  // Display the same authoritative binding launch() uses. Never clip a path
  // into a different apparent workspace or turn malformed data into root.
  const workspace = path === null ? 'root' : typeof path === 'string' && path.length > 0 &&
    Buffer.byteLength(path) <= 4096 && !/[\x00-\x1f\x7f]/u.test(path) ? path : null;
  const currentActivity = activity(p);
  const pending = requests(p);
  const subagents = new Map((p.subagents ?? []).map(agent => [agent.id, agent]));
  const page = pageRows(p.visibleTurnItems, snapshot.snapshotSequence, snapshot.historyCursor,
    snapshot.hasMoreHistory, latestBudget, subagents, includeCards);
  return { threadId: expected, title: clip(p.thread.title, 512).text,
    projectId: p.thread.projectId, ...(workspace === null ? {} : { workspace }),
    model: clip(p.thread.modelSelection?.model ?? '',256).text,
    mode: p.thread.runtimeMode, status: currentActivity.status,
    backgroundHolding: currentActivity.backgroundHolding === true,
    activeRunId: currentActivity.activeRunId, requests: pending,
    ...page,
    limited: page.limited || snapshot.payloadBudgetExceeded === true || p.runtimeRequests.filter(r => r.status === 'pending').length > 8,
    sequence: snapshot.snapshotSequence, observedAt: new Date().toISOString() };
}
const IMAGE_MIMES = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp']);
export const MAX_IMAGE_BYTES = 10 * 1024 * 1024;
export const validAttachmentId = id => typeof id === 'string' && /^[a-z0-9_-]{1,128}$/i.test(id);

export function imageMetadata(image) {
  requireThat(typeof image?.name === 'string' && image.name.length <= 255 && image.name.trim() === image.name &&
    image.name.length > 0 && !/[\p{Cc}/]/u.test(image.name), 'Invalid image name.');
  requireThat(IMAGE_MIMES.has(image.mimeType) && Number.isSafeInteger(image.sizeBytes) &&
    image.sizeBytes > 0 && image.sizeBytes <= MAX_IMAGE_BYTES, 'Unsupported image type or size.');
  return {type:'image', name:image.name, mimeType:image.mimeType, sizeBytes:image.sizeBytes};
}

function sendImages(input, d) {
  if (input === undefined) return [];
  requireThat(d.capabilities?.attachmentUploads === true, 'Image uploads are unavailable.', 'unsupported');
  requireThat(Array.isArray(input) && input.length <= 100, 'Invalid image list.');
  const images = input.map(image => {
    requireThat(image?.type === 'image' && validAttachmentId(image.id), 'Invalid uploaded image identity.');
    return {...imageMetadata(image), id:image.id};
  });
  requireThat(images.reduce((size,image) => size + image.sizeBytes, 0) <= 80 * 1024 * 1024, 'Image total exceeds 80 MiB.');
  return images;
}
// Commands adapted from T3 packages/client-runtime/src/operations/commands.ts.
// Never route user prompts through agent MCP or inject provider-native commands.
export function command(op, a, p, d) {
  const id = identifier(a.id, 'operation id'), threadId = identifier(a.threadId, 'thread id');
  requireThat(p.thread.id === threadId, 'Thread mismatch.', 'identity_mismatch');
  requireThat(!p.thread.deletedAt && !p.thread.archivedAt, 'This thread is deleted or archived.', 'unavailable');
  if (op === 'send') {
    const message = text(a.message), attachments = sendImages(a.attachments, d);
    requireThat(message.trim().length > 0 || attachments.length > 0, 'Empty message.');
    const mode = a.mode ?? 'auto'; requireThat(['auto', 'queue', 'steer'].includes(mode), 'Invalid delivery mode.');
    requireThat(d.capabilities?.serverResolvedCommandContext === true, 'Server-side delivery selection is unavailable; update the host adapter.', 'incompatible');
    return { type: 'message.dispatch', commandId: id, threadId, messageId: `${id}:message`,
      createdBy: 'user', creationSource: 'web', text: message, attachments,
      dispatchMode: { type: mode === 'queue' ? 'queue_after_active' : 'start_immediately' },
      ...(mode === 'queue' ? {} : { deliveryIntent: mode }) };
  }
  if (op === 'stop') {
    // Match the ordinary client's active-turn Stop, including queue hold.
    const run = [...p.runs].reverse().find(r => ['preparing', 'starting', 'running', 'waiting'].includes(r.status));
    requireThat(run && run.id === a.runId, 'The active turn changed. Review its current state before stopping.', 'stale');
    return { type: 'run.interrupt', commandId: id, threadId, runId: run.id, holdQueue: true };
  }
  if (op === 'answer') {
    const current = requests(p).find(r => r.id === a.requestId);
    requireThat(current?.supported && current.revision === a.revision, 'The request changed or is unsupported. Refresh and review it.', 'stale');
    if (current.kind === 'approval_request') {
      requireThat(current.options.some(o => o.decision === a.decision), 'That approval option is not offered.');
      return { type: 'runtime-request.respond', commandId: id, threadId, requestId: current.id, decision: a.decision };
    }
    requireThat(a.answers && typeof a.answers === 'object' && !Array.isArray(a.answers), 'Missing answers.');
    requireThat(Buffer.byteLength(JSON.stringify(a.answers)) <= LIMIT.prompt, 'Answers exceed the byte limit.');
    requireThat(Object.keys(a.answers).every(k => current.questions.some(q => q.id === k)), 'Unknown question.');
    for (const q of current.questions) {
      const answer = a.answers[q.id];
      requireThat(q.required === false || answer !== undefined, `Answer required: ${q.header}`);
    }
    return { type: 'runtime-request.respond', commandId: id, threadId, requestId: current.id, answers: a.answers };
  }
  throw new Fault('invalid_request', 'Unknown command.');
}
export function launch(a, p, modelSelection = p.thread?.modelSelection) {
  const id = identifier(a.id), message = text(a.message), title = text(a.title, 512);
  requireThat(title.trim() && message.trim(), 'Title and message are required.');
  requireThat(p.thread?.projectId && p.thread.modelSelection, 'Select an existing project thread first.');
  requireThat(p.thread.id === a.threadId, 'Thread mismatch.', 'identity_mismatch');
  requireThat(!p.thread.deletedAt && !p.thread.archivedAt, 'This thread is deleted or archived.', 'unavailable');
  return { commandId: id, creationSource: 'web', threadId: id,
    projectId: p.thread.projectId, title, modelSelection,
    runtimeMode: p.thread.runtimeMode, interactionMode: p.thread.interactionMode,
    workspaceStrategy: p.thread.worktreePath ? { type: 'existing_worktree', worktreePath: p.thread.worktreePath,
      ...(p.thread.branch ? { branch: p.thread.branch } : {}) } : { type: 'root' },
    initialMessage: { messageId: `${id}:message`, text: message, attachments: [] } };
}

// Narrow adaptation of native T3 bounded snapshot restoration (MIT).
// Source: pingdotgg/t3code a773dc38ac75177b6cd133d27df00ca0a83f9480,
// orchestrationV2{IdTable,BoundedSnapshot,DedupedBodies}.ts. See NOTICE/LICENSES.
const snapshotObject = v => v !== null && typeof v === 'object' && !Array.isArray(v);
const snapshotCheck = (ok) => requireThat(ok, 'Malformed compact bounded snapshot.', 'incompatible');

// Decode only native record boundaries, never arbitrary tool/user JSON.
export function restoreBoundedSnapshot(snapshot) {
  snapshotCheck(snapshotObject(snapshot) && snapshotObject(snapshot.projection));
  const p = snapshot.projection;
  if (Object.hasOwn(snapshot, 'ids')) {
    const ids = snapshot.ids;
    snapshotCheck(Array.isArray(ids) && ids.every(v => typeof v === 'string' || Number.isSafeInteger(v)));
    const ref = v => {
      if (typeof v !== 'number') return v;
      snapshotCheck(Number.isSafeInteger(v) && v >= 0 && v < ids.length);
      return ids[v];
    };
    const record = r => {
      for (const key of Object.keys(r)) {
        const v = r[key];
        if (key === 'id' || key.endsWith('Id')) r[key] = ref(v);
        else if (key.endsWith('Ids') && Array.isArray(v)) r[key] = v.map(ref);
        else if (key === 'item' && snapshotObject(v)) record(v);
      }
    };
    for (const v of Object.values(p)) {
      if (Array.isArray(v)) { for (const r of v) if (snapshotObject(r)) record(r); }
      else if (snapshotObject(v)) record(v);
    }
    delete snapshot.ids;
  }
  snapshotCheck(snapshotObject(p.thread) && Array.isArray(p.visibleTurnItems) && (p.turnItems === undefined || Array.isArray(p.turnItems)));
  snapshotCheck(snapshot.turnItemsOmitLocalVisible === undefined || snapshot.turnItemsOmitLocalVisible === true);
  const local = row => row.visibility === 'local' || row.sourceThreadId === p.thread.id;
  if (snapshot.turnItemsOmitLocalVisible === true) {
    snapshotCheck(Array.isArray(p.turnItems));
    p.turnItems = [...p.visibleTurnItems.filter(local).map(row => row.item), ...p.turnItems];
    delete snapshot.turnItemsOmitLocalVisible;
  }
  // Lazy indexes keep ordinary snapshots on the existing path.
  const indexes = new Map();
  const source = (name, id) => {
    if (!indexes.has(name)) {
      snapshotCheck(Array.isArray(p[name]));
      const index = new Map();
      for (const r of p[name]) { snapshotCheck(snapshotObject(r) && !index.has(r.id)); index.set(r.id, r); }
      indexes.set(name, index);
    }
    const r = indexes.get(name).get(id); snapshotCheck(snapshotObject(r)); return r;
  };
  const mapped = new Map();
  const restore = item => {
    snapshotCheck(snapshotObject(item));
    if (mapped.has(item)) return mapped.get(item);
    let out = item;
    const body = (marker, key, name, id, valid) => {
      if (item[marker] !== true) return;
      const r = source(name, id);
      snapshotCheck(r[marker] !== true && valid(r[key]));
      if (out === item) out = {...item};
      out[key] = r[key]; delete out[marker];
    };
    if (item.type === 'user_message' || item.type === 'assistant_message')
      body('textOmitted', 'text', 'messages', item.messageId, v => typeof v === 'string');
    else if (item.type === 'checkpoint')
      body('filesOmitted', 'files', 'checkpoints', item.checkpointId, Array.isArray);
    else if (item.type === 'subagent') {
      body('promptOmitted', 'prompt', 'subagents', item.subagentId, v => typeof v === 'string');
      body('resultOmitted', 'result', 'subagents', item.subagentId, v => v === null || typeof v === 'string');
    }
    mapped.set(item, out); return out;
  };
  p.visibleTurnItems = p.visibleTurnItems.map(row => {
    if (!local(row)) return row; // Inherited records live in their source thread.
    const item = restore(row.item); return item === row.item ? row : {...row,item};
  });
  if (p.turnItems) p.turnItems = p.turnItems.map(restore);
  return snapshot;
}
