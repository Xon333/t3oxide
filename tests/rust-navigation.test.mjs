import test from 'node:test';
import assert from 'node:assert/strict';
import { threadList } from '../adapter/navigation.mjs';
import { T3 } from '../adapter/t3.mjs';
import { LIMIT } from '../adapter/core.mjs';

const stamp = '2026-11-02T12:00:00Z';
const thread = (id, title, relationshipToParent = null, status = 'completed') => ({
  id, title, projectId: 'project', updatedAt: stamp, status, latestRunId: `run-${id}`,
  modelSelection: { instanceId: 'provider', model: 'model' },
  lineage: { relationshipToParent, parentThreadId: relationshipToParent ? 'parent' : null, rootThreadId: 'parent' },
});
const shell = { projects: [{ id: 'project', title: 'Project' }], threads: [
  thread('parent', 'Main task'), thread('hidden', 'Needle child', 'subagent'),
  thread('running', 'Running child', 'subagent', 'running'), thread('fork', 'Separate fork', 'fork'),
] };

test('project inventory adds native roots within its existing budget', () => {
  const projects = [
    { id: 'exact', title: 'Root', workspaceRoot: '/fixture/with space' },
    { id: 'relative', title: 'Unavailable', workspaceRoot: 'relative/path' },
    ...Array.from({ length: 60 }, (_, index) => ({
      id: `p-${index}`, title: 'Project', workspaceRoot: '/' + 'x'.repeat(4095),
    })),
  ];
  const inventory = threadList({ threads: [], projects }).projects;
  assert.equal(inventory.length, projects.length);
  assert.equal(inventory[0].workspaceRoot, '/fixture/with space');
  assert.equal(Object.hasOwn(inventory[1], 'workspaceRoot'), false);
  assert.equal(Object.hasOwn(inventory.at(-1), 'workspaceRoot'), false);
  assert.ok(Buffer.byteLength(JSON.stringify(inventory)) < 50 * 1024);
});

test('inclusive summary listing exposes collapsed children without changing legacy expansion', () => {
  const options = { activeOnly: true, grouped: false, lifecycle: 'all' };
  const ordinary = threadList(shell, '', options);
  assert.deepEqual(ordinary.threads.map(t => t.id).sort(), ['fork', 'parent']);
  const inclusive = threadList(shell, '', { ...options, includeChildren: true });
  assert.deepEqual(inclusive.threads.map(t => t.id).sort(), ['fork', 'hidden', 'parent', 'running']);
  assert.equal(inclusive.threads.filter(t => t.title.includes('Needle'))[0].id, 'hidden');
  assert.equal(inclusive.threads.find(t => t.id === 'hidden').lineage.parentThreadId, 'parent');
});

test('inclusive summary listing stays bounded and preserves native type/lifecycle constraints', () => {
  const options = { activeOnly: true, grouped: false, lifecycle: 'all', includeChildren: true, limit: 2 };
  const first = threadList(shell, '', options);
  assert.equal(first.threads.length, 2);
  assert.equal(first.more, true);
  const next = threadList(shell, '', { ...options, cursor: first.nextCursor });
  assert.equal(new Set([...first.threads, ...next.threads].map(t => t.id)).size, 4);
  assert.equal(next.more, false);
  const onlyChildren = threadList(shell, '', { ...options, limit: 200, typeFilter: 'subagents' });
  assert.deepEqual(onlyChildren.threads.map(t => t.id).sort(), ['hidden', 'running']);
  const archived = structuredClone(shell);
  archived.threads[1].archivedAt = stamp;
  assert.equal(threadList(archived, '', { ...options, limit: 200 }).threads.some(t => t.id === 'hidden'), false);
});

test('inclusive list negotiates capability and reads shell only, without a transcript subscription', async () => {
  const paths = [];
  const backend = new T3({ environmentId: 'env', allowWrites: false }, () => {});
  backend.http = async path => {
    paths.push(path);
    return path === '/.well-known/t3/environment'
      ? { environmentId: 'env', serverVersion: 'fixture', orchestrationProtocolVersion: 2, capabilities: {} }
      : structuredClone(shell);
  };
  backend.connect = async () => { throw new Error('Metadata listing must not connect a WebSocket'); };
  try {
    assert.equal((await backend.probe()).features.inclusiveThreadList, true);
    const result = await backend.list('', { includeChildren: true, grouped: false, lifecycle: 'all', limit: 200 });
    assert.equal(result.threads.length, 4);
    assert.deepEqual(paths, ['/.well-known/t3/environment', '/api/orchestration/shell']);
    assert.equal(backend.watchId, null);
  } finally { backend.close(); }
});

test('compact Browse preserves revisions, lineage, old pins, requests and continuation', async t => {
  const rows = [
    { id:'parent', projectId:'project', title:'Parent', createdAt:stamp },
    { id:'pin', projectId:'project', title:'Pinned', createdAt:stamp, pinnedAt:stamp },
    { id:'child', projectId:'project', title:'Child', createdAt:stamp, status:'running',
      activeRunId:'run', activityRunStatus:'running', pendingRuntimeRequest:{id:'req', kind:'approval'},
      lineage:{relationshipToParent:'subagent',parentThreadId:'parent',rootThreadId:'parent'} },
    { id:'old', projectId:'project', title:'Old', createdAt:stamp, settledOverride:'settled',
      settledAt:'2026-11-03T12:00:00Z' },
  ];
  const plain = { projects:shell.projects, threads:rows.map(row => ({
    status:'idle', activityRunStatus:null, updatedAt:row.settledAt ?? stamp,
    lineage:{rootThreadId:row.id,parentThreadId:null,relationshipToParent:null}, ...row,
  })) };
  const backend = new T3({environmentId:'env'}, () => {});
  t.after(() => backend.close());
  backend.descriptor = {capabilities:{shellThreadFamilies:true}};
  let response = {compactShell:true, threads:rows, projects:shell.projects};
  backend.http = async path => {
    assert.equal(path, '/api/orchestration/shell?compactShell=1');
    return structuredClone(response);
  };
  const options = {browsePriority:true, lifecycle:'all', includeChildren:true, limit:2};
  for (const cursor of [0,2]) {
    const actual = await backend.list('', {...options,cursor});
    const expected = threadList(plain, '', {...options,cursor,activeOnly:true});
    assert.deepEqual(actual.threads, expected.threads);
    assert.equal(actual.nextCursor, expected.nextCursor);
    assert.equal(actual.matched, 4);
  }
  response = {compactShell:true};
  assert.deepEqual((await backend.list()).threads, []);
  response = {compactShell:true, ids:['unexpected']};
  await assert.rejects(backend.list(), {code:'incompatible'});
  response = {threads:[{id:'legacy',title:'Unknown'}], projects:[]};
  const legacy = await backend.list();
  assert.equal(legacy.threads[0].threadType, 'unknown');
  assert.equal(legacy.threads[0].inbox, undefined);
});

test('Browse and doctor request live children and cap settled delegates before paging', async t => {
  const now = Date.parse('2026-12-10T12:00:00Z');
  t.mock.method(Date, 'now', () => now);
  const week = 7 * 86400000;
  const settled = (id, age) => ({...thread(id,id), settledOverride:'settled',
    delegatedFrom:{environmentId:'peer', threadId:'root'}, settledAt:new Date(now - age).toISOString()});
  const rows = [...shell.threads, settled('boundary',week), settled('expired',week+1),
    {...settled('undated',week+1),settledAt:null},
    {...settled('approval',week+1),pendingRuntimeRequest:{id:'req',kind:'approval'}},
    {...settled('busy',week+1),activityRunStatus:'running',activeRunId:'run'},
    {...settled('waiting',week+1),pendingBackgroundTasks:[{kind:'subagent'}]}];
  const backend = new T3({environmentId:'env'}, () => {});
  t.after(() => backend.close());
  const full = '/api/orchestration/shell?compactShell=1';
  const live = full + '&omitIdleSubagents=1';
  const recent = live + '&omitOlderSettled=1';
  backend.descriptor = {capabilities:{shellThreadFamilies:true,shellOlderSettled:true}};
  let path;
  backend.http = async url => {
    path = url;
    return {compactShell:true, projects:shell.projects,
      threads:structuredClone(rows.filter(row => url === full || row.id !== 'hidden'))};
  };
  const options = {browsePriority:true, dashboardPriority:true, lifecycle:'all', includeChildren:true, limit:4};
  const first = await backend.list('',options);
  assert.equal(path,recent);
  const second = await backend.list('',{...options,cursor:first.nextCursor});
  assert.equal(path,recent);
  const result = [...first.threads,...second.threads];
  assert.deepEqual(result.map(row => row.id).sort(), ['approval','boundary','busy','fork','parent','running','undated','waiting']);
  assert.equal(second.nextCursor,null);
  assert.equal(result.find(row => row.id === 'parent').workingChildCount,1);
  assert.equal(result.find(row => row.id === 'parent').knownChildCount,undefined);
  await backend.list('',{limit:1,lifecycle:'all'});
  assert.equal(path,recent);
  const children = await backend.list('',{...options,typeFilter:'subagents'});
  assert.equal(path,full);
  assert.deepEqual(children.threads.map(row => row.id).sort(),['hidden','running']);
  assert.equal((await backend.list('Needle',options)).threads[0].id,'hidden');
  assert.equal(path,full);
  backend.descriptor.capabilities.shellOlderSettled = false;
  assert.equal((await backend.list('',options)).matched,8);
  assert.equal(path,live);
  backend.descriptor.capabilities.shellThreadFamilies = false;
  await backend.list('',options);
  assert.equal(path,'/api/orchestration/shell');
});

test('a large shell can serve doctor and Browse without expanding other response budgets', async t => {
  const backend = new T3({environmentId:'env',baseUrl:'http://127.0.0.1:1'}, () => {});
  t.after(() => backend.close());
  backend.descriptor = {capabilities:{shellThreadFamilies:true}};
  const filler = new Uint8Array(1024 * 1024).fill(32);
  const body = JSON.stringify({compactShell:true, ...shell});
  const response = bytes => new Response(new ReadableStream({
    start(controller) {
      for (let n=0; n<bytes; n+=filler.length) controller.enqueue(filler);
      controller.enqueue(Buffer.from(body));
      controller.close();
    },
  }));
  backend.fetch = async () => response(LIMIT.upstream);
  const page = await backend.list('', {limit:1, lifecycle:'all'});
  assert.equal(page.threads.length, 1);
  assert.equal(page.more, true);
  assert.ok(Buffer.byteLength(JSON.stringify(page)) < LIMIT.frame);
  await assert.rejects(backend.http('/api/orchestration/threads/a/bounded'), {code:'too_large'});
  await assert.rejects(backend.http('/api/orchestration/shell', 'GET', false), {code:'too_large'});
  backend.fetch = async () => response(LIMIT.shell);
  await assert.rejects(backend.list(), {code:'too_large',message:/conversation metadata/});
});

test('linked parents are looked up by exact identity before ranking pinned rows', async () => {
  const active = { ...thread('outside-page', 'Outside page'), archivedAt: null };
  const peerShell = { projects: shell.projects, threads: [
    active,
    { ...thread('archived-parent', 'Archived'), archivedAt: stamp },
    ...Array.from({ length: 205 }, (_, i) => ({
      ...thread(`recent-${i}`, 'Recent'), createdAt: '2026-11-03T12:00:00Z',
    })),
  ] };
  const child = (id, environmentId, threadId, pinOrderKey) => ({
    ...thread(id, id), pinnedAt: stamp, pinOrderKey,
    delegatedFrom: { environmentId, threadId, title: 'Private parent title' },
  });
  const childShell = { projects: shell.projects, threads: [
    ...Array.from({ length: 205 }, (_, i) => child(`nested-${i}`, 'peer', active.id, 'a')),
    child('archived', 'peer', 'archived-parent', 'b'),
    child('orphan', 'peer', 'missing-parent', 'c'),
    child('disabled', 'disabled', active.id, 'd'),
    { ...thread('ordinary', 'Ordinary pin'), pinnedAt: stamp, pinOrderKey: 'e' },
  ] };
  const paths = [];
  const backend = (id, data, capabilities = {}) => {
    const result = new T3({ environmentId: id, allowWrites: false }, () => {});
    result.descriptor = { capabilities };
    result.http = async path => {
      paths.push([id, path]);
      return data;
    };
    return result;
  };
  const source = backend('source', childShell);
  const peer = backend('peer', peerShell, { shellThreadFamilies: true, shellOlderSettled: true });
  try {
    const options = { browsePriority: true, navigationPinsOnly: true, resolvePinParents: true, limit: 3 };
    const normal = await peer.list('', { limit: 200 });
    assert.ok(!normal.threads.some(row => row.id === active.id));
    const challenge = await source.list('', options);
    assert.deepEqual(challenge, { pinParentBatch:1, pinParents: [
      ['peer', active.id], ['peer', 'archived-parent'], ['peer', 'missing-parent'], ['disabled', active.id],
    ] });
    await assert.rejects(peer.list('', { pinParentLookup: challenge.pinParents }), { code: 'invalid_request' });
    const matched = await peer.list('', { pinParentLookup: challenge.pinParents.slice(0, 3) });
    assert.deepEqual(matched, { livePinParents: [['peer', active.id]] });
    assert.deepEqual(paths.at(-1), ['peer', '/api/orchestration/shell?compactShell=1&omitIdleSubagents=1&omitOlderSettled=1']);
    const first = await source.list('', { ...options, ...matched, pinParentBatch:challenge.pinParentBatch });
    assert.deepEqual(first.threads.map(row => row.id), ['archived', 'orphan', 'disabled']);
    const next = await source.list('', { ...options, ...matched, cursor: first.nextCursor });
    assert.deepEqual(next.threads.map(row => row.id), ['ordinary']);
    const browse = await source.list('', { ...options, ...matched, navigationPinsOnly: false, limit: 10 });
    assert.equal(browse.threads.find(row => row.id.startsWith('nested-')).delegatedUnderParent, true);
  } finally { source.close(); peer.close(); }
});

test('multiple pin parent batches retain one snapshot and filter the last marked delegate', async () => {
  const count = 501;
  const rows = Array.from({length:count}, (_, index) => ({
    ...thread('child-' + index, 'Nested'), pinnedAt:stamp,
    delegatedFrom:{environmentId:'peer', threadId:'parent-' + index},
  }));
  rows.push({...thread('visible', 'Top level'), pinnedAt:stamp});
  const source = new T3({environmentId:'source', allowWrites:false}, () => {});
  source.descriptor = {capabilities:{}};
  let reads = 0;
  source.http = async () => { reads++; return {projects:shell.projects, threads:rows}; };
  try {
    const options = {browsePriority:true, navigationPinsOnly:true, resolvePinParents:true};
    let response = await source.list('', options), batches = 0;
    while (response.pinParents) {
      const {pinParents, pinParentBatch} = response;
      assert.ok(pinParents.length > 0 && pinParents.length <= 200);
      response = await source.list('', {...options, pinParentBatch, livePinParents:pinParents});
      batches++;
    }
    assert.ok(batches >= 3);
    assert.equal(reads, 1);
    assert.deepEqual(response.threads.map(row => row.id), ['visible']);
  } finally { source.close(); }
});

test('Pins membership is filtered in the untrimmed shell before pagination, including settled children',()=>{
  const data={projects:shell.projects,threads:Array.from({length:250},(_,i)=>thread(`recent-${i}`,'Recent'))};
  data.threads.push({...thread('old-pin','Old settled child','subagent'),settledOverride:'settled',tags:['t3oxide:navigation-pin']});
  data.threads.push({...thread('shelf-only','Native shelf'),pinnedAt:stamp});
  const pins=threadList(data,'',{activeOnly:true,navigationPinsOnly:true,limit:1});
  assert.deepEqual(pins.threads.map(t=>t.id),['old-pin']);assert.equal(pins.more,false);
  assert.equal(pins.threads[0].inbox.settled,true);assert.equal(pins.threads[0].threadType,'subagent');
  data.threads.at(-2).tags=[];
  assert.equal(threadList(data,'',{navigationPinsOnly:true,lifecycle:'all'}).threads.length,0);
});

test('Browse brings old pins and recorded questions forward before cutting a page', () => {
  const data = {
    projects: shell.projects,
    threads: Array.from({ length: 250 }, (_, i) => ({
      ...thread(`recent-${i}`, 'Recent'),
      latestRunCompletedAt: stamp,
    })),
  };
  // T3 Code Sidebar.logic.test.ts, MIT: keyed shelf entries precede keyless entries.
  data.threads.push(
    { ...thread('later-key', 'Later key'), pinnedAt: stamp, pinOrderKey: 't' },
    { ...thread('earlier-key', 'Earlier key'), pinnedAt: stamp, pinOrderKey: 'g' },
    { ...thread('keyless', 'Keyless pin'), pinnedAt: stamp },
    { ...thread('legacy-child', 'Legacy pin', 'subagent'), tags: ['t3oxide:navigation-pin'], settledOverride: 'settled' },
    { ...thread('formal-question', 'Native question', null, 'running'),
      activeRunId: 'active-run', pendingRuntimeRequest: {
        id: 'question', kind: 'user_input', blocking: false, createdAt: '2026-09-01T00:00:00Z',
      } },
    // Loupe asks-counts.json (MIT), known-01. An inferred ask stays in the project.
    { ...thread('prose-question', 'Question in prose'),
      latestVisibleMessage: { role: 'assistant', text: 'Should I run a third count-only check?' } },
    { ...thread('auth', 'Auth refresh'), pendingRuntimeRequest: { id: 'auth', kind: 'auth_refresh' } },
  );
  const options = { lifecycle: 'all', includeChildren: true, grouped: false, browsePriority: true, limit: 5 };
  const result = threadList(data, '', options);
  assert.deepEqual(result.threads.map(row => row.id),
    ['earlier-key', 'later-key', 'keyless', 'formal-question', 'recent-0']);
  assert.equal(result.nextCursor, 5);
  assert.equal(result.threads[3].inbox.pendingRequestType, 'user_input');
  assert.deepEqual(threadList(data, '', { ...options, navigationPinsOnly: true }).threads.map(row => row.id),
    ['earlier-key', 'later-key', 'keyless']);
});

test('active shelves match listed native pins before pagination and wake snoozed questions', t => {
  const wake = '2026-11-02T13:00:00Z';
  let now = Date.parse(stamp);
  t.mock.method(Date, 'now', () => now);
  const marker = { pinnedAt: stamp, pinOrderKey: 'a' };
  const question = { ...marker, snoozedAt: stamp, snoozedUntil: wake,
    pendingRuntimeRequest: { id: 'existing-question', kind: 'user_input', createdAt: stamp } };
  const data = { projects: shell.projects, threads: [
    ...Array.from({ length: 205 }, (_, i) => ({ ...thread(`child-${i}`, 'Child', 'subagent'), ...marker })),
    { ...thread('step', 'Workflow child'), ...marker,
      lineage: { parentThreadId: null, relationshipToParent: null, rootThreadId: 'step', workflowStep: true } },
    { ...thread('side-chat', 'Side chat'), ...marker, lineage: { ...shell.threads[3].lineage, sideChat: true } },
    { ...thread('archived', 'Archived'), ...marker, archivedAt: stamp },
    { ...thread('deleted', 'Deleted'), ...marker, deletedAt: stamp },
    { ...thread('settled', 'Settled'), ...marker, settledOverride: 'settled',
      pendingRuntimeRequest: { id: 'settled-approval', kind: 'approval', createdAt: stamp } },
    { ...thread('asleep', 'Sleeping pin'), ...question, pinOrderKey: '0' },
    { ...thread('sleeping-child', 'Sleeping child', 'subagent', 'waiting'), ...question, activeRunId: 'run' },
    { ...thread('parent', 'Listed parent'), ...marker, pinOrderKey: 'd' },
    { ...thread('early', 'Early wake'), ...question, pinOrderKey: 'c',
      pendingRuntimeRequest: { ...question.pendingRuntimeRequest, createdAt: '2026-11-02T12:01:00Z' } },
    { ...thread('listed', 'Listed fork', 'fork'), ...marker, pinOrderKey: 'b' },
    { ...thread('legacy', 'Compatible pin'), tags: ['t3oxide:navigation-pin'] },
  ] };
  const options = { lifecycle: 'all', includeChildren: true, browsePriority: true, limit: 2 };
  const pins = { ...options, navigationPinsOnly: true };
  const first = threadList(data, '', pins);
  assert.deepEqual(first.threads.map(row => row.id), ['listed', 'early']);
  assert.equal(first.matched, 3);
  assert.equal(first.nextSnoozeWakeAt, wake);
  assert.deepEqual(threadList(data, '', { ...pins, cursor: first.nextCursor }).threads.map(row => row.id), ['parent']);
  const browse = { ...options, dashboardPriority: true, limit: 5 };
  const rows = threadList(data, '', browse).threads;
  assert.deepEqual(rows.slice(0, 3).map(row => row.id), ['early', 'listed', 'parent']);
  assert.equal(rows.find(row => row.id === 'early').inbox.effectiveSnoozeUntil, '');
  assert.equal(rows.find(row => row.id === 'parent').inbox.pendingChildRequest, false);
  assert.equal(threadList(data, '', { ...browse, threadId: 'step' }).threads[0].lineage.workflowStep, true);
  const asleep = threadList(data, '', { ...browse, threadId: 'asleep' }).threads[0];
  assert.equal(asleep.inbox.effectiveSnoozeUntil, wake);
  assert.equal(asleep.inbox.pendingRequestId, 'existing-question');
  now = Date.parse(wake);
  assert.deepEqual(threadList(data, '', pins).threads.map(row => row.id), ['asleep', 'listed']);
  assert.equal(threadList(data, '', pins).nextSnoozeWakeAt, null);
  assert.equal(threadList(data, '', browse).threads[0].id, 'early');
  assert.ok(threadList(data, '', browse).threads.some(row => row.id === 'asleep'));
  assert.equal(threadList(data, '', { ...browse, threadId: 'parent' }).threads[0].inbox.pendingChildRequest, false);
});
