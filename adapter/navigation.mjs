// Bounded thread navigation, derived only from T3's authoritative lineage.
import { childRunLive, effectiveSnoozeUntil, clip, identifier, isActiveRunStatus, LIMIT, navigationPinned, requireThat, shellRuntime } from './core.mjs';
import { lineage, providerIdentity } from './models.mjs';
import { inboxMetadata, meaningfulActivity, safePath } from './native.mjs';

export function threadType(thread) {
  const l = lineage(thread.lineage);
  if (!l) return 'unknown';
  if (l.relationshipToParent === 'subagent') return 'subagent';
  if (l.relationshipToParent === 'fork') return 'fork';
  return l.parentThreadId === null ? 'main' : 'unknown';
}

function humanRequestKind(request) {
  if (typeof request?.id !== 'string' || request.id.length === 0) return null;
  if (request.kind === 'user_input') return 'user_input';
  return ['approval', 'command', 'file-read', 'file-change', 'permission'].includes(request.kind) ? 'approval' : null;
}

function childRequestParents(threads, now) {
  const byID=new Map(threads.map(t=>[t.id,t])), pending=new Set();
  for (const t of threads) {
    // The coordinator owns child questions. Only approvals need the human.
    if (threadType(t)!=='subagent' || humanRequestKind(t.pendingRuntimeRequest) !== 'approval' ||
        t.creationSource==='provider' || !childRunLive(t) || t.settledOverride === 'settled' ||
        effectiveSnoozeUntil(t, false, now)) continue;
    const seen=new Set([t.id]); let parent=lineage(t.lineage)?.parentThreadId;
    while(parent && !seen.has(parent) && !pending.has(parent)) {
      seen.add(parent); pending.add(parent);
      const p=byID.get(parent); parent=p && threadType(p)==='subagent' ? lineage(p.lineage)?.parentThreadId : null;
    }
  }
  return pending;
}

const nativePinned = thread => typeof thread.pinnedAt === 'string' && thread.pinnedAt.length > 0;
const nestedLineage = thread => thread.lineage?.relationshipToParent === 'subagent' ||
  thread.lineage?.sideChat === true || thread.lineage?.workflowStep === true;
const nativeShelfPin = thread => nativePinned(thread) && thread.settledOverride !== 'settled' &&
  !nestedLineage(thread);
const live = thread => !thread.deletedAt && !thread.archivedAt;
const PIN_PARENT_BYTES = 16 * 1024;
const PIN_PARENT_LIMIT = LIMIT.threads;
const parentKey = (environmentId, threadId) => JSON.stringify([environmentId, threadId]);

export function pinParentRefs(value) {
  requireThat(Array.isArray(value) && value.length <= PIN_PARENT_LIMIT &&
    Buffer.byteLength(JSON.stringify(value)) <= PIN_PARENT_BYTES, 'Invalid pin parent references.');
  return value.map(ref => {
    requireThat(Array.isArray(ref) && ref.length === 2, 'Invalid pin parent reference.');
    return [identifier(ref[0], 'parent environment'), identifier(ref[1], 'parent thread')];
  });
}

function delegatedParent(thread) {
  if (!thread.delegatedFrom) return null;
  const {environmentId, threadId} = thread.delegatedFrom;
  try { return [identifier(environmentId), identifier(threadId)]; }
  catch { return null; }
}

export function linkedPinParents(shell, environmentId) {
  const seen = new Set(), batches = [];
  let batch = [], bytes = 2;
  for (const thread of shell.threads) {
    if (!live(thread) || !nativeShelfPin(thread)) continue;
    const ref = delegatedParent(thread);
    if (!ref || ref[0] === environmentId) continue;
    const key = parentKey(...ref);
    if (seen.has(key)) continue;
    seen.add(key);
    const size = Buffer.byteLength(key) + 1;
    if (batch.length === PIN_PARENT_LIMIT || bytes + size > PIN_PARENT_BYTES) {
      batches.push(batch);
      batch = [];
      bytes = 2;
    }
    batch.push(ref);
    bytes += size;
  }
  if (batch.length) batches.push(batch);
  return batches;
}

export function livePinParents(shell, refs, environmentId) {
  requireThat(Array.isArray(shell?.threads), 'Unsupported T3 shell.', 'incompatible');
  const ids = new Set(shell.threads.filter(live).map(thread => thread.id));
  return refs.filter(([environment, id]) => environment === environmentId && ids.has(id));
}
// T3 Code's sortPinnedThreadsByOrderKey (MIT, see NOTICE) provides shelf order.
function comparePins(left, right) {
  const leftKey = left.pinOrderKey, rightKey = right.pinOrderKey;
  if (typeof leftKey === 'string' && typeof rightKey === 'string') {
    if (leftKey === rightKey) return left.id.localeCompare(right.id);
    return leftKey < rightKey ? -1 : 1;
  }
  if (typeof leftKey === 'string') return -1;
  if (typeof rightKey === 'string') return 1;
  return (Date.parse(right.createdAt) || 0) - (Date.parse(left.createdAt) || 0) || left.id.localeCompare(right.id);
}

export function threadList(shell, query = '', options = {}, matchIds = null) {
  requireThat(Array.isArray(shell?.threads) && Array.isArray(shell?.projects), 'Unsupported T3 shell.', 'incompatible');
  const filter = options.typeFilter ?? 'all';
  requireThat(['all', 'main', 'subagents', 'forks'].includes(filter), 'Unknown thread type filter.');
  const expanded = options.expanded ?? [];
  requireThat(Array.isArray(expanded) && expanded.length <= 200, 'Too many expanded conversations.');
  expanded.forEach(id => identifier(id));
  const open = new Set(expanded);
  const projects = new Map(shell.projects.map(p => [p.id, p.title]));
  const liveThreads = shell.threads.filter(live);
  const localIds = new Set(liveThreads.map(t => t.id));
  const linkedParents = new Set((options.livePinParents ?? []).map(ref => parentKey(...ref)));
  const underParent = t => {
    const ref = delegatedParent(t);
    return ref && (ref[0] === options.localEnvironmentId
      ? localIds.has(ref[1]) : linkedParents.has(parentKey(...ref)));
  };
  const shelfPin = t => nativeShelfPin(t) && !underParent(t);
  const now = Date.now();
  const pendingChildRequests = childRequestParents(liveThreads, now);
  const snoozes = new Map();
  const snoozeFor = t => {
    if (!snoozes.has(t)) snoozes.set(t, effectiveSnoozeUntil(t, pendingChildRequests.has(t.id), now));
    return snoozes.get(t);
  };
  const pinned = t => shelfPin(t) && !snoozeFor(t);
  const q = String(query).trim().toLocaleLowerCase().slice(0, 200);
  const activeOnly = options.activeOnly === true;
  const scoped = activeOnly || options.lifecycle !== undefined;
  const lifecycle = options.lifecycle ?? (q ? 'all' : 'active');
  requireThat(['active','all','completed','failed'].includes(lifecycle), 'Unknown conversation lifecycle.');
  const cursor = options.cursor ?? 0;
  const requestedLimit = options.limit ?? (q ? LIMIT.threads : expanded.length ? 48 : 24);
  requireThat(Number.isSafeInteger(cursor) && cursor >= 0 && cursor <= 1000000, 'Invalid conversation cursor.');
  requireThat(Number.isSafeInteger(requestedLimit) && requestedLimit > 0 && requestedLimit <= LIMIT.threads, 'Invalid conversation limit.');
  const rootLimit = scoped ? Number.MAX_SAFE_INTEGER : LIMIT.threads;
  const rowLimit = scoped ? Number.MAX_SAFE_INTEGER : LIMIT.threads;
  const working = t => isActiveRunStatus(t.activityRunStatus ?? t.status) || shellRuntime(t).backgroundHolding;
  // T3 chooses its own olderSettled boundary and retains linked delegates.
  // Apply the one-week ceiling before paging, keeping live work and approvals.
  const weekAgo = now - 7 * 24 * 60 * 60 * 1000;
  const omitSettled = t => options.recentOnly && t.settledOverride === 'settled' &&
    Date.parse(t.settledAt) < weekAgo && !working(t) && !t.pendingRuntimeRequest &&
    !t.pendingBackgroundTasks?.length && !pendingChildRequests.has(t.id);
  const available = liveThreads.filter(t => !omitSettled(t) && (!scoped || options.navigationPinsOnly===true ||
    lifecycle === 'all' || lifecycle === 'active' && t.settledOverride !== 'settled' ||
    ['completed','failed'].includes(lifecycle) && (t.activityRunStatus ?? t.status) === lifecycle));
  // Count working children without loading them into the default navigation
  // tree. Only an explicit expansion/type selection/search admits those rows.
  const childCounts = new Map();
  const knownCounts = new Map();
  if (scoped) for (const t of available) {
    const parent = lineage(t.lineage)?.parentThreadId;
    if (threadType(t) === 'subagent' && parent) {
      knownCounts.set(parent, (knownCounts.get(parent) ?? 0) + 1);
      if (working(t)) childCounts.set(parent, (childCounts.get(parent) ?? 0) + 1);
    }
  }
  const eligible = available.filter(t => !scoped || options.navigationPinsOnly===true || options.includeChildren === true || threadType(t) !== 'subagent' ||
    ((q || lifecycle !== 'active' || working(t)) && (q || filter === 'subagents' || open.has(lineage(t.lineage)?.parentThreadId))));
  const all = new Map(), children = new Map();
  for (const t of eligible) {
    identifier(t.id);
    requireThat(!all.has(t.id), 'Duplicate thread identity in T3 shell.', 'incompatible');
    all.set(t.id, t);
    const l = lineage(t.lineage);
    if (threadType(t) === 'subagent' && l?.parentThreadId) {
      const list = children.get(l.parentThreadId) ?? []; list.push(t); children.set(l.parentThreadId, list);
    }
  }
  const browse = options.browsePriority === true;
  const hubTitles = new Map();
  if (browse && options.browseHubs !== undefined) {
    requireThat(Array.isArray(options.browseHubs), 'Invalid Browse hub list.');
    for (const target of options.browseHubs) {
      requireThat(Array.isArray(target) && target.length === 2, 'Invalid Browse hub.');
      const projectId = identifier(target[0], 'Browse hub project id');
      const title = identifier(target[1], 'Browse hub title');
      if (!hubTitles.has(projectId)) hubTitles.set(projectId, new Set());
      hubTitles.get(projectId).add(title);
    }
  }
  const activity = new Map(), priority = new Map();
  const activityFor = t => {
    if (!activity.has(t)) activity.set(t, meaningfulActivity(t));
    return activity.get(t);
  };
  const dashboard = browse && options.dashboardPriority === true && !options.navigationPinsOnly;
  const cutoff = now - 14 * 24 * 60 * 60 * 1000;
  const browseRank = t => {
    if (!priority.has(t)) {
      const runtime = shellRuntime(t, pendingChildRequests.has(t.id));
      const nested = nestedLineage(t) || delegatedParent(t) !== null;
      const action = !nested && t.settledOverride !== 'settled' && !snoozeFor(t) &&
        (runtime.pendingReview || pendingChildRequests.has(t.id) || humanRequestKind(t.pendingRuntimeRequest) !== null);
      const isPin = pinned(t);
      let rank;
      if (isPin && hubTitles.get(t.projectId)?.has(t.title)) {
        rank = 0;
      } else if (dashboard) {
        const at = Date.parse(activityFor(t).at || t.updatedAt);
        const running = Boolean(t.activeRunId) && ['preparing', 'starting', 'running'].includes(runtime.status);
        if (action && (running || !Number.isFinite(at) || at >= cutoff)) rank = 1;
        else if (!nested && runtime.working) rank = 2;
        else if (isPin) rank = 3;
        else if (t.settledOverride !== 'settled' && snoozeFor(t)) rank = 4;
        else rank = 5;
      } else {
        rank = isPin ? 1 : action ? 2 : t.settledOverride !== 'settled' ? 3 : 4;
      }
      priority.set(t, rank);
    }
    return priority.get(t);
  };
  const byActivity = (left, right) => activityFor(right).at.localeCompare(activityFor(left).at)
    || left.id.localeCompare(right.id);
  const order = browse
    ? (left, right) => browseRank(left) - browseRank(right)
      || (browseRank(left) === 0 || browseRank(left) === (dashboard ? 3 : 1)
        ? comparePins(left, right) : byActivity(left, right))
    : byActivity;
  const matchesType = t => filter === 'all' || threadType(t) === ({main:'main',subagents:'subagent',forks:'fork'}[filter]);
  // Filter rows before pagination without losing the lineage used for counts.
  const matches = eligible.filter(t => (matchIds === null || matchIds.has(t.id)) &&
    (!options.threadId || t.id===options.threadId) &&
    (options.navigationPinsOnly!==true || (browse ? pinned(t) : navigationPinned(t) && !snoozeFor(t))) &&
    matchesType(t) && (!q || `${t.title} ${projects.get(t.projectId) ?? ''}`.toLocaleLowerCase().includes(q)));
  // A sleeping row may be absent from the returned page. Wake clients at its
  // deadline so it can compete for the first page again.
  let nextSnoozeWakeAt = null;
  let nextWake = Infinity;
  const includeSnoozeWake = browse || options.includeChildren === true;
  if (includeSnoozeWake) for (const t of available) {
    if (options.navigationPinsOnly === true && !(browse ? shelfPin(t) : navigationPinned(t))) continue;
    const wake = snoozeFor(t);
    const at = Date.parse(wake);
    if (at < nextWake) { nextWake = at; nextSnoozeWakeAt = wake; }
  }
  const found = new Set(matches.map(t => t.id));
  const grouped = options.grouped === true && filter === 'all';
  const included = new Set(grouped ? matches.sort(order).map(t => t.id) : found);
  // Search hidden children server-side, adding their known ancestors as context.
  const searchedAncestors = new Set();
  if (grouped && q) for (const t of matches) {
    let next = t;
    while (threadType(next) === 'subagent' && !searchedAncestors.has(next.id)) {
      searchedAncestors.add(next.id);
      const parent = lineage(next.lineage)?.parentThreadId;
      if (!parent || !all.has(parent)) break;
      included.add(parent); open.add(parent); next = all.get(parent);
    }
  }
  const rank = t => ({main:0, fork:1, unknown:2, subagent:3}[threadType(t)]);
  const roots = [...included].map(id => all.get(id)).filter(t => !grouped || threadType(t) !== 'subagent' || !included.has(lineage(t.lineage)?.parentThreadId))
    .sort((a,b) => (grouped ? rank(a)-rank(b) : 0) || order(a,b));
  // Reserve room for roots before expanding children, preventing a busy
  // subagent family from crowding primary conversations out of the page.
  const chosenRoots = roots.slice(0, rootLimit), nodes = [], visited = new Set();
  let childBudget = rowLimit - chosenRoots.length;
  let more = roots.length > chosenRoots.length;
  function add(t, depth) {
    if (visited.has(t.id)) return;
    if (nodes.length >= rowLimit) { more = true; return; }
    visited.add(t.id); nodes.push({t, depth});
    if (!grouped || !open.has(t.id)) return;
    for (const c of (children.get(t.id) ?? []).sort(order)) {
      if (!included.has(c.id) || visited.has(c.id)) continue;
      if (childBudget <= 0) { more = true; continue; }
      childBudget--; add(c, Math.min(12, depth+1));
    }
  }
  for (const t of chosenRoots) add(t, 0);
  // Classify ancestry once per ID, not once per hidden descendant. This
  // keeps a deep collapsed family linear rather than quadratic in shell size.
  const reachesCycle = new Map();
  if (grouped) for (const id of included) {
    if (visited.has(id)) continue;
    let t = all.get(id), cycle = false; const trail = new Set();
    while (t && threadType(t) === 'subagent') {
      if (reachesCycle.has(t.id)) { cycle = reachesCycle.get(t.id); break; }
      if (trail.has(t.id)) { cycle = true; break; }
      trail.add(t.id); t = all.get(lineage(t.lineage)?.parentThreadId);
    }
    for (const member of trail) reachesCycle.set(member, cycle);
    if (cycle) {
      if (nodes.length < rowLimit) { childBudget--; add(all.get(id), 0); }
      else more = true;
    }
  }
  let bytes = 0;
  const rows = [];
  const page = scoped ? nodes.slice(cursor, cursor + requestedLimit) : nodes;
  const loadedCounts = new Map();
  if (scoped) for (const {t} of page) {
    const parent = lineage(t.lineage)?.parentThreadId;
    loadedCounts.set(parent, (loadedCounts.get(parent) ?? 0) + 1);
  }
  more ||= scoped && cursor + page.length < nodes.length;
  for (const {t, depth} of page) {
    const l = lineage(t.lineage), parent = all.get(l?.parentThreadId);
    const runtime = shellRuntime(t,pendingChildRequests.has(t.id));
    const {status,...state} = runtime;
    const inbox = inboxMetadata(t,{...state,pendingChildRequest:pendingChildRequests.has(t.id),
      effectiveSnoozeUntil:snoozeFor(t),
      nativeStatus:clip(t.status,64).text,activityStatus:clip(t.activityRunStatus,64).text}, activityFor(t));
    const instanceId = t.providerInstanceId == null && t.modelSelection?.instanceId == null ? '' : identifier(t.providerInstanceId ?? t.modelSelection.instanceId,'provider instance');
    const row = { id: t.id, title: clip(t.title,512).text,
      ...(typeof t.createdAt==='string' ? {createdAt:clip(t.createdAt,64).text} : {}),
      ...(typeof t.updatedAt==='string' ? {updatedAt:clip(t.updatedAt,64).text} : {}),
      ...(delegatedParent(t) ? {delegated:true} : {}),
      ...(underParent(t) ? {delegatedUnderParent:true} : {}),
      ...(inbox ? {inbox} : {}),
      ...(t.projectId == null ? {} : { projectId: identifier(t.projectId, 'project id') }),
      project: clip(projects.get(t.projectId) ?? '',256).text,
      status: clip(status,64).text,
      model: clip(t.modelSelection?.model ?? '',256).text,
      providerInstanceId:instanceId,
      ...(instanceId ? {providerIdentity:structuredClone(options.providerIdentities?.get(instanceId) ?? providerIdentity(null,instanceId))} : {}),
      lineage: l, threadType: threadType(t), parentTitle: clip(parent?.title ?? '',512).text,
      childCount: scoped ? (q || lifecycle !== 'active' ? knownCounts : childCounts).get(t.id) ?? 0 : (children.get(t.id) ?? []).length,
      ...(scoped ? {workingChildCount: childCounts.get(t.id) ?? 0,
        ...(!options.partialChildren ? {knownChildCount: knownCounts.get(t.id) ?? 0} : {}),
        loadedChildCount: loadedCounts.get(t.id) ?? 0} : {}), depth,
      expanded: open.has(t.id), contextOnly: q !== '' && !found.has(t.id) };
    const cost = Buffer.byteLength(JSON.stringify(row));
    if (bytes+cost > 288*1024) { more = true; break; }
    rows.push(row); bytes += cost;
  }
  // Project navigation includes empty projects without loading transcript bodies.
  const inventory = []; let inventoryBytes = 0;
  const activeProjects = shell.projects.filter(project => !project.deletedAt);
  const projectIDs = new Set();
  for (const project of activeProjects) {
    identifier(project.id, 'project id');
    requireThat(!projectIDs.has(project.id), 'Duplicate native project identity.', 'incompatible');
    projectIDs.add(project.id);
    const item = {id:project.id,title:clip(project.title,512).text};
    const cost = Buffer.byteLength(JSON.stringify(item));
    if (inventory.length >= 200 || inventoryBytes + cost > 48*1024) break;
    inventory.push(item); inventoryBytes += cost;
  }
  // Paths are optional so they cannot reduce navigation coverage.
  for (const [index, item] of inventory.entries()) {
    const root = activeProjects[index].workspaceRoot;
    if (!safePath(root)) continue;
    const cost = Buffer.byteLength(JSON.stringify({workspaceRoot:root})) - 1;
    if (inventoryBytes + cost > 48*1024) continue;
    item.workspaceRoot = root; inventoryBytes += cost;
  }
  return { observedAt: new Date(now).toISOString(), more, threads: rows, navigationPinsOnly:options.navigationPinsOnly===true,
    ...(includeSnoozeWake ? {nextSnoozeWakeAt} : {}),
    projects:inventory, projectsMore:inventory.length < activeProjects.length,
    ...(scoped ? {lifecycle, cursor, limit: requestedLimit, nextCursor: cursor + rows.length < nodes.length ? cursor + rows.length : null} : {}),
    typeFilter: filter, grouped, matched: matches.length };
}

// Reuse the complete row projection, not a partial inbox overlay. Exact target
// filtering happens before pagination; family counts still use the whole shell.
export function threadSummary(shell, threadId, providerIdentities, pinContext) {
  const page = threadList(shell, '', {threadId,providerIdentities,...pinContext,lifecycle:'all',includeChildren:true,limit:1});
  requireThat(page.threads.length===1 && page.threads[0].id===threadId,
    'Affected thread metadata is unavailable.', 'unavailable');
  return {row:page.threads[0],observedAt:page.observedAt};
}
