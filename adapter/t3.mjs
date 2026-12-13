import { createHash, randomUUID } from 'node:crypto';
import { AsyncLocalStorage } from 'node:async_hooks';
// T3-specific compatibility boundary; never imported by the native app.
import { readFile, lstat } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { Journal, journalScope } from './journal.mjs';
import { Fault, HISTORY_BUDGET, LIMIT, MAX_IMAGE_BYTES, imageMetadata, validAttachmentId, SOURCE, messageRow, pageRows, clip, command, hash, historyAnchor, identifier, requireThat, requests, restoreBoundedSnapshot, targetThread, text, trimView, validateDescriptor, view } from './core.mjs';
import { multiFileChange, WORKSPACE_REVIEW_HINT } from './transcript-cards.mjs';
import { connectSocket } from './wire.mjs';
import { FEATURES, catalog, contextExcerpt, launchCommand, modelCommand, modelView, sameSelection } from './models.mjs';
import { linkedPinParents, livePinParents, pinParentRefs, threadList, threadSummary } from './navigation.mjs';
import { ACTIVITY_KINDS, ACTIVITY_LIMIT, activityDetail, activityItem, activityPage, trimActivity } from './activity.mjs';
import { safePath, projectPage, resolveDefaults, launchProjectCommand, launchWorkspaceMatches, threadActionCommand, navigationPinSupported, nativeRevision, reviewResult, effectiveProjectSetting, projectFileDefaults, nativeDefaultsReport } from './native.mjs';

const MAX_TASKS = 100;
const MAX_TASK_BYTES = 64 * 1024;
const CONTROL = /\p{Cc}/u;
const DATE_TIME = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/;
const taskIdentity = value => typeof value === 'string' && value.trim().length > 0 &&
  value.isWellFormed() && Buffer.byteLength(value) <= 4096 && !CONTROL.test(value);

export function scheduledTaskPage(result) {
  requireThat(Array.isArray(result?.tasks), 'Invalid native scheduled task list.', 'incompatible');
  const tasks = [], seen = new Set();
  for (const task of result.tasks) {
    requireThat(typeof task?.enabled === 'boolean', 'Invalid native scheduled task.', 'incompatible');
    if (!task.enabled) continue;
    const { id, title, projectId, threadId, schedule, nextRunAt, blockedByPolicy } = task;
    const scheduleKind = schedule?.type;
    const label = typeof title === 'string' ? title.replace(/\p{Cc}/gu, ' ').trim() : '';
    requireThat(taskIdentity(id) && taskIdentity(projectId) && (threadId === null || taskIdentity(threadId)) &&
      !seen.has(id) && label.length > 0 &&
      typeof scheduleKind === 'string' && /^[a-z][a-z0-9_]{0,31}$/.test(scheduleKind) &&
      (blockedByPolicy === undefined || typeof blockedByPolicy === 'string'),
    'Invalid native scheduled task.', 'incompatible');
    let date = null;
    if (nextRunAt !== null) {
      const next = typeof nextRunAt === 'string' && nextRunAt.length <= 64 &&
        DATE_TIME.test(nextRunAt) ? Date.parse(nextRunAt) : NaN;
      requireThat(Number.isFinite(next) && nextRunAt.slice(11, 13) !== '24',
        'Invalid native next-run time.', 'incompatible');
      const day = nextRunAt.slice(0, 10);
      requireThat(new Date(day).toISOString().slice(0, 10) === day, 'Invalid native next-run day.', 'incompatible');
      date = new Date(next).toISOString();
      requireThat(/^\d{4}-/.test(date), 'Invalid native next-run year.', 'incompatible');
    }
    seen.add(id);
    tasks.push({id, title:clip(label, 512).text, projectId, threadId,
      scheduleKind, nextRunAt:date, blocked:blockedByPolicy !== undefined});
  }
  tasks.sort((a, b) => {
    if (a.nextRunAt === b.nextRunAt) return a.id.localeCompare(b.id);
    return (a.nextRunAt ?? '~') < (b.nextRunAt ?? '~') ? -1 : 1;
  });
  const page = [];
  let bytes = 2;
  for (const task of tasks) {
    bytes += Buffer.byteLength(JSON.stringify(task)) + 1;
    if (page.length === MAX_TASKS || bytes > MAX_TASK_BYTES) break;
    page.push(task);
  }
  return {tasks:page, totalCount:tasks.length, more:page.length < tasks.length};
}

export async function firstScheduledTasks(rpc, signal) {
  if (signal.aborted) throw new Fault('cancelled', 'Scheduled task read ended.');
  let call, abort;
  try {
    const result = await new Promise((resolve, reject) => {
      abort = () => reject(new Fault('cancelled', 'Scheduled task read ended.'));
      signal.addEventListener('abort', abort, {once:true});
      // This native stream emits a full list first. Later updates are optional.
      call = rpc.call('scheduledTasks.subscribe', {}, resolve);
      call.promise.then(() => reject(new Fault('unavailable', 'Scheduled task stream ended.')), reject);
    });
    return scheduledTaskPage(result);
  } finally {
    signal.removeEventListener('abort', abort);
    call?.cancel();
  }
}

// Coalesce useful frames without delaying every edit by a third of a second.
// Structural reads have a separate sustained-rate ceiling: a burst can reveal
// new content promptly without turning a busy stream into snapshot polling.
export const SCHEDULING = Object.freeze({ frameMs: 80, structureMs: 120, refreshIntervalMs: 400, probeReceiptMs: 5000 });
const HTTP_TIMEOUT_MS = 20_000;
const SHELL_PATH = '/api/orchestration/shell';
const COMPACT_SHELL_PATH = SHELL_PATH + '?compactShell=1';
const DASHBOARD_SHELL_PATH = COMPACT_SHELL_PATH + '&omitIdleSubagents=1';
const RECENT_SHELL_PATH = DASHBOARD_SHELL_PATH + '&omitOlderSettled=1';
const SHELL_READS = new Set([SHELL_PATH, COMPACT_SHELL_PATH, DASHBOARD_SHELL_PATH, RECENT_SHELL_PATH]);

// The journal fingerprint already binds these values to the original operation.
// Qualify legacy durable receipts too; never derive an answer from newer controls.
function acceptedResult(op, action, result) {
  return op === 'answer' ? {...result, acknowledgement: {
    environmentId:action.environmentId, threadId:action.threadId,
    requestId:action.requestId, revision:action.revision, operationId:action.id
  }} : result;
}

function validateQuestionAnswers(action, projection) {
  const current = requests(projection).find(request => request.id === action.requestId);
  requireThat(current?.supported && current.revision === action.revision,
    'The request changed or is unsupported. Refresh and review it.', 'stale');
  if (current.kind !== 'user_input_request') return;
  const questions = current.questions, ids = new Set();
  requireThat(Array.isArray(questions) && questions.length > 0 && questions.length <= 64,
    'Review this native question form in full T3.', 'unsupported');
  requireThat(action.answers && typeof action.answers === 'object' && !Array.isArray(action.answers), 'Missing answers.');
  for (const question of questions) {
    requireThat(question && typeof question === 'object' && typeof question.id === 'string' && question.id.length <= 128 && !ids.has(question.id), 'Invalid or duplicate native question ID.', 'unsupported');
    identifier(question.id, 'question id'); ids.add(question.id);
    for (const flag of ['required','multiSelect','allowCustomAnswer'])
      requireThat(question[flag] === undefined || typeof question[flag] === 'boolean', 'Unsupported native question flag.', 'unsupported');
    const options = question.options ?? [];
    requireThat(Array.isArray(options) && options.length <= 128, 'Unsupported native question choices.', 'unsupported');
    const offered = new Set(), choiceIds = new Set();
    for (const option of options) {
      requireThat(option && typeof option === 'object' && !Array.isArray(option), 'Unsupported native question choice.', 'unsupported');
      requireThat(option.value === undefined || typeof option.value === 'string', 'Unsupported native question value type.', 'unsupported');
      const value = option.value === undefined ? option.label : option.value;
      requireThat(typeof option.label === 'string' && option.label.length > 0 && Buffer.byteLength(option.label) <= 4096 &&
        typeof value === 'string' && value.trim().length > 0 && !offered.has(value), 'Invalid or duplicate native question choice.', 'unsupported');
      if (option.id !== undefined) {
        identifier(option.id, 'choice id');
        requireThat(!choiceIds.has(option.id), 'Duplicate native choice ID.', 'unsupported');
        choiceIds.add(option.id);
      }
      offered.add(value);
    }
    const answer = action.answers[question.id], required = question.required !== false;
    if (answer === undefined) { requireThat(!required, `Answer required: ${question.header ?? question.id}`); continue; }
    const custom = question.allowCustomAnswer === true || options.length === 0;
    const allowed = value => typeof value === 'string' && Buffer.byteLength(value) <= LIMIT.prompt &&
      (custom || offered.has(value));
    if (question.multiSelect === true && options.length > 0) {
      requireThat(Array.isArray(answer) && answer.length <= 128 && (!required || answer.length > 0) &&
        answer.every(value => allowed(value) && value.trim().length > 0) && new Set(answer).size === answer.length,
      `Invalid selections: ${question.header ?? question.id}`);
    } else requireThat(allowed(answer) && (!required || answer.trim().length > 0), `Invalid answer: ${question.header ?? question.id}`);
  }
  requireThat(Object.keys(action.answers).every(id => ids.has(id)), 'Unknown question.');
}

export async function readConfig(path) {
  const stat = await lstat(path);
  requireThat(stat.isFile() && stat.size <= 65536 && (stat.mode & 0o077) === 0 && (!process.getuid || stat.uid === process.getuid()), 'Host configuration must be a regular private file (chmod 600).', 'configuration');
  const config = JSON.parse(await readFile(path, 'utf8'));
  const url = new URL(config.baseUrl);
  requireThat(['http:', 'https:'].includes(url.protocol) && ['127.0.0.1','localhost','[::1]'].includes(url.hostname) &&
    !url.username && !url.password && !url.search && !url.hash && url.pathname === '/',
    'The host adapter must use a loopback T3 URL, with no path or credentials.', 'configuration');
  identifier(config.environmentId, 'environment id');
  requireThat(typeof config.tokenFile === 'string' && config.tokenFile.startsWith('/'), 'tokenFile must be an absolute host-local path.', 'configuration');
  const secretStat = await lstat(config.tokenFile);
  requireThat(secretStat.isFile() && secretStat.size <= 16384 && (secretStat.mode & 0o077) === 0 && (!process.getuid || secretStat.uid === process.getuid()), 'Token must be a regular private file (chmod 600).', 'configuration');
  const token = (await readFile(config.tokenFile, 'utf8')).trim();
  requireThat(token.length > 0 && token.length < 16384 && !/[\r\n]/.test(token), 'Invalid token file.', 'configuration');
  return { ...config, baseUrl: url.href, token, journalDirectory: join(dirname(resolve(path)), 'operations-v1') };
}

export class T3 {
  constructor(config, emit, dependencies = {}) {
    this.readContext = new AsyncLocalStorage();
    this.config = config; this.emit = emit; this.fetch = dependencies.fetch ?? fetch;
    this.now = dependencies.now ?? (() => performance.now());
    this.trace = typeof dependencies.trace === 'function' ? dependencies.trace : null;
    this.connectSocket = dependencies.connectSocket ?? connectSocket;
    this.journal = dependencies.journal ?? null;
    this.rpc = null; this.descriptor = null; this.probeReceipt = null; this.watchId = null;
    this.providerIdentities = new Map();
    this.transcriptCards = true;
    this.previewGeneration = 0; this.previewController = null;
    this.current = null; this.snapshotSequence = 0; this.lastStreamSequence = 0; this.generation = 0;
    this.subscription = null; this.wantConnection = false; this.closed = false;
    this.emitTimer = null; this.refreshTimer = null; this.retryTimer = null;
    this.nextRefreshAt = 0;
    this.retryDelay = 1000; this.refreshing = false; this.refreshAgain = false; this.refreshUrgent = false;
    this.duringRefresh = new Map(); this.epoch = 0; this.following = true;
    this.controllers = new Set(); this.receipts = new Map();
    this.synchronized = false;
    this.navigation = new AbortController(); this.revision = 0; this.sentView = null; this.forceSnapshot = false;
    this.sentRowJSON = new Map(); this.sentMetadataJSON = null;
    this.stats = { httpBytes: 0, snapshots: 0, rpcEvents: 0, descriptors:0, tickets:0, sockets:0, frames:0, flushes:0, urgentRefreshes:0, rowSerializations:0 };
  }
  mark(stage, extra = {}) {
    // Opt-in test instrumentation only. It never captures payloads, routes,
    // thread/account identities, tokens, drafts or native configuration.
    this.trace?.({stage,at:this.now(),generation:this.generation,epoch:this.epoch,...extra});
  }
  // Request-local scope keeps independent Stop/mutation work outside read
  // cancellation. Retire the scope so inherited timers cannot reuse its signal.
  async read(signal, work) {
    const scope = {signal, active:true};
    try { return await this.readContext.run(scope, work); }
    finally { scope.active = false; }
  }
  readSignal(signal) {
    const scope = this.readContext.getStore();
    const request = scope?.active ? scope.signal : null;
    return request && signal ? AbortSignal.any([request, signal]) : request ?? signal;
  }
  readCall(tag, payload) {
    const signal = this.readSignal();
    if (signal?.aborted) throw new Fault('cancelled', 'Read was cancelled.');
    const call = this.rpc.call(tag, payload), abort = () => call.cancel();
    signal?.addEventListener('abort', abort, {once:true});
    return {...call, promise:call.promise.then(result => {
      if (signal?.aborted) throw new Fault('cancelled', 'Read was cancelled.');
      return result;
    }).finally(() => signal?.removeEventListener('abort', abort))};
  }
  async http(path, method = 'GET', authenticated = true, signal) {
    // The full metadata snapshot precedes client paging. Never extend the
    // budget for transcripts, other HTTP resources or WebSocket frames.
    const shell = authenticated && method === 'GET' && SHELL_READS.has(path);
    const maxBytes = shell ? LIMIT.shell : LIMIT.upstream;
    signal = this.readSignal(signal);
    const controller = new AbortController(); this.controllers.add(controller);
    const abort = () => controller.abort();
    signal?.addEventListener('abort', abort, { once: true });
    if (signal?.aborted) controller.abort();
    const deadline = new Error('Companion HTTP deadline reached');
    const timeout = setTimeout(() => controller.abort(deadline), HTTP_TIMEOUT_MS);
    try {
      const response = await this.fetch(new URL(path, this.config.baseUrl), {
        method, redirect: 'error', signal: controller.signal,
        headers: { 'x-t3-orchestration-protocol': '2', ...(authenticated ? { Authorization: `Bearer ${this.config.token}` } : {}) }
      });
      if (!response.ok) throw new Fault(response.status === 401 || response.status === 403 ? 'authorization' :
        response.status === 404 ? 'unavailable' : 'upstream', `T3 HTTP ${response.status}; ${response.status === 401 ? 'verify this host HTTP credential and intended endpoint; rejection does not establish expiry' : 'check the host adapter compatibility'}.`);
      requireThat(response.body, 'Empty T3 response.', 'incompatible');
      const reader = response.body.getReader(), parts = []; let total = 0;
      for (;;) {
        const { value, done } = await reader.read(); if (done) break;
        total += value.byteLength;
        if (total > maxBytes) {
          await reader.cancel();
          throw new Fault('too_large', shell
            ? `T3 conversation metadata exceeds the ${maxBytes / 1024 / 1024} MiB host safety limit.`
            : 'T3 response exceeds the host safety limit; no full-history fallback was attempted.');
        }
        parts.push(value);
      }
      if (signal?.aborted) throw new Fault('cancelled', 'Read was cancelled.');
      this.stats.httpBytes += total;
      return JSON.parse(Buffer.concat(parts).toString('utf8'));
    } catch (error) {
      if (signal?.aborted) throw new Fault('cancelled', 'Navigation was superseded.');
      if (error instanceof Fault) {
        if (['authorization','identity_mismatch','incompatible'].includes(error.code)) {this.probeReceipt = null;this.providerIdentities.clear();}
        throw error;
      }
      const resource = shell ? 'T3 conversation metadata' :
        path === '/.well-known/t3/environment' ? 'T3 environment verification' : 'T3 request';
      throw new Fault('transport', controller.signal.reason === deadline ?
        `${resource} timed out after ${HTTP_TIMEOUT_MS / 1000} seconds on the companion host.` :
        `${resource} failed on the companion host.`);
    } finally { clearTimeout(timeout); signal?.removeEventListener('abort', abort); this.controllers.delete(controller); }
  }
  probeBinding() {
    // The receipt contains no reusable transport or mutation admission. Include
    // private credentials only in this in-memory digest, never in diagnostics.
    return hash({environmentId:this.config.environmentId, baseUrl:this.config.baseUrl,
      token:this.config.token, allowWrites:this.config.allowWrites, protocol:2});
  }
  async probe(cacheForConnect = true) {
    this.probeReceipt = null;
    const binding = this.probeBinding(), generation = this.generation;
    if (this.providerIdentityBinding !== binding) this.providerIdentities.clear();
    this.stats.descriptors++; this.mark('descriptor-start');
    const d = await this.http('/.well-known/t3/environment', 'GET', false);
    const descriptor = validateDescriptor(d, this.config.environmentId);
    requireThat(!this.closed && binding === this.probeBinding() && generation === this.generation,
      'Environment configuration changed during verification.', 'cancelled');
    this.descriptor = descriptor; this.mark('descriptor-ready');
    const hello = { protocol: 1, adapterRevision: SOURCE, environmentId: d.environmentId,
      serverVersion: d.serverVersion, orchestrationProtocol: d.orchestrationProtocolVersion, machineKind:this.machineKind(),
      features: { ...FEATURES, modelSelection: d.capabilities?.serverResolvedCommandContext === true,
        nativeWorkflows: d.capabilities?.serverResolvedCommandContext === true,
        nativeDefaults: d.capabilities?.serverResolvedCommandContext === true,
        imageUpload: d.capabilities?.attachmentUploads === true && Boolean(this.config.journalDirectory || this.journal),
        fileSearch:true, readCancellation:true, inclusiveThreadList:true, scheduledTasks:true, nativeDefaultsWrite: false, threadPreview:true, serverSearch:true,
        threadPinning:d.capabilities?.threadPinning === true, navigationPins:navigationPinSupported(d), linkedPinParents:true,
        launchModelSelection: d.capabilities?.serverResolvedCommandContext === true,
        messageModelOverride: d.capabilities?.serverResolvedCommandContext === true },
      writesEnabled: this.config.allowWrites === true && d.capabilities?.serverResolvedCommandContext === true };
    if (cacheForConnect && !this.rpc) this.probeReceipt = {hello, descriptor, binding, generation, at:this.now()};
    return hello;
  }
  consumeProbeReceipt(generation) {
    const receipt = this.probeReceipt; this.probeReceipt = null;
    if (!receipt || receipt.generation !== generation || receipt.binding !== this.probeBinding() ||
        this.now() < receipt.at || this.now() - receipt.at > SCHEDULING.probeReceiptMs) return null;
    this.descriptor = receipt.descriptor;
    return receipt.hello;
  }
  async openRpc(onClose, signal) {
    this.stats.tickets++; this.mark('ticket-start');
    const ticket = await this.http('/api/auth/websocket-ticket', 'POST', true, signal);
    this.mark('ticket-ready');
    requireThat(typeof ticket.ticket === 'string', 'Unsupported T3 ticket response.', 'incompatible');
    const url = new URL('/ws', this.config.baseUrl);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    url.searchParams.set('wsTicket', ticket.ticket);
    url.searchParams.set('orchestrationProtocol', '2');
    this.stats.sockets++; this.mark('socket-start');
    return this.connectSocket(url.href, onClose, undefined, signal);
  }
  async scheduledTasks() {
    // Older servers can reject this optional method at the protocol level.
    // Keep that exchange off any socket carrying active conversations or writes.
    const request = this.readSignal();
    const timeout = AbortSignal.timeout(3000);
    const signal = request ? AbortSignal.any([request, timeout]) : timeout;
    let rpc;
    try {
      requireThat(this.descriptor && !this.closed, 'Verified environment required.', 'unavailable');
      rpc = await this.openRpc(() => {}, signal);
      return await firstScheduledTasks(rpc, signal);
    } catch (error) {
      if (request?.aborted) throw new Fault('cancelled', 'Scheduled task read was cancelled.');
      if (error?.code === 'unsupported') throw new Fault('unsupported', 'Scheduled tasks are unavailable on this server.');
      throw new Fault('unavailable', 'Could not load native scheduled tasks.');
    } finally { rpc?.close(); }
  }
  async connect() {
    if (this.rpc) return;
    if (this.connecting) return this.connecting;
    this.wantConnection = true;
    // Bootstrap is shared with independent Stop. A read may cancel its own
    // subsequent I/O, but must not abort that shared connection establishment.
    this.connecting = this.readContext.run(null, async () => {
      const generation = ++this.generation;
      const hello = this.consumeProbeReceipt(generation - 1) ?? await this.probe(false);
      const rpc = await this.openRpc(() => {
        if (generation === this.generation) this.disconnected();
      });
      if (this.closed || !this.wantConnection || generation !== this.generation) {
        rpc.close(); throw new Fault('disconnected', 'T3 connection ended before synchronization.');
      }
      this.rpc = rpc; this.mark('socket-ready');
      if (this.config.journalDirectory && !this.journal) {
        this.journal = new Journal(this.config.journalDirectory, journalScope(this.config));
      }
      this.emit('status', { state: 'connected', ...hello });
    });
    try { await this.connecting; } catch (error) { this.probeReceipt = null; throw error; }
    finally { this.connecting = null; }
  }
  disconnected() {
    ++this.generation; this.probeReceipt = null;
    this.providerIdentities.clear();
    this.rpc = null; this.subscription = null;
    this.cancelNavigation();
    this.setState('unavailable'); this.emitView(false, true);
    if (this.closed || !this.wantConnection) return;
    this.emit('status', { state: 'reconnecting', message: 'T3 disconnected. Outstanding writes are not replayed automatically.' });
    if (this.retryTimer) return;
    const delay = this.retryDelay, epoch = this.epoch; this.retryDelay = Math.min(30000, delay * 2);
    this.retryTimer = setTimeout(async () => {
      this.retryTimer = null;
      if (epoch !== this.epoch || this.closed) return;
      try {
        await this.connect();
        if (epoch !== this.epoch || this.closed) return;
        if (this.watchId && this.following) await this.watch(this.watchId);
        else if (this.current?.historical) { this.setState('historical'); this.emitView(true); }
      }
      catch (e) {
        if (['incompatible','identity_mismatch','authorization'].includes(e.code)) {
          this.wantConnection = false; this.emit('status', { state: 'blocked', message: e.message });
        } else this.disconnected();
      }
    }, delay + Math.floor(Math.random() * Math.min(500, delay / 4)));
  }
  machineKind() {
    const kind = this.descriptor?.platform?.machine;
    return ['server','cloud','linux','desktop','laptop','mac-mini','mac-studio'].includes(kind) ? kind : 'unknown';
  }
  async projectSnapshot() {
    if (!this.descriptor) await this.probe();
    const path = this.descriptor.capabilities?.shellThreadFamilies === true ? '/api/projects' : SHELL_PATH;
    const snapshot = await this.http(path);
    requireThat(Array.isArray(snapshot?.projects), 'Unsupported native project snapshot.', 'incompatible');
    return snapshot;
  }
  async exactShell(threadId, {includeProjects = false} = {}) {
    identifier(threadId);
    if (!this.descriptor) await this.probe();
    if (this.descriptor.capabilities?.shellThreadFamilies !== true) return this.http(SHELL_PATH);

    await this.connect();
    const [family, projects] = await Promise.all([
      this.readCall('orchestration.getThreadFamily', {threadId}).promise,
      includeProjects ? this.projectSnapshot() : null
    ]);
    requireThat(Number.isSafeInteger(family?.snapshotSequence) && family.snapshotSequence >= 0 &&
      Array.isArray(family.threads), 'Unsupported native thread family.', 'incompatible');
    const seen = new Set();
    for (const thread of family.threads) {
      const id = identifier(thread?.id, 'native family thread');
      requireThat(!seen.has(id), 'Duplicate native family thread.', 'incompatible');
      seen.add(id);
    }
    return {...family, projects:projects?.projects ?? []};
  }
  async browseShell(omitIdle = false) {
    // Family-capable hosts can still return the plain snapshot. Only the
    // response marker authorizes v1 defaults. Do not opt into an ID table.
    const capabilities = this.descriptor.capabilities;
    let path = capabilities?.shellThreadFamilies === true ? COMPACT_SHELL_PATH : SHELL_PATH;
    if (omitIdle && capabilities?.shellThreadFamilies === true) {
      path = capabilities.shellOlderSettled === true ? RECENT_SHELL_PATH : DASHBOARD_SHELL_PATH;
    }
    const shell = await this.http(path);
    if (shell?.compactShell !== true) return shell;
    // Restore only fields used by navigation and nativeRevision. See NOTICE.
    requireThat(!Object.hasOwn(shell, 'ids'), 'Unexpected shell ID table.', 'incompatible');
    if (!Object.hasOwn(shell, 'threads')) shell.threads = [];
    if (!Object.hasOwn(shell, 'projects')) shell.projects = [];
    requireThat(Array.isArray(shell.threads) && Array.isArray(shell.projects), 'Unsupported compact shell.', 'incompatible');
    for (const row of shell.threads) {
      identifier(row?.id, 'native thread');
      if (!Object.hasOwn(row, 'status')) row.status = 'idle';
      if (!Object.hasOwn(row, 'activityRunStatus')) row.activityRunStatus = null;
      if (!Object.hasOwn(row, 'updatedAt')) row.updatedAt = row.settledAt ?? row.createdAt;
      if (!Object.hasOwn(row, 'lineage')) row.lineage = {};
      const lineage = row.lineage;
      requireThat(lineage && typeof lineage === 'object' && !Array.isArray(lineage),
        'Unsupported compact thread lineage.', 'incompatible');
      if (!Object.hasOwn(lineage, 'parentThreadId')) lineage.parentThreadId = null;
      if (!Object.hasOwn(lineage, 'relationshipToParent')) lineage.relationshipToParent = null;
      if (!Object.hasOwn(lineage, 'rootThreadId')) lineage.rootThreadId = row.id;
    }
    return shell;
  }
  async list(query = '', options = {}) {
    if (!this.descriptor) await this.probe();
    const localEnvironmentId = this.config.environmentId;
    if (options.pinParentLookup !== undefined) {
      const refs = pinParentRefs(options.pinParentLookup);
      requireThat(refs.every(([environment]) => environment === localEnvironmentId),
        'Pin parents must belong to this environment.');
      return {livePinParents: livePinParents(await this.browseShell(true), refs, localEnvironmentId)};
    }
    const sourceThreadId = options.includeThreadId ? identifier(options.includeThreadId) : undefined;
    const exact = options.threadId && options.serverSearch !== true &&
      (sourceThreadId === undefined || sourceThreadId === options.threadId);
    // Keep inclusive lists, search, Pins and explicit expansions complete.
    // Doctor uses the same lightweight read as the launcher's first page.
    const doctor = options.limit === 1 && options.lifecycle === 'all' && options.includeChildren === undefined;
    const dashboard = (doctor || options.dashboardPriority === true && options.browsePriority === true) &&
      !options.navigationPinsOnly && !options.threadId && !options.serverSearch && !String(query).trim() &&
      !options.expanded?.length && !options.typeFilter;
    const omitIdle = dashboard && this.descriptor.capabilities?.shellThreadFamilies === true;
    let scan = this.pinParentScan;
    let matched = options.livePinParents === undefined ? [] : pinParentRefs(options.livePinParents);
    if (options.pinParentBatch !== undefined) {
      requireThat(scan && scan.token === options.pinParentBatch, 'Pin parent scan has expired.', 'stale');
      const offered = new Set(scan.batches[scan.index].map(ref => JSON.stringify(ref)));
      requireThat(matched.every(ref => offered.has(JSON.stringify(ref))), 'Unexpected pin parent result.');
      scan.live.push(...matched);
      scan.index++;
    } else {
      this.pinParentScan = scan = null;
    }
    const shell = scan?.shell ?? (exact ? await this.exactShell(options.threadId, {includeProjects:true}) : await this.browseShell(omitIdle));
    requireThat(Array.isArray(shell?.threads), 'Unsupported T3 shell.', 'incompatible');
    if (!scan && options.resolvePinParents === true && options.livePinParents === undefined) {
      const batches = linkedPinParents(shell, localEnvironmentId);
      if (batches.length) scan = {shell, batches, index:0, live:[]};
    }
    if (scan) {
      if (scan.index < scan.batches.length) {
        this.pinParentSequence = (this.pinParentSequence ?? 0) + 1;
        scan.token = this.pinParentSequence;
        this.pinParentScan = scan;
        return {pinParents:scan.batches[scan.index], pinParentBatch:scan.token};
      }
      matched = scan.live;
      this.pinParentScan = null;
    }
    const pinContext = {localEnvironmentId, livePinParents:matched, partialChildren:omitIdle};
    let sourceThread;
    if (sourceThreadId) {
      try {
        if (omitIdle && !shell.threads.some(row => row.id === sourceThreadId)) {
          // An already attached idle child can be outside the dashboard.
          const family = await this.exactShell(sourceThreadId);
          sourceThread = threadSummary({...family, projects:shell.projects}, sourceThreadId,
            this.providerIdentities, {...pinContext, partialChildren:false}).row;
        } else {
          sourceThread = threadSummary(shell,sourceThreadId,this.providerIdentities,pinContext).row;
        }
      }
      catch (error) { if (error.code!=='unavailable') throw error; sourceThread=null; }
    }
    if (options.serverSearch === true) {
      const q = text(query,800).trim();
      requireThat(q.length >= 2 && q.length <= 200, 'Server search needs 2–200 characters.');
      await this.connect();
      const result = await this.readCall('orchestration.searchThreads',{query:q,limit:50}).promise;
      requireThat(Array.isArray(result?.matches) && result.matches.length <= 50, 'Unsupported native search result.', 'incompatible');
      const ids = new Map();
      for (const match of result.matches) {
        identifier(match.threadId,'search thread'); identifier(match.projectId,'search project');
        requireThat(!ids.has(match.threadId) || ids.get(match.threadId) === match.projectId, 'Conflicting native search identity.', 'incompatible');
        ids.set(match.threadId,match.projectId);
      }
      // Native recent-message search can omit names and delegated threads.
      // Join message hits by both IDs and retain the shell's own name matches.
      const projects = new Map(shell.projects.map(p => [p.id,p.title]));
      const nameQuery = q.toLocaleLowerCase();
      const matchIds = new Set(shell.threads.filter(t => ids.get(t.id) === t.projectId ||
        `${t.title} ${projects.get(t.projectId) ?? ''}`.toLocaleLowerCase().includes(nameQuery)).map(t => t.id));
      const projected = threadList(shell,'',
        {...options,...pinContext,providerIdentities:this.providerIdentities,activeOnly:true,lifecycle:'all',includeChildren:true}, matchIds);
      // This native API returns a capped matches array and no exhaustive/next
      // marker. Never relabel a zero or full page as a complete global search.
      return {...projected,sourceThreadId,sourceThread,machineKind:this.machineKind(),query:q,serverSearch:true,
        searchScope:'shell names and native recent message search',searchIncomplete:true};
    }
    return {...threadList(shell, query, { ...options, ...pinContext, recentOnly:dashboard, providerIdentities:this.providerIdentities, activeOnly: true }),sourceThreadId,sourceThread,machineKind:this.machineKind()};
  }
  cancelPreview() { ++this.previewGeneration; this.previewController?.abort(); this.previewController=null; }
  async previewThread(a) {
    identifier(a.threadId,'preview thread');
    this.cancelPreview();
    const generation=this.previewGeneration, controller=new AbortController(); this.previewController=controller;
    try {
      if (!this.descriptor) await this.probe();
      requireThat(generation===this.previewGeneration && !this.closed, 'Preview was superseded.', 'cancelled');
      const snapshot=await this.bounded(a.threadId,controller.signal);
      requireThat(generation===this.previewGeneration && !this.closed, 'Preview was superseded.', 'cancelled');
      const preview=modelView(snapshot,a.threadId,this.providerIdentities, false);
      // No watch, seen mark, socket, request offer, journal or mutation authority.
      preview.state='synchronizing'; preview.live=false; preview.historical=false; preview.revision=1;
      preview.requests=[]; preview.activeRunId=null;
      trimView(preview); trimActivity(preview.activity,preview.sequence);
      const result={threadId:a.threadId,observedAt:preview.observedAt,available:true,readOnly:true,view:preview};
      requireThat(Buffer.byteLength(JSON.stringify(result)) <= LIMIT.frame-8192, 'Preview exceeds the read-only display budget.', 'too_large');
      return result;
    } finally { if (generation===this.previewGeneration) this.previewController=null; }
  }
  async nativeDefaults(a) {
    identifier(a.projectId,'settings project');
    requireThat(['project','environment'].includes(a.scope ?? 'project'), 'Invalid native defaults scope.');
    await this.connect();
    const shell=await this.projectSnapshot();
    const config=await this.readCall('server.getConfig',{}).promise;
    if (!config.settings) config.settings=await this.readCall('server.getSettings',{}).promise;
    const report=nativeDefaultsReport(shell,config,a.projectId,a.scope ?? 'project');
    this.rememberProvider(report.providerIdentity);
    return report;
  }
  async models(threadId) {
    await this.connect();
    const p = targetThread(await this.bounded(identifier(threadId)), threadId);
    return this.modelCatalog(p);
  }
  async projects(a = {}) {
    return projectPage(await this.projectSnapshot(), a);
  }
  async launchDefaults(a) {
    identifier(a.projectId, 'project');
    await this.connect();
    requireThat(this.descriptor?.capabilities?.serverResolvedCommandContext === true,
      'Native launch defaults are unavailable on this host.', 'unsupported');
    const shell = await this.http(SHELL_PATH);
    const config = await this.readCall('server.getConfig', {}).promise;
    if (!config.settings) config.settings = await this.readCall('server.getSettings', {}).promise;
    const project = shell.projects?.find(p=>p.id===a.projectId && !p.deletedAt);
    requireThat(project, 'Selected project is unavailable.', 'stale');
    const mode=effectiveProjectSetting(config.settings,project,'defaultThreadEnvMode');
    let projectFile=null;
    if (mode == null) {
      try {
        const file=await this.readCall('projects.readFile', {cwd:project.workspaceRoot,relativePath:'t3.json',allowMissing:true}).promise;
        if (file.exists !== false && !file.truncated) projectFile=projectFileDefaults(file.contents);
      } catch (error) {
        // Native treats a missing/invalid project file as absent. Authentication,
        // transport and unknown method failures must not silently pick root.
        if (!['not_found','ENOENT'].includes(error.code) && !/not found|no such file|ENOENT/iu.test(error.message ?? '')) throw error;
      }
    }
    const defaults=resolveDefaults(shell,config,a.projectId,projectFile,a.isolated===true);
    requireThat(a.workspaceMode === undefined || ['local','worktree'].includes(a.workspaceMode), 'Invalid explicit workspace mode.');
    if (a.workspaceMode) defaults.workspaceMode=a.workspaceMode;
    defaults.workspaceStrategy={type:'root'};
    if (defaults.workspaceMode==='worktree') {
      const refs=await this.readCall('vcs.listRefs',{cwd:defaults.workspaceRoot,limit:200,refKind:'local'}).promise;
      requireThat(refs?.isRepo===true && Array.isArray(refs.refs), 'Native isolated worktree needs a Git repository.', 'unsupported');
      const base=refs.refs.find(r=>r.isDefault===true && r.isRemote!==true) ?? refs.refs.find(r=>r.current===true && r.isRemote!==true);
      requireThat(base && typeof base.name==='string' && base.name.length>0,
        'Native worktree base is unavailable; choose it in T3.', 'unavailable');
      defaults.workspaceStrategy={type:'worktree',baseRef:base.name};
    }
    defaults.revision=hash(defaults);
    this.rememberProvider(defaults.catalog?.providerIdentity);
    return defaults;
  }
  async searchFiles({threadId, cwd, query}) {
    identifier(threadId, 'file search thread');
    requireThat(safePath(cwd) && !cwd.startsWith('//') && typeof query === 'string' &&
      query.isWellFormed() && query.length <= 256 && !/\s|\p{Cc}/u.test(query), 'Invalid file search.');
    const epoch = this.epoch, workspace = this.current?.workspace, projectId = this.current?.projectId;
    const attached = () => this.current?.threadId === threadId && this.current.live &&
      this.epoch === epoch && this.current.workspace === workspace && this.current.projectId === projectId && !this.closed;
    const workspaceMatches = async () => {
      const shell = await this.exactShell(threadId, {includeProjects:workspace === 'root'});
      const thread = shell.threads?.find(t => t.id === threadId && !t.deletedAt);
      const project = shell.projects?.find(p => p.id === thread?.projectId && !p.deletedAt);
      const root = thread?.worktreePath === null ? project?.workspaceRoot : thread?.worktreePath;
      return thread?.projectId === projectId && root === cwd &&
        (workspace === 'root' ? thread.worktreePath === null : workspace === cwd);
    };
    requireThat(attached(), 'File search needs the attached live conversation.', 'stale');
    requireThat(await workspaceMatches() && attached(), 'File search workspace changed.', 'stale');
    const limit = 16;
    const result = await this.readCall('projects.searchEntries', {cwd, query, limit, kind:'file'}).promise;
    requireThat(attached() && await workspaceMatches() && attached(),
      'File search workspace changed.', 'stale');
    requireThat(Array.isArray(result?.entries) && result.entries.length <= limit,
      'Invalid file search result.', 'incompatible');
    const paths = result.entries.map(entry => {
      const path = entry?.path;
      requireThat(entry?.kind === 'file' && typeof path === 'string' && path.isWellFormed() &&
        Buffer.byteLength(path) <= 4096 && !CONTROL.test(path) &&
        path.split('/').every(part => part && part !== '.' && part !== '..'), 'Invalid project file.', 'incompatible');
      return path;
    });
    return {threadId, cwd, paths};
  }
  async reviewThread(a) {
    identifier(a.threadId,'review thread');
    await this.connect();
    const shell=await this.exactShell(a.threadId, {includeProjects:true});
    const thread=shell.threads?.find(t=>t.id===a.threadId && !t.deletedAt && !t.archivedAt);
    requireThat(thread,'Native review thread is unavailable.','unavailable');
    requireThat(!a.revision || a.revision===nativeRevision(thread),'Thread changed; open its current review.','stale');
    const project=shell.projects?.find(p=>p.id===thread.projectId && !p.deletedAt);
    const cwd=thread.worktreePath ?? project?.workspaceRoot;
    requireThat(typeof cwd==='string' && cwd.startsWith('/') && Buffer.byteLength(cwd)<=4096 && !/[\x00-\x1f\x7f]/u.test(cwd),
      'Native review workspace is unavailable.','unsupported');
    const result=await this.readCall('review.getDiffPreview',{cwd}).promise;
    const fresh=await this.exactShell(thread.id);
    const current=fresh.threads?.find(t=>t.id===thread.id && !t.deletedAt && !t.archivedAt);
    requireThat(current && nativeRevision(current)===nativeRevision(thread), 'Thread changed during review; reopen it.', 'stale');
    return reviewResult(thread,project,result,{sourcePatchesOnly:a.sourcePatchesOnly === true});
  }
  async activity(threadId, cursor) {
    identifier(threadId, 'activity thread');
    if (!this.descriptor) await this.probe();
    if (cursor != null) {
      requireThat(typeof cursor === 'string' && cursor.length > 0 && Buffer.byteLength(cursor) <= 65536,
        'Invalid activity history cursor.');
      const params = new URLSearchParams({cursor, view: 'activity'});
      const page = await this.http(`/api/orchestration/threads/${encodeURIComponent(threadId)}/history?${params}`);
      requireThat(Array.isArray(page.items) && Number.isSafeInteger(page.snapshotSequence), 'Unsupported T3 activity history.', 'incompatible');
      return {threadId, observedAt: new Date().toISOString(), activity: activityPage(page.items,
        {scope:'history', sequence:page.snapshotSequence, cursor:page.nextCursor, hasMore:page.hasMoreHistory})};
    }
    const snapshot = await this.bounded(threadId);
    const projection = targetThread(snapshot, threadId);
    return {threadId, title:clip(projection.thread.title, 512).text, observedAt:new Date().toISOString(),
      activity:activityPage(projection.visibleTurnItems, {sequence:snapshot.snapshotSequence,
        cursor:snapshot.historyCursor, hasMore:snapshot.hasMoreHistory})};
  }
  async reviewItem(a) {
    identifier(a.threadId, 'review thread'); identifier(a.itemId, 'review item');
    const epoch = this.epoch;
    const offered = () => !this.closed && this.epoch === epoch && this.current?.threadId === a.threadId &&
      (this.current.items.find(row => row.sourceThreadId === a.threadId && row.itemId === a.itemId) ??
        this.current.contextRows?.find(row => row.sourceThreadId === a.threadId && row.itemId === a.itemId))
        ?.reviewRevision === a.revision;
    requireThat(typeof a.revision === 'string' && a.revision.length > 0 && offered(),
      'Select the current review item again.', 'stale');
    const {item} = await this.readCall('orchestration.getTurnItem',
      {threadId:a.threadId, itemId:a.itemId, revision:a.revision}).promise;
    requireThat(offered() && item?.threadId === a.threadId && item.id === a.itemId && item.updatedAt === a.revision,
      'The reviewed item changed.', 'stale');
    requireThat(!multiFileChange(item), WORKSPACE_REVIEW_HINT, 'unavailable');
    const plan = item.type === 'proposed_plan' && item.streaming === false && item.status === 'completed';
    const diff = item.status === 'completed' && (item.type === 'file_change' ? item.diffStr :
      item.type === 'dynamic_tool' && item.output?.diff?.truncated === false &&
      !item.output.diff.nextCursor && !item.input?.cursor && !item.input?.diffCursor &&
      !item.output.diff.omittedFileStats?.length && item.output.diff.patch);
    const content = plan ? item.markdown : diff;
    requireThat(typeof content === 'string' && content.trim() && !item.truncated && !item.diffTruncated && !item.outputOmitted &&
      !item.output?.truncated && !item.output?.diff?.truncated && !content.endsWith('… output truncated for transport'),
      'A complete settled plan or patch is unavailable.', 'unavailable');
    const result = {threadId:a.threadId, itemId:a.itemId, revision:a.revision, kind:plan ? 'plan' : 'patch', content};
    requireThat(Buffer.byteLength(JSON.stringify(result)) <= LIMIT.frame - 8192,
      'The complete review exceeds the companion frame limit.', 'too_large');
    return result;
  }
  async inspectActivity(a) {
    identifier(a.threadId, 'activity source thread'); identifier(a.itemId, 'activity item');
    requireThat(a.revision == null || typeof a.revision === 'string' && Buffer.byteLength(a.revision) <= 128,
      'Invalid activity revision.');
    // UI reads name an offered source-qualified item. A CLI read instead names
    // its exact source directly and never creates a detailed subscription.
    const epoch = this.epoch;
    const reviewed = () => !this.closed && (!a.viewThreadId || epoch === this.epoch &&
      this.current?.threadId === a.viewThreadId && this.current.activity?.items.some(item =>
        item.sourceThreadId === a.threadId && item.itemId === a.itemId && item.updatedAt === (a.revision ?? '')));
    if (a.viewThreadId) {
      identifier(a.viewThreadId, 'reviewed thread');
      requireThat(reviewed(), 'This activity page changed. Select the item again.', 'stale');
    }
    await this.connect();
    requireThat(reviewed(), 'This activity page changed. Select the item again.', 'stale');
    const read = this.readCall('orchestration.getTurnItem', {threadId:a.threadId, itemId:a.itemId,
      ...(a.revision ? {revision:a.revision} : {})});
    const signal = a.viewThreadId ? this.navigation.signal : null;
    const cancel = () => read.cancel();
    signal?.addEventListener('abort', cancel, {once:true});
    try {
      const result = await read.promise;
      requireThat(reviewed(), 'Activity inspection was cancelled because the page changed.', 'cancelled');
      requireThat(result && Object.hasOwn(result, 'item'), 'This T3 host does not support activity inspection.', 'unsupported');
      requireThat(result.item != null, 'This activity item is no longer available.', 'unavailable');
      const detail = activityDetail(result.item, a);
      requireThat(Buffer.byteLength(JSON.stringify(detail)) <= ACTIVITY_LIMIT.detailFrame, 'Activity details exceed the supported budget.', 'too_large');
      return detail;
    } catch (error) {
      if (signal?.aborted || !reviewed()) throw new Fault('cancelled', 'Activity inspection was cancelled because the page changed.');
      // Reads never acquire an uncertain mutation identity or a journal record.
      if (error instanceof Fault) throw new Fault(error.code, error.code === 'upstream_rejected'
        ? 'T3 could not read this activity item; check installed-host support or open it in full T3.' : error.message);
      throw new Fault('upstream', 'Could not inspect this activity item.');
    } finally { signal?.removeEventListener('abort', cancel); }
  }
  async modelCatalog(p) {
    const config = await this.readCall('server.getConfig', {}).promise;
    const result=catalog(config, p);this.rememberProvider(result.providerIdentity);return result;
  }
  rememberProvider(identity) {
    if (!identity) return;
    this.providerIdentityBinding=this.probeBinding();
    // Keep only narrow labels explicitly returned by an already requested
    // native catalog/defaults read. This never starts account discovery.
    this.providerIdentities.delete(identity.instanceId);
    this.providerIdentities.set(identity.instanceId,structuredClone(identity));
    while (this.providerIdentities.size > 64) this.providerIdentities.delete(this.providerIdentities.keys().next().value);
    if (this.current?.modelSelection?.instanceId === identity.instanceId) {
      this.current.providerIdentity=structuredClone(identity);this.emitView();
    }
  }
  async bounded(threadId, signal) {
    this.stats.snapshots++; this.mark('bounded-start');
    // Lossless HTTP options only: no deferWork or live-stream body omission.
    const s = restoreBoundedSnapshot(await this.http(`/api/orchestration/threads/${encodeURIComponent(threadId)}/bounded?compactTurnItems=1&dedupeBodies=1&compactIds=1`, 'GET', true, signal));
    targetThread(s, threadId);
    requireThat(Number.isSafeInteger(s.snapshotSequence), 'Missing snapshot sequence.', 'incompatible');
    this.mark('bounded-ready'); return s;
  }
  setState(state) {
    if (!this.current) return;
    this.current.state = state;
    this.current.live = state === 'live';
    this.current.historical = this.current.historical === true;
  }
  cancelNavigation() {
    ++this.epoch; this.synchronized = false;
    this.navigation.abort(); this.navigation = new AbortController();
    const subscription = this.subscription; this.subscription = null;
    subscription?.cancel();
    clearTimeout(this.refreshTimer); this.refreshTimer = null;
    this.refreshing = false; this.refreshAgain = false; this.refreshUrgent = false; this.duringRefresh = new Map();
    if (this.current?.live) { this.setState('unavailable'); this.emitView(false, true); }
  }
  async watch(threadId, transcriptCards = this.transcriptCards) {
    identifier(threadId); this.cancelNavigation();
    this.transcriptCards = transcriptCards;
    clearTimeout(this.retryTimer); this.retryTimer = null;
    const epoch = this.epoch, signal = this.navigation.signal;
    const historical = this.current?.historical === true;
    this.watchId = threadId; this.following = !historical;
    this.setState('synchronizing'); this.emitView();
    try {
      await this.connect();
      if (epoch !== this.epoch || this.closed) return null;
      const snapshot = await this.bounded(threadId, signal);
      if (epoch !== this.epoch || this.closed) return null;
      this.current = modelView(snapshot, threadId,this.providerIdentities, this.transcriptCards); this.following = true;
      this.snapshotSequence = snapshot.snapshotSequence; this.lastStreamSequence = snapshot.snapshotSequence;
      this.setState('synchronizing'); this.emitView(true, true);
      const sub = this.rpc.call('orchestration.subscribeThread', { threadId,
        afterSequence: snapshot.snapshotSequence, requestCompletionMarker: true, acceptBoundedSnapshot: true },
        item => { if (epoch === this.epoch && this.following) this.onEvent(item); });
      this.subscription = sub;
      sub.promise.catch(e => {
        if (epoch === this.epoch && !this.closed) {
          this.synchronized = false; this.setState('unavailable'); this.emitView(false, true);
          this.emit('status', {state:'unavailable',message:e.message});
        }
      });
      return { threadId };
    } catch (error) {
      if (epoch === this.epoch && !this.closed) {
        // A failed Latest must leave the historical page explicitly historical.
        this.following = !historical;
        this.setState('unavailable'); this.emitView(false, true);
      }
      throw error;
    }
  }
  emitView(full = false, urgent = false) {
    if (this.closed) return;
    this.forceSnapshot ||= full;
    if (urgent) { this.flushView(); return; }
    if (this.emitTimer) return;
    this.emitTimer = setTimeout(() => { this.emitTimer = null; this.flushView(); }, SCHEDULING.frameMs);
  }
  flushView() {
    clearTimeout(this.emitTimer); this.emitTimer = null;
    if (!this.current || this.closed) return;
    this.stats.flushes++; this.mark('flush-start');
    // One exact row serialization per flush serves budget validation and
    // comparison. Retain only the current bounded page's immutable copies.
    const rowJSON = new Map();
    trimView(this.current, rowJSON); this.stats.rowSerializations += rowJSON.size;
    trimActivity(this.current.activity, this.current.sequence);
    const {items:currentRows, ...currentMetadata} = this.current;
    const previous = this.sentView, oldRows = new Map((previous?.items ?? []).map(row => [row.key, row]));
    const nextRows = currentRows.map(row => this.sentRowJSON.get(row.key) === rowJSON.get(row) && oldRows.has(row.key)
      ? oldRows.get(row.key) : JSON.parse(rowJSON.get(row)));
    const next = {...structuredClone(currentMetadata), items:nextRows};
    const baseRevision = this.revision, revision = baseRevision + 1;
    const frameSize = (event, data) => Buffer.byteLength(JSON.stringify({v:1,environmentId:this.config.environmentId,event,data})) + 1;
    // Optional tool metadata must not displace exact messages or request
    // controls that already fit the companion-v1 frame. Explicit activity
    // reads still expose this window when the compact view cannot carry it.
    if ((next.contextRows?.length || next.pullRequests?.length || next.planSummary || next.fileSummary) && frameSize('view', {...next, revision}) > LIMIT.frame) {
      delete next.planSummary;
      delete next.fileSummary;
      delete next.contextRows;
      delete next.pullRequests;
    }
    if (next.precedingTurn && frameSize('view', {...next, revision}) > LIMIT.frame) {
      delete next.precedingTurn;
    }
    if (next.activity) {
      let total = frameSize('view', {...next, revision});
      const withoutActivityValue = total - Buffer.byteLength(JSON.stringify(next.activity));
      while (total > LIMIT.frame && next.activity.items.length) {
        next.activity.items.shift(); next.activity.limited = true; next.activity.hasMore = true;
        if (next.activity.items.length) next.activity.historyCursor = historyAnchor(next.activity.items[0], next.sequence);
        total = withoutActivityValue + Buffer.byteLength(JSON.stringify(next.activity));
      }
      if (total > LIMIT.frame) delete next.activity;
    }
    const { items, revision: ignored, ...metadata } = next;
    const nextRowJSON = new Map(currentRows.map(row => [row.key, rowJSON.get(row)]));
    const upserts = items.filter(row => nextRowJSON.get(row.key) !== this.sentRowJSON.get(row.key));
    const keys = new Set(items.map(row => row.key));
    const removed = [...oldRows.keys()].filter(key => !keys.has(key));
    let full = this.forceSnapshot || !previous || previous.threadId !== next.threadId;
    this.forceSnapshot = false;
    const metadataJSON = JSON.stringify(metadata);
    const sameOrder = previous?.items.length === items.length && items.every((row,i) => previous.items[i].key === row.key);
    if (!full && upserts.length === 0 && removed.length === 0 && sameOrder && metadataJSON === this.sentMetadataJSON) return;
    const delta = {threadId:next.threadId,baseRevision,revision,upserts,removed,order:items.map(row=>row.key),metadata};
    // Delta order/removal keys can cost more than a full bounded replacement.
    if (!full && frameSize('delta', delta) > LIMIT.frame) full = true;
    this.revision = revision; this.stats.frames++; this.mark('frame-ready',{full,rows:items.length});
    if (full) this.emit('view', { ...next, revision });
    else this.emit('delta', delta);
    this.sentView = next; this.sentRowJSON = nextRowJSON; this.sentMetadataJSON = metadataJSON;
  }
  onEvent(item) {
    if (!this.following || this.closed) return;
    this.stats.rpcEvents++;
    if (item.kind === 'synchronized') { this.mark('subscription-synchronized'); this.synchronized = true; this.retryDelay = 1000; this.setState('live'); this.emitView(false, true); return; }
    if (item.kind === 'snapshot') {
      this.synchronized = false;
      this.current = modelView(item,this.watchId,this.providerIdentities, this.transcriptCards); this.snapshotSequence = item.snapshotSequence; this.lastStreamSequence = item.snapshotSequence;
      this.setState('synchronizing'); this.emitView(true, true); return;
    }
    if (item.kind !== 'event') return;
    requireThat(Number.isSafeInteger(item.sequence), 'Missing T3 event sequence.', 'incompatible');
    if (item.sequence <= Math.max(this.snapshotSequence, this.lastStreamSequence)) return;
    this.lastStreamSequence = item.sequence;
    const event = item.event;
    requireThat(event && typeof event.type === 'string', 'Unsupported T3 stream event.', 'incompatible');
    if (event.threadId !== this.watchId) return;
    if (this.current) this.current.sequence = item.sequence;
    const payload = event.payload;
    const requestUpdate = event.type === 'turn-item.updated' &&
      ['approval_request','user_input_request','secret_request','link_request'].includes(payload?.type);
    if (event.type === 'turn-item.updated' && payload?.type) {
      // Stream items omit projected position. Preserve the position already
      // reviewed, or refresh to place a new item in canonical source order.
      if (payload.threadId != null && payload.threadId !== event.threadId) return;
      const source = r => r.sourceThreadId === this.watchId && r.itemId === payload.id;
      const index = this.current?.items.findIndex(source) ?? -1;
      const row = this.current?.items[index];
      const old = ACTIVITY_KINDS.has(payload.type) ? this.current?.activity?.items.find(source) : undefined;
      // The subagent record supplies model information during projection.
      const inline = row && (row.card || row.kind === 'proposed_plan') && row.kind === payload.type && payload.type !== 'subagent';
      const projected = prior => ({sourceThreadId:prior.sourceThreadId,
        sourceItemId:prior.itemId, position:prior.position, item:payload});
      if (inline) {
        const next = messageRow(projected(row));
        this.current.items[index] = next;
        const contextIndex = this.current.contextRows?.findIndex(source) ?? -1;
        if (contextIndex >= 0) this.current.contextRows[contextIndex] = contextExcerpt(next);
        if (this.refreshing) this.duringRefresh.set(row.key, {sequence:item.sequence, row:next});
      }
      if (old) {
        Object.assign(old, activityItem(projected(old)));
        if (this.refreshing) this.duringRefresh.set('activity:' + old.key, {sequence:item.sequence, activity:{...old}});
      }
      if (inline || old) this.emitView();
      if (inline) {
        if (requestUpdate) this.scheduleRefresh(true);
        return;
      }
    }
    // Existing visible message updates need neither a whole projection nor a snapshot read.
    if (event.type === 'message.updated' || event.type === 'turn-item.updated') {
      const row = this.current?.items.find(r => r.sourceThreadId === this.watchId &&
        (event.type === 'message.updated' ? r.messageId === payload?.id : r.itemId === payload?.id));
      if (row && !row.card && typeof (payload.text ?? payload.markdown) === 'string') {
        Object.assign(row, clip(payload.text ?? payload.markdown), { streaming: payload.streaming === true });
        // Native queued user items can acquire a run without changing item ID.
        // A provided causal field is authoritative; omission keeps prior data.
        if (Object.hasOwn(payload, 'runId')) {
          delete row.runId;
          if (payload.runId != null) { try { row.runId = identifier(payload.runId, 'run id'); } catch {} }
        }
        if (this.refreshing) this.duringRefresh.set(row.key, { sequence: item.sequence, row: {...row} });
        this.emitView(); return;
      }
      if (event.type === 'turn-item.updated' && !['user_message','assistant_message','proposed_plan','error',
        'system_notice','notification','run_interrupt_result'].includes(payload?.type) &&
        !requestUpdate && !ACTIVITY_KINDS.has(payload?.type) &&
        !['handoff','compaction','checkpoint'].includes(payload?.type)) return;
      if (event.type === 'message.updated') return; // corresponding turn item supplies canonical visibility
    } else if (!/^(thread\.|run\.|run-attempt\.|provider-thread\.|provider-session\.|provider-turn\.|subagent\.|runtime-request\.|context-transfer\.|plan.updated|checkpoint.rollback)/.test(event.type)) return;
    this.scheduleRefresh(requestUpdate || /^runtime-request\./u.test(event.type));
  }
  scheduleRefresh(urgent = false) {
    if (this.closed || !this.following) return;
    this.refreshUrgent ||= urgent;
    if (this.refreshing) { this.refreshAgain = true; return; }
    if (this.refreshTimer) {
      if (!urgent) return;
      clearTimeout(this.refreshTimer); this.refreshTimer = null;
    }
    const delay = this.refreshUrgent ? 0 : Math.max(SCHEDULING.structureMs, Math.min(SCHEDULING.refreshIntervalMs, this.nextRefreshAt - this.now()));
    this.refreshTimer = setTimeout(() => { this.refreshTimer = null; this.refresh().catch(e => { if (e.code !== 'cancelled') this.emit('status',{state:'unavailable',message:e.message}); }); }, delay);
  }
  async refresh() {
    if (this.refreshing || !this.watchId || !this.following) return;
    const epoch = this.epoch, id = this.watchId;
    const urgent = this.refreshUrgent; this.refreshUrgent = false;
    if (urgent) {this.stats.urgentRefreshes++;this.mark('request-refresh-start');}
    this.refreshing = true; this.refreshAgain = false; this.duringRefresh = new Map();
    this.nextRefreshAt = this.now() + SCHEDULING.refreshIntervalMs;
    const pendingUpdates = this.duringRefresh;
    try {
      const s = await this.bounded(id, this.navigation.signal);
      if (epoch !== this.epoch || this.closed || s.snapshotSequence < this.snapshotSequence) return;
      const next = modelView(s,id,this.providerIdentities, this.transcriptCards);
      next.state = this.synchronized ? 'live' : 'synchronizing'; next.live = next.state === 'live'; next.historical = false;
      for (const pending of pendingUpdates.values()) {
        if (pending.sequence <= s.snapshotSequence) continue;
        if (pending.activity) {
          const at = next.activity?.items.findIndex(r => r.key === pending.activity.key) ?? -1;
          if (at >= 0) { next.activity.items[at] = pending.activity; next.sequence = Math.max(next.sequence, pending.sequence); }
          continue;
        }
        const contextIndex = next.contextRows?.findIndex(r => r.key === pending.row.key) ?? -1;
        if (contextIndex >= 0) next.contextRows[contextIndex] = contextExcerpt(pending.row);
        const i = next.items.findIndex(r => r.key === pending.row.key);
        if (i >= 0) {
          next.items[i] = {...pending.row, position:next.items[i].position};
          next.sequence = Math.max(next.sequence, pending.sequence);
        }
      }
      this.current = next; this.snapshotSequence = s.snapshotSequence; this.emitView(false, urgent);
    } catch (error) {
      if (epoch === this.epoch && !this.closed) { this.setState('unavailable'); this.emitView(false, true); }
      throw error;
    } finally {
      pendingUpdates.clear();
      if (epoch === this.epoch) {
        this.refreshing = false;
        if (this.refreshAgain) this.scheduleRefresh(this.refreshUrgent);
      }
    }
  }
  async history(cursor) {
    requireThat(this.current && typeof cursor === 'string' && cursor === this.current.historyCursor,
      'History cursor changed; use Latest and try again.', 'stale');
    this.cancelNavigation();
    const id = this.current.threadId, epoch = this.epoch, signal = this.navigation.signal;
    this.watchId = id; this.following = false;
    this.current.historical = true;
    this.current.requests = []; this.current.activeRunId = null;
    this.setState('synchronizing'); this.emitView();
    try {
      // The native conversation filter drops commands, dynamic tools and
      // file changes. Use the same source cursor over the full history page.
      const params = new URLSearchParams({cursor});
      if (!this.transcriptCards) params.set('view', 'conversation');
      const page = await this.http(`/api/orchestration/threads/${encodeURIComponent(id)}/history?${params}`, 'GET', true, signal);
      requireThat(Array.isArray(page.items), 'Unsupported T3 history page.', 'incompatible');
      if (epoch !== this.epoch || this.closed) return null;
      const sequence = page.snapshotSequence ?? this.current.sequence;
      delete this.current.precedingTurn;
      this.current = { ...this.current, ...pageRows(page.items, sequence, page.nextCursor, page.hasMoreHistory, HISTORY_BUDGET, undefined, this.transcriptCards),
        activity:activityPage(page.items, {scope:'history', sequence, cursor:page.nextCursor, hasMore:page.hasMoreHistory}),
        sequence, observedAt: new Date().toISOString() };
      this.setState('historical'); this.emitView(); return { threadId: id };
    } catch (error) {
      if (epoch === this.epoch && !this.closed) { this.setState('unavailable'); this.emitView(false, true); }
      throw error;
    }
  }
  async threadActionResult(a, acknowledgement) {
    const accepted={...acknowledgement,threadId:a.threadId,action:a.action};
    delete accepted.nativeRevision;
    accepted.metadata={environmentId:a.environmentId,threadId:a.threadId,status:'stale'};
    // A failed read cannot revoke an authentic ACK or trigger a resend. This
    // also refreshes metadata for an explicitly reconciled durable receipt.
    try {
      const shell=await this.exactShell(a.threadId, {includeProjects:true});
      requireThat(!Number.isSafeInteger(shell.snapshotSequence) || shell.snapshotSequence>=accepted.sequence,
        'Shell has not reached the acknowledged action.', 'stale');
      const fresh=threadSummary(shell,a.threadId,this.providerIdentities);
      accepted.metadata={environmentId:a.environmentId,threadId:a.threadId,status:'fresh',...fresh};
      accepted.nativeRevision=fresh.row.inbox.nativeRevision;
    } catch { /* acceptance remains authentic; metadata remains visibly stale */ }
    return accepted;
  }
  checkImageAccess(a) {
    requireThat(this.config.allowWrites === true && this.descriptor?.capabilities?.serverResolvedCommandContext === true,
      'Host writes unavailable.', 'read_only');
    requireThat(a.environmentId === this.config.environmentId, 'Environment identity mismatch.', 'identity_mismatch');
    requireThat(this.descriptor?.capabilities?.attachmentUploads === true, 'Image uploads unavailable on this host.', 'unsupported');
  }

  imageChunk(a) {
    this.checkImageAccess(a);
    const operation = identifier(a.uploadId);
    requireThat(Number.isSafeInteger(a.sizeBytes) && a.sizeBytes > 0 && a.sizeBytes <= MAX_IMAGE_BYTES &&
      typeof a.data === 'string' && a.data.length > 0 && a.data.length <= 65536, 'Invalid image chunk.');
    const bytes = Buffer.from(a.data,'base64');
    requireThat(bytes.length > 0 && bytes.toString('base64') === a.data, 'Invalid image chunk encoding.');
    // One bounded, disposable buffer per pipe. This has no native side effect.
    if (a.offset === 0) this.imageTransfer = {operation, offset:0, buffer:Buffer.alloc(a.sizeBytes)};
    const t = this.imageTransfer;
    requireThat(t && t.operation === operation && t.buffer.length === a.sizeBytes && t.offset === a.offset &&
      t.offset + bytes.length <= t.buffer.length, 'Image transfer changed; staged bytes retained.');
    bytes.copy(t.buffer, t.offset);
    t.offset += bytes.length;
    return {offset:t.offset};
  }

  async uploadImage(a) {
    this.checkImageAccess(a);
    await this.connect();
    this.checkImageAccess(a);
    requireThat(this.journal, 'Image uploads require a private host journal.', 'configuration');
    const journal = this.journal.imageUploads();
    const id = identifier(a.id), metadata = imageMetadata(a);
    const fingerprint = hash({op:'upload-image', id, metadata, threadId:identifier(a.threadId),
      digest:a.digest, imageGeneration:identifier(a.imageGeneration)});
    requireThat(typeof a.digest === 'string' && /^[a-f0-9]{64}$/.test(a.digest), 'Invalid image digest.');
    const saved = journal.access(id, fingerprint);
    if (saved?.result) return saved.result;
    if (saved || a.reconcile === true) {
      // A recovery request can only read native evidence. It never mints or posts.
      if (!saved?.attachmentId) throw new Fault('unconfirmed', 'No minted upload in this journal. Review and clear the local operation before uploading again.', true);
      const attachmentId = saved.attachmentId;
      try {
        const asset = await this.rpc.call('assets.createUrl', {resource:{_tag:'attachment',attachmentId}}).promise;
        requireThat(typeof asset?.relativeUrl === 'string' && asset.relativeUrl.startsWith('/'), 'Invalid asset receipt.');
        journal.acknowledge(saved, {attachmentId});
        return {attachmentId};
      } catch {
        throw new Fault('unconfirmed', 'The minted image could not be verified. Inspect Recovery before starting a new upload.', true);
      }
    }
    const t = this.imageTransfer;
    requireThat(t?.operation === id && t.offset === metadata.sizeBytes && t.buffer.length === t.offset &&
      createHash('sha256').update(t.buffer).digest('hex') === a.digest, 'Incomplete or changed image bytes.');
    this.imageTransfer = null;
    // Publish the mint intent before RPC. Only the helper that won publication can mint.
    // The signed URL stays in memory. Persist its native identity before POST.
    const attemptId = randomUUID();
    const durable = journal.access(id, fingerprint, {tag:'attachments.createUploadUrl',
      payload:{commandId:id, attemptId, metadata, threadId:a.threadId, digest:a.digest, imageGeneration:a.imageGeneration}});
    if (durable.payload.attemptId !== attemptId) throw new Fault('unconfirmed','Another helper owns this upload. Reconcile its receipt.', true);
    const minted = await this.rpc.call('attachments.createUploadUrl', metadata).promise;
    const attachmentId = minted?.attachmentId;
    requireThat(validAttachmentId(attachmentId) && typeof minted.relativeUrl === 'string' &&
      /^\/api\/attachments\/upload\/[A-Za-z0-9_.-]+$/.test(minted.relativeUrl) && Number.isFinite(minted.expiresAt),
      'Invalid native image upload ticket.', 'incompatible');
    const url = new URL(minted.relativeUrl, this.config.baseUrl);
    requireThat(url.origin === new URL(this.config.baseUrl).origin && url.pathname === minted.relativeUrl, 'Invalid image upload origin.');
    journal.recordMint(durable, attachmentId);
    if (minted.expiresAt <= Date.now()) throw new Fault('expired','Image upload URL expired. The image is staged for an explicit new upload.');
    const controller = new AbortController();
    this.controllers.add(controller);
    try {
      const response = await this.fetch(url, {method:'POST', headers:{'content-type':metadata.mimeType},
        redirect:'error', body:t.buffer, signal:AbortSignal.any([controller.signal,AbortSignal.timeout(HTTP_TIMEOUT_MS)])});
      await response.body?.cancel();
      if ([400,404,410,413].includes(response.status)) throw new Fault('rejected',
        'The upload URL expired or T3 rejected the image. The staged file is available for a new upload.');
      if (response.status !== 204) throw new Fault('unconfirmed','Unexpected upload acknowledgement. Reconcile the original upload.', true);
      journal.acknowledge(durable,{attachmentId});
      return {attachmentId};
    } catch (e) {
      if (e instanceof Fault) throw e;
      throw new Fault('unconfirmed','Image upload acknowledgement lost. Reconcile the original upload.', true);
    } finally { this.controllers.delete(controller); }
  }
  async act(op, a) {
    requireThat(this.config.allowWrites === true, 'Writes are disabled in this host configuration.', 'read_only');
    requireThat(a.environmentId === this.config.environmentId, 'Environment identity mismatch.', 'identity_mismatch');
    identifier(a.id, 'operation id');
    const fingerprint = hash({op,...a});
    const old = this.receipts.get(a.id);
    requireThat(!old || old.fingerprint === fingerprint, 'An operation id cannot be reused with different content.', 'invalid_request');
    if (old?.result) return op==='thread-action' ? this.threadActionResult(a,old.result) : old.result;
    if (old?.promise) return old.promise;
    if (!old && this.receipts.size >= 128) {
      // Never evict a pending or uncertain operation's original payload.
      const disposable = [...this.receipts].find(([, r]) => r.result && !r.promise);
      requireThat(disposable, 'Too many unconfirmed operations; inspect them before sending more.', 'backpressure');
      this.receipts.delete(disposable[0]);
    }
    const receipt = old ?? { fingerprint };
    this.receipts.set(a.id, receipt);
    receipt.promise = (async () => {
      try {
        await this.connect();
        if (this.journal) {
          const saved = this.journal.access(a.id, fingerprint);
          if (saved) {
            receipt.durable = saved;
            receipt.payload = saved.payload; receipt.tag = saved.tag;
            if (saved.result) { receipt.result = acceptedResult(op, a, saved.result); return op==='thread-action' ? this.threadActionResult(a,receipt.result) : receipt.result; }
            // A prepared record can have reached T3 before a previous helper
            // died. Never infer success from current control state.
            receipt.uncertain = true;
          }
        }
        if (!receipt.payload) {
          // First dispatch uses fresh control state. An explicit same-ID retry
          // reuses the exact command, even if the original Stop/answer took effect.
          if (op === 'launch-project') {
            receipt.payload=launchProjectCommand(a,await this.launchDefaults(a));
          } else {
            if (op==='thread-action' && ['navigation-pin','navigation-unpin'].includes(a.action)) requireThat(navigationPinSupported(this.descriptor),
              'Navigation Pin requires a verified thread.tag.set server contract; this release is unsupported. Reads and native shelf pins remain available in T3.', 'unsupported');
            if (op==='thread-action' && ['pin','unpin'].includes(a.action)) requireThat(this.descriptor?.capabilities?.threadPinning===true,
              'This server does not advertise native thread pinning.', 'unsupported');
            const p = targetThread(await this.bounded(identifier(a.threadId)), a.threadId);
            if (op === 'answer') validateQuestionAnswers(a, p);
            if (op === 'thread-action') {
              const shell=await this.exactShell(a.threadId);
              receipt.payload=threadActionCommand(a,p,shell.threads?.find(t=>t.id===a.threadId));
            } else {
              const choices = op === 'select-model' || ['send', 'launch'].includes(op) && a.modelSelection !== undefined
                ? await this.modelCatalog(p) : null;
              receipt.payload = op === 'launch' ? launchCommand(a,p,this.descriptor,choices) : modelCommand(op,a,p,this.descriptor,choices);
            }
          }
          receipt.tag = ['launch','launch-project'].includes(op) ? 'orchestration.launchThread' : 'orchestration.dispatchCommand';
        }
        requireThat(!this.closed && this.rpc, 'T3 disconnected before dispatch.', 'disconnected');
        if (this.journal && !receipt.durable) {
          // Persist BEFORE network dispatch. Competing helpers converge on the
          // winner's exact payload, even if their preflight snapshots differ.
          const saved = this.journal.access(a.id, fingerprint, receipt);
          receipt.durable = saved; receipt.payload = saved.payload; receipt.tag = saved.tag;
          if (saved.result) { receipt.result = acceptedResult(op, a, saved.result); return op==='thread-action' ? this.threadActionResult(a,receipt.result) : receipt.result; }
        }
        const isLaunch=['launch','launch-project'].includes(op);
        let result, reconciledSend = false;
        if (op === 'send' && receipt.uncertain && receipt.payload.attachments?.length) {
          // A sweep can remove the pending upload before native dispatch checks its receipt.
          const {threadId,messageId,text,attachments} = receipt.payload;
          const snapshot = await this.bounded(threadId);
          const p = snapshot.projection;
          // Native claim replaces the pending IDs. Check the message ID and image metadata.
          const matches = m => m.threadId === threadId && m.text === text &&
            Array.isArray(m.attachments) && m.attachments.length === attachments.length &&
            attachments.every((image,i) => {
              const accepted = m.attachments[i];
              return accepted?.type === image.type && accepted.name === image.name &&
                accepted.mimeType === image.mimeType && accepted.sizeBytes === image.sizeBytes;
            });
          const matchesItem = ({item}) => item?.messageId === messageId &&
            item.type === 'user_message' && matches(item);
          reconciledSend = p.messages?.some(m => m?.id === messageId && m.role === 'user' && matches(m)) ||
            p.visibleTurnItems.some(matchesItem);
          if (reconciledSend) result = {sequence:snapshot.snapshotSequence};
          else {
            const visited = new Set();
            let cursor = snapshot.historyCursor;
            let complete = cursor == null && snapshot.hasMoreHistory === false;
            let contiguous = true;
            while (typeof cursor === 'string' && cursor && !visited.has(cursor) && visited.size < 32) {
              visited.add(cursor);
              const params = new URLSearchParams({cursor, throughEntryId:messageId,
                view:'conversation', detach:'1'});
              const page = await this.http(`/api/orchestration/threads/${encodeURIComponent(threadId)}/history?${params}`);
              requireThat(Array.isArray(page.items) && Number.isSafeInteger(page.snapshotSequence),
                'Unsupported T3 history page.', 'incompatible');
              if (page.items.some(matchesItem)) {
                reconciledSend = true;
                result = {sequence:page.snapshotSequence};
                break;
              }
              // A detached page can jump over history between the cursor and the target.
              contiguous &&= page.detached !== true;
              cursor = page.nextCursor;
              complete = contiguous && cursor === null && page.hasMoreHistory === false;
            }
            requireThat(reconciledSend || complete,
              'Send remains uncertain: native history is incomplete. The saved send was not replayed.', 'uncertain_send');
          }
        }
        if (isLaunch && receipt.uncertain) {
          // Explicit recovery first reconciles the persisted exact native
          // thread/message identity. No title search or duplicate redispatch.
          const payload=receipt.payload;
          const p=targetThread(await this.bounded(identifier(payload.threadId)),payload.threadId);
          const same=p.thread.projectId===payload.projectId &&
            p.thread.runtimeMode===payload.runtimeMode && p.thread.interactionMode===payload.interactionMode &&
            sameSelection(p.thread.modelSelection,payload.modelSelection) &&
            launchWorkspaceMatches(p.thread,payload.workspaceStrategy,a.workspaceRoot);
          const hasMessage=!payload.initialMessage || p.runs.some(r=>r.userMessageId===payload.initialMessage.messageId) ||
            p.visibleTurnItems.some(r=>r.item?.messageId===payload.initialMessage.messageId);
          requireThat(same && hasMessage, 'Launch remains uncertain: exact native thread/message identity is not reconciled; no launch was retried.', 'uncertain_launch');
          result={threadId:payload.threadId,reconciled:true};
        } else result ??= await this.rpc.call(receipt.tag, receipt.payload).promise;
        if (!(isLaunch ? typeof result?.threadId === 'string' && result.threadId===receipt.payload.threadId : Number.isSafeInteger(result?.sequence) && result.sequence >= 0)) throw new Fault('incompatible', 'T3 returned an unfamiliar acknowledgement; inspect the thread before another action.', true);
        let accepted = acceptedResult(op, a, isLaunch
          ? {threadId:result.threadId,...(result.reconciled?{reconciled:true}:{})}
          : {sequence:result.sequence,...(reconciledSend?{reconciled:true}:{})});
        // The shared journal keeps the first acceptance evidence for the exact command.
        // No success reaches the client until its receipt is durable too.
        // A storage failure after upstream acceptance remains retryable with
        // the original persisted payload, never with freshly derived controls.
        if (receipt.durable) {
          receipt.uncertain = true;
          accepted = this.journal.acknowledge(receipt.durable, accepted);
        }
        receipt.result = accepted;
        receipt.uncertain = false;
        delete receipt.payload;
        if (!this.closed && this.following && this.watchId === a.threadId) this.scheduleRefresh();
        return op==='thread-action' ? this.threadActionResult(a,receipt.result) : receipt.result;
      } catch (e) {
        // A fresh helper can fail authentication/connection before opening its
        // journal. Check only for prior local evidence here; never expose a
        // cached result or dispatch using an unauthenticated token's claims.
        if (!receipt.uncertain && !receipt.durable && (this.journal || this.config.journalDirectory)) {
          try {
            const journal = this.journal ?? new Journal(this.config.journalDirectory, journalScope(this.config));
            receipt.uncertain = Boolean(journal.access(a.id, fingerprint));
          } catch { receipt.uncertain = true; }
        }
        if (e.uncertain || receipt.uncertain) {
          receipt.uncertain = true;
          throw e.uncertain ? e : new Fault(e.code ?? 'disconnected', e.message, true);
        }
        this.receipts.delete(a.id);
        throw e;
      } finally { receipt.promise = null; }
    })();
    return receipt.promise;
  }
  close() {
    this.imageTransfer = null;
    this.closed = true; this.wantConnection = false; this.probeReceipt = null; this.cancelPreview(); this.cancelNavigation();
    for (const timer of [this.emitTimer,this.refreshTimer,this.retryTimer]) clearTimeout(timer);
    this.emitTimer = null; this.refreshTimer = null; this.retryTimer = null;
    this.subscription?.cancel(); this.rpc?.close(); this.rpc = null;
    for (const controller of this.controllers) controller.abort();
    this.current = null; this.sentView = null; this.sentRowJSON.clear(); this.sentMetadataJSON = null; this.duringRefresh.clear(); this.receipts.clear(); this.providerIdentities.clear();
  }
}
