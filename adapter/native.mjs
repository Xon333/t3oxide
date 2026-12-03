// Independently authored bounded client projection over verified T3 protocol-2
// handlers. Native T3 owns projects, worktrees, runs, queues and visibility.
import { LIMIT, NAVIGATION_PIN_TAG, navigationPinned, clip, hash, identifier, isActiveRunStatus, isLiveRunStatus, requireThat, shellRuntime, text } from './core.mjs';
import { catalog, selection, sameSelection, validateChoice, providerIdentity } from './models.mjs';

const optionalID = value => value == null ? '' : identifier(value);
export const safePath = value => typeof value === 'string' && value.startsWith('/') &&
  Buffer.byteLength(value) <= 4096 && !/[\x00-\x1f\x7f]/u.test(value);

// Independent JSONC reader for the pinned native t3.json schema. It handles
// comments/trailing commas without touching quoted URLs or command strings.
// No script is imported or executed: only a validated workspace default leaves
// this boundary. Invalid files follow native parseT3ProjectFile's null result.
export function projectFileDefaults(contents) {
  if(typeof contents!=='string' || Buffer.byteLength(contents)>LIMIT.upstream)return null;
  let plain='',quoted=false,escaped=false;
  for(let i=0;i<contents.length;i++){
    const c=contents[i];
    if(quoted){plain+=c;if(escaped)escaped=false;else if(c==='\\')escaped=true;else if(c==='"')quoted=false;continue;}
    if(c==='"'){quoted=true;plain+=c;continue;}
    if(c==='/' && contents[i+1]==='/'){while(i+1<contents.length && contents[i+1]!=='\n')i++;continue;}
    if(c==='/' && contents[i+1]==='*'){
      const end=contents.indexOf('*/',i+2);if(end<0)return null;i=end+1;continue;
    }
    plain+=c;
  }
  let normalized='';quoted=false;escaped=false;
  for(let i=0;i<plain.length;i++){
    const c=plain[i];
    if(quoted){normalized+=c;if(escaped)escaped=false;else if(c==='\\')escaped=true;else if(c==='"')quoted=false;continue;}
    if(c==='"'){quoted=true;normalized+=c;continue;}
    if(c===','){let j=i+1;while(j<plain.length && /\s/u.test(plain[j]))j++;if(plain[j]==='}' || plain[j]===']')continue;}
    normalized+=c;
  }
  const object=v=>v!==null && typeof v==='object' && !Array.isArray(v);
  const nonempty=v=>typeof v==='string' && v.trim().length>0;
  let data;try{data=JSON.parse(normalized);}catch{return null;}
  if(!object(data) || data.$schema!==undefined && typeof data.$schema!=='string' ||
    data.iconPath!==undefined && (!nonempty(data.iconPath) || data.iconPath.length>512) ||
    data.defaultThreadEnvMode!==undefined && !['local','worktree'].includes(data.defaultThreadEnvMode) ||
    data.worktreeSubmodules!==undefined && !['recursive','top-level','none'].includes(data.worktreeSubmodules))return null;
  if(data.scripts!==undefined){
    if(!Array.isArray(data.scripts) || data.scripts.length>50)return null;
    for(const script of data.scripts){
      if(!object(script) || !nonempty(script.name) || !nonempty(script.command) ||
        script.icon!==undefined && !['play','test','lint','configure','build','debug'].includes(script.icon) ||
        script.previewUrl!==undefined && !nonempty(script.previewUrl))return null;
      for(const key of ['runOnWorktreeCreate','runOnSettle','async','autoOpenPreview'])if(script[key]!==undefined && typeof script[key]!=='boolean')return null;
    }
  }
  return data.defaultThreadEnvMode===undefined?{}:{defaultThreadEnvMode:data.defaultThreadEnvMode};
}

// This release's public MIT protocol-2 contract includes thread.tag.set but
// its descriptor has no tag capability bit. Unknown releases stay readable.
export function navigationPinSupported(descriptor) {
  return descriptor?.orchestrationProtocolVersion === 2 &&
    descriptor.serverVersion === '0.1.8-nightly.20261104.4179';
}

export function nativeRevision(t) {
  requireThat(typeof t.updatedAt === 'string' && Number.isFinite(Date.parse(t.updatedAt)),
    'Native thread revision is unavailable.', 'unsupported');
  return hash({id:t.id, projectId:t.projectId, updatedAt:t.updatedAt,
    worktreePath:t.worktreePath ?? null, branch:t.branch ?? null,
    settledOverride:t.settledOverride ?? null, snoozedUntil:t.snoozedUntil ?? null,
    pinnedAt:t.pinnedAt ?? null, pinOrderKey:t.pinOrderKey ?? null,
    navigationPinned:navigationPinned(t),
    activeRunId:t.activeRunId ?? null, latestRunId:t.latestRunId ?? null,
    status:t.status ?? null, activityRunStatus:t.activityRunStatus ?? null,
    pendingRuntimeRequest:t.pendingRuntimeRequest ?? null, queuedRunCount:t.queuedRunCount ?? null});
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
      syncedAt:clip(p.snapshot?.syncedAt, 64).text});
  }
  return result;
}
// A1/A2/S1/S2: shell.updatedAt also advances for token/tool and presentation
// changes. Only source events qualify unread state; native lifecycle timestamps
// (including human sends) qualify ordering. No observation time is substituted.
export function meaningfulActivity(t) {
  const stamp = value => typeof value === 'string' && Number.isFinite(Date.parse(value)) ? value : '';
  const run = optionalID(t.latestRunId), completed = stamp(t.latestRunCompletedAt);
  const events = [];
  if (run && completed && t.status === 'completed' && t.latestRunSilent !== true)
    events.push({kind:'completion',at:completed,identity:{runId:run,completedAt:completed}});
  if (t.status === 'failed' && run)
    events.push({kind:'failure',at:completed || stamp(t.latestRunStartedAt) || stamp(t.latestRunRequestedAt),
      identity:{runId:run,error:clip(t.lastError,4096).text,errorClass:clip(t.lastErrorClass,128).text,errorCode:clip(t.lastErrorCode,128).text}});
  const request = t.pendingRuntimeRequest;
  if (request?.id && request.kind !== 'auth_refresh')
    events.push({kind:'request',at:stamp(request.createdAt),identity:{id:optionalID(request.id),kind:clip(request.kind,64).text,createdAt:stamp(request.createdAt)}});
  const latest = t.latestVisibleMessage;
  // The pinned shell may omit messages entirely. While a run is active its
  // message text can be streaming, so only detail can admit a mid-run reply.
  if (latest?.role === 'assistant' && !isLiveRunStatus(t.activityRunStatus ?? t.status) && latest.id)
    events.push({kind:'reply',at:stamp(latest.updatedAt),identity:{messageId:optionalID(latest.id),content:hash(latest.text ?? '')}});
  events.sort((a,b) => Date.parse(b.at || '1970-01-01') - Date.parse(a.at || '1970-01-01') ||
    ({request:4,failure:3,reply:2,completion:1}[b.kind] - {request:4,failure:3,reply:2,completion:1}[a.kind]));
  const current = events[0];
  const dates = [stamp(t.createdAt),stamp(t.latestUserAuthoredMessageAt ?? t.latestUserMessageAt),
    stamp(t.latestRunRequestedAt),stamp(t.latestRunStartedAt),completed,...events.map(event => event.at)].filter(Boolean);
  dates.sort((a,b) => Date.parse(b)-Date.parse(a));
  return {at:dates[0] ?? '',eventAt:current?.at ?? '',generation:current ? hash({threadId:t.id,kind:current.kind,...current.identity}) : null,
    kind:current?.kind ?? null};
}
export function inboxMetadata(t, extra = {}, activity) {
  // Unknown older shells stay readable but cannot offer a revision-bound action.
  if (typeof t.updatedAt !== 'string' || !Number.isFinite(Date.parse(t.updatedAt))) return undefined;
  const latest = t.latestVisibleMessage;
  const message = latest && ['user','assistant','system'].includes(latest.role)
    ? {role:latest.role, ...clip(latest.text, 1024), updatedAt:clip(latest.updatedAt,64).text} : null;
  activity ??= meaningfulActivity(t);
  return {nativeRevision:nativeRevision(t), updatedAt:t.updatedAt,
    activityAt:activity.at, activityEventAt:activity.eventAt, activityGeneration:activity.generation, activityKind:activity.kind,
    settled:t.settledOverride === 'settled', snoozedUntil:clip(t.snoozedUntil,64).text,
    pinnedAt:clip(t.pinnedAt,64).text, pinOrderKey:clip(t.pinOrderKey,256).text,
    navigationPinned:navigationPinned(t),
    latestUserMessageAt:clip(t.latestUserAuthoredMessageAt ?? t.latestUserMessageAt,64).text,
    latestRunCompletedAt:clip(t.latestRunCompletedAt,64).text,
    latestRunRequestedAt:clip(t.latestRunRequestedAt,64).text,
    latestRunStartedAt:clip(t.latestRunStartedAt,64).text,
    ...extra, runId:optionalID(t.activeRunId ?? t.latestRunId), activeRunId:optionalID(t.activeRunId),
    pendingReview:extra.pendingReview ?? shellRuntime(t).pendingReview,
    queuedCount:Number.isSafeInteger(t.queuedRunCount) && t.queuedRunCount >= 0 ? t.queuedRunCount : -1,
    // The shell offers one pending-request summary, not a complete count/form.
    pendingRequestCount:t.pendingRuntimeRequest ? 1 : 0,
    pendingRequestId:optionalID(t.pendingRuntimeRequest?.id),
    pendingRequestType:clip(t.pendingRuntimeRequest?.kind,64).text,
    pendingRequestCreatedAt:clip(t.pendingRuntimeRequest?.createdAt,64).text,
    latestMessage:message, workspace:safePath(t.worktreePath) ? t.worktreePath : '',
    branch:clip(t.branch,512).text, pullRequests:pullRequests(t)};
}
export function projectPage(shell, a = {}) {
  requireThat(Array.isArray(shell?.projects), 'T3 did not report existing projects.', 'incompatible');
  const cursor = a.cursor ?? 0, limit = a.limit ?? 64;
  requireThat(Number.isSafeInteger(cursor) && cursor >= 0 && cursor <= 1000000 &&
    Number.isSafeInteger(limit) && limit > 0 && limit <= 200, 'Invalid project page.');
  const projects = shell.projects.filter(p => !p.deletedAt), seen = new Set();
  for (const p of projects) {
    identifier(p.id, 'project'); requireThat(!seen.has(p.id), 'Duplicate native project.', 'incompatible');
    seen.add(p.id);
  }
  let bytes = 0;
  const rows = [];
  for (const p of projects.slice(cursor, cursor + limit)) {
    requireThat(safePath(p.workspaceRoot), 'Native project root is unavailable.', 'incompatible');
    const row = {id:p.id, title:clip(p.title,512).text, workspaceRoot:p.workspaceRoot};
    const cost = Buffer.byteLength(JSON.stringify(row));
    if (bytes + cost > 192*1024) break;
    rows.push(row); bytes += cost;
  }
  const next = cursor + rows.length;
  return {projects:rows, more:next < projects.length, cursor, nextCursor:next < projects.length ? next : null};
}
export function effectiveProjectSetting(settings, p, key) {
  const overrides = settings.projectSettingsOverrides?.[p.id] ?? {};
  if (Object.hasOwn(overrides,key) && overrides[key] !== undefined) return overrides[key];
  if (!settings.projectSettingsFolded && ['defaultModelSelection','defaultThreadEnvMode'].includes(key) && p[key] != null) return p[key];
  return settings[key];
}
export function resolveDefaults(shell, config, projectId, projectFile = null, isolated = false) {
  const p = shell.projects?.find(p => p.id === projectId && !p.deletedAt);
  requireThat(p && safePath(p.workspaceRoot), 'Selected project is unavailable.', 'stale');
  const settings = config?.settings;
  requireThat(settings && Array.isArray(config.providers), 'Native new-thread settings are unavailable.', 'unsupported');
  let selected = effectiveProjectSetting(settings,p,'defaultModelSelection');
  const projectProviders = settings.projectSettingsOverrides?.[p.id]?.providerInstances ?? {};
  const enabled = provider => (projectProviders[provider.instanceId]?.enabled ?? settings.providerInstances?.[provider.instanceId]?.enabled ?? provider.enabled) !== false && provider.availability !== 'unavailable';
  if (selected == null) {
    // Matches native registry order for an unconfigured new selection. Never
    // fall back from an existing configured account/model on failure or quota.
    const provider = config.providers.find(p => enabled(p) && p.status === 'ready') ??
      config.providers.find(p => enabled(p) && p.status !== 'error');
    requireThat(provider, 'No native provider default is available; choose it in T3.', 'unavailable');
    const model = provider.models?.find(m => m.isDefault && !m.isCustom) ??
      provider.models?.find(m => !m.isCustom) ?? provider.models?.[0];
    requireThat(model, 'Native provider has no reported model default.', 'unavailable');
    selected = {instanceId:provider.instanceId, model:model.slug};
  }
  selected = selection(selected);
  const provider = config.providers.find(p => p.instanceId === selected.instanceId);
  requireThat(provider && enabled(provider), 'Configured native provider is unavailable; no account fallback was made.', 'unavailable');
  const modelCatalog = catalog(config,{thread:{id:projectId,modelSelection:selected}});
  requireThat(modelCatalog.available && modelCatalog.models.some(m => m.slug === selected.model),
    'Configured native model is unavailable; no model fallback was made.', 'unavailable');
  const runtimeMode = effectiveProjectSetting(settings,p,'defaultRuntimeMode');
  requireThat(['approval-required','auto-accept-edits','auto','full-access'].includes(runtimeMode),
    'Native runtime default is unavailable.', 'unsupported');
  let envMode = effectiveProjectSetting(settings,p,'defaultThreadEnvMode');
  const inherited = envMode == null;
  if (envMode == null) envMode = projectFile?.defaultThreadEnvMode ?? 'local';
  requireThat(['local','worktree'].includes(envMode), 'Unsupported native workspace default.', 'unsupported');
  // Native first-thread scaffold exception applies only to the environment
  // tier; an explicit project/file workspace choice still wins.
  const overridden = Object.hasOwn(settings.projectSettingsOverrides?.[p.id] ?? {}, 'defaultThreadEnvMode') ||
    !settings.projectSettingsFolded && p.defaultThreadEnvMode != null || inherited && projectFile?.defaultThreadEnvMode != null;
  const root = config.newProjectsRoot?.replace(/\/$/u,'');
  if (!overridden && envMode === 'worktree' && typeof root === 'string' &&
      p.workspaceRoot.startsWith(root+'/') && !p.workspaceRoot.slice(root.length+1).includes('/') &&
      !shell.threads?.some(t => t.projectId === p.id)) envMode = 'local';
  if (isolated) envMode = 'worktree';
  return {projectId:p.id, projectTitle:clip(p.title,512).text, workspaceRoot:p.workspaceRoot,
    modelSelection:selected, runtimeMode, interactionMode:'default', workspaceMode:envMode,
    catalog:modelCatalog};
}
// The pinned server.updateSettings patch replaces project entries and has no
// CAS/revision or operation ID. A preflight reread cannot close that race. Keep
// writes disabled until a versioned native contract supplies both concurrency
// and exact-operation recovery; never invent such an RPC or copy app storage.
export const DEFAULTS_WRITE_REASON = 'Native server.updateSettings has no revision/CAS or durable operation ID; concurrent field reset and uncertain-write reconciliation are not safe here. Use native T3 Settings.';
export function nativeDefaultsReport(shell, config, projectId, scope='project') {
  requireThat(['project','environment'].includes(scope), 'Invalid native defaults scope.');
  const project = shell.projects?.find(p => p.id === projectId && !p.deletedAt);
  requireThat(project && safePath(project.workspaceRoot), 'Selected project is unavailable.', 'stale');
  const settings = config?.settings;
  requireThat(settings && Array.isArray(config.providers), 'Native settings are unavailable.', 'unsupported');
  const overrides = settings.projectSettingsOverrides?.[project.id] ?? {};
  const keys = ['defaultModelSelection','defaultRuntimeMode','defaultThreadEnvMode'];
  const fields = keys.map(key => {
    const override = scope === 'project' && Object.hasOwn(overrides,key) && overrides[key] !== undefined;
    const legacy = scope === 'project' && !override && !settings.projectSettingsFolded &&
      ['defaultModelSelection','defaultThreadEnvMode'].includes(key) && project[key] != null;
    const value = scope === 'project' ? effectiveProjectSetting(settings,project,key) : settings[key];
    const normalize = v => key === 'defaultModelSelection' ? (v == null ? null : selection(v)) :
      v == null ? null : text(v,64);
    return {key,source:override?'project':legacy?'legacy-project':'environment',overridden:override || legacy,
      value:normalize(value),inheritedValue:normalize(settings[key])};
  });
  const stored = fields[0].value;
  const provider = stored && config.providers.find(p => p.instanceId === stored.instanceId);
  const enabled = provider && provider.enabled !== false && provider.installed !== false &&
    provider.availability !== 'unavailable' && ['ready','warning'].includes(provider.status) &&
    provider.auth?.status !== 'unauthenticated' &&
    (scope !== 'project' || (overrides.providerInstances?.[provider.instanceId]?.enabled ??
      settings.providerInstances?.[provider.instanceId]?.enabled) !== false);
  const modelAvailable = stored === null || Boolean(enabled && provider.models?.some(m => m.slug === stored.model));
  const result = {projectId:project.id,projectTitle:clip(project.title,512).text,scope,fields,
    revision:hash({projectId:project.id,scope,fields}),writeSupported:false,writeReason:DEFAULTS_WRITE_REASON,
    settingsRoute:scope==='project'?'Native T3 Settings > select this environment and project > Defaults':'Native T3 Settings > select this environment > Defaults',
    storedModelSelection:stored,modelAvailable,
    modelUnavailableReason:modelAvailable?'':'Saved native instance/model is unavailable; it remains selected and no substitute was made.',
    ...(stored?{providerIdentity:providerIdentity(provider,stored.instanceId)}:{}),desktopLocal:'unreported'};
  requireThat(Buffer.byteLength(JSON.stringify(result)) <= 64*1024, 'Native defaults exceed the display budget.', 'too_large');
  return result;
}

export function launchProjectCommand(a, defaults) {
  requireThat(a.threadId === a.newThreadId, 'New thread identity mismatch.', 'identity_mismatch');
  requireThat(a.workspaceRoot === defaults.workspaceRoot, 'Native project root changed; review the launch again.', 'stale');
  requireThat(a.projectId === defaults.projectId && a.defaultsRevision === defaults.revision,
    'Native launch defaults changed; reopen the review.', 'stale');
  const title = text(a.title,512), message = text(a.message ?? '');
  requireThat(title.trim().length > 0, 'Title must contain text.');
  const requested = a.modelSelection === undefined ? defaults.modelSelection : selection(a.modelSelection);
  // Untouched native defaults retain provider-specific options not described by
  // the UI. Edited options must be in this exact native provider's catalog.
  const next = sameSelection(requested,defaults.modelSelection) ? requested :
    validateChoice(requested,defaults.modelSelection,{...defaults.catalog,requiresNewThreadForModelChange:false});
  requireThat(a.workspaceStrategy && hash(a.workspaceStrategy) === hash(defaults.workspaceStrategy),
    'Workspace choice changed; review it before launch.', 'stale');
  return {commandId:identifier(a.id), threadId:identifier(a.newThreadId,'new thread'),
    projectId:identifier(a.projectId), title, modelSelection:next,
    runtimeMode:defaults.runtimeMode, interactionMode:defaults.interactionMode,
    workspaceStrategy:defaults.workspaceStrategy,
    ...(message.length ? {initialMessage:{messageId:identifier(a.id)+':message',text:message,attachments:[]}} : {})};
}

export function launchWorkspaceMatches(thread, strategy, root) {
  if (strategy?.type === 'root') return thread.worktreePath == null;
  if (strategy?.type === 'existing_worktree') return thread.worktreePath === strategy.worktreePath &&
    (strategy.branch == null || thread.branch === strategy.branch);
  if (strategy?.type === 'worktree') return safePath(thread.worktreePath) && thread.worktreePath !== root &&
    typeof thread.branch === 'string' && thread.branch.trim().length > 0 &&
    (strategy.branch == null || thread.branch === strategy.branch);
  return false;
}
export function threadActionCommand(a, p, shellThread) {
  requireThat(p.thread.id === a.threadId && shellThread?.id === a.threadId,
    'Native thread identity mismatch.', 'identity_mismatch');
  requireThat(a.expectedRevision === nativeRevision(shellThread), 'Thread changed; review the current item.', 'stale');
  requireThat(!p.thread.deletedAt && !p.thread.archivedAt, 'Thread is unavailable.', 'unavailable');
  const actions = new Set(['settle','unsettle','snooze','unsnooze','pin','unpin','navigation-pin','navigation-unpin']);
  requireThat(actions.has(a.action), 'Unsupported native thread action.');
  if (['settle','snooze'].includes(a.action)) {
    requireThat(!p.runtimeRequests.some(r=>r.status==='pending'), 'Answer the formal T3 request before hiding this thread.', 'blocked');
    requireThat(!p.runs.some(r=>isActiveRunStatus(r.status)), 'Active or queued work cannot be marked reviewed or snoozed here.', 'blocked');
  }
  if (['navigation-pin','navigation-unpin'].includes(a.action)) return {type:'thread.tag.set',
    commandId:identifier(a.id),threadId:identifier(a.threadId),tag:NAVIGATION_PIN_TAG,tagged:a.action==='navigation-pin'};
  const payload = {type:'thread.'+a.action,commandId:identifier(a.id),threadId:identifier(a.threadId)};
  if (['unsettle','unsnooze'].includes(a.action)) payload.reason='user';
  if (a.action === 'snooze') {
    requireThat(typeof a.until==='string' && Number.isFinite(Date.parse(a.until)) && Date.parse(a.until)>Date.now(), 'Snooze wake time must be in the future.');
    payload.snoozedUntil=a.until;
  }
  return payload;
}

export function reviewResult(t, project, result, {sourcePatchesOnly = false} = {}) {
  const workspace = t.worktreePath ?? project?.workspaceRoot;
  requireThat(safePath(workspace) && result?.cwd === workspace && Array.isArray(result.sources),
    'Native review workspace mismatch.', 'identity_mismatch');
  let budget=128*1024, truncated=result.incomplete === true || result.sources.length>8, fileBytes=0;
  const sections=[], files=[], seen=new Set();
  for (const source of result.sources.slice(0,8)) {
    requireThat(['working-tree','branch-range'].includes(source.kind) && typeof source.diff==='string',
      'Unsupported native review source.', 'incompatible');
    const value=clip(source.diff,Math.max(0,budget)); budget-=Buffer.byteLength(value.text);
    truncated ||= source.patchesDeferred === true || value.truncated || source.truncated === true || (source.files?.length ?? 0) > 400;
    sections.push({kind:source.kind,title:clip(source.title,256).text,diff:value.text,
      hash:clip(source.diffHash,128).text,truncated:value.truncated || source.truncated===true,
      completePatch:result.incomplete !== true && source.truncated === false &&
        source.patchesDeferred !== true && !value.truncated});
    for (const file of (source.files ?? []).slice(0,400)) {
      if (typeof file.path!=='string' || !file.path || Buffer.byteLength(file.path)>4096 || seen.has(file.path)) continue;
      if (files.length>=200) {truncated=true;break;}
      const row={path:file.path,additions:Number.isSafeInteger(file.additions)&&file.additions>=0?file.additions:0,
        deletions:Number.isSafeInteger(file.deletions)&&file.deletions>=0?file.deletions:0};
      const cost=Buffer.byteLength(JSON.stringify(row));
      if(fileBytes+cost>64*1024){truncated=true;continue;}
      seen.add(file.path);files.push(row);fileBytes+=cost;
    }
  }
  const review={threadId:t.id,projectId:t.projectId,revision:nativeRevision(t),workspace,
    branch:clip(t.branch,512).text,diffTruncated:truncated,
    sources:sections,files,pullRequests:pullRequests(t),generatedAt:clip(result.generatedAt,64).text};
  // Legacy clients need the combined display and its single-source Leaf flag.
  if (!sourcePatchesOnly) {
    review.diff=sections.map(s=>s.diff).join('\n');
    review.completePatch=!truncated && sections.length === 1 && sections[0].completePatch;
  }
  // JSON escaping can expand a diff sixfold. Bound the actual wire frame too,
  // leaving space for the versioned reply envelope and exact identities.
  while(Buffer.byteLength(JSON.stringify(review))>LIMIT.frame-8192 && review.diff?.length){
    review.diff=clip(review.diff,Math.floor(Buffer.byteLength(review.diff)*0.75)).text;
    review.diffTruncated=true; review.completePatch=false;
  }
  while(Buffer.byteLength(JSON.stringify(review))>LIMIT.frame-8192){
    const largest=sections.reduce((a,b)=>a.diff.length>=b.diff.length?a:b, {diff:''});
    if (!largest.diff.length) break;
    largest.diff=clip(largest.diff,Math.floor(Buffer.byteLength(largest.diff)*0.75)).text;
    largest.truncated=true; largest.completePatch=false; review.diffTruncated=true;
  }
  requireThat(Buffer.byteLength(JSON.stringify(review))<=LIMIT.frame-8192,
    'Native review metadata exceeds its wire budget.','unsupported');
  return review;
}
