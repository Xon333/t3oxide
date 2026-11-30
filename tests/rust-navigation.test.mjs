import test from 'node:test';
import assert from 'node:assert/strict';
import { threadList } from '../adapter/navigation.mjs';
import { T3 } from '../adapter/t3.mjs';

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
    { ...thread('keyless', 'Keyless pin'), pinnedAt: stamp, settledOverride: 'settled' },
    { ...thread('legacy-child', 'Legacy pin', 'subagent'), tags: ['t3oxide:navigation-pin'], settledOverride: 'settled' },
    { ...thread('formal-question', 'Native question', 'subagent', 'running'),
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
    ['earlier-key', 'later-key', 'keyless', 'legacy-child', 'formal-question']);
  assert.equal(result.nextCursor, 5);
  assert.equal(result.threads[4].inbox.pendingRequestType, 'user_input');
  assert.deepEqual(threadList(data, '', { ...options, navigationPinsOnly: true }).threads.map(row => row.id),
    ['earlier-key', 'later-key', 'keyless', 'legacy-child']);
});
