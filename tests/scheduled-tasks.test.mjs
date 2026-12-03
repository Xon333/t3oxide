import test from 'node:test';
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtemp, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createFixture } from './rust_fixture.mjs';
import { firstScheduledTasks, scheduledTaskPage } from '../adapter/t3.mjs';
import { Rpc, connectSocket } from '../adapter/wire.mjs';

const scheduled = (id, fields = {}) => ({ id, title: 'Review releases', enabled: true,
  projectId: 'project-a', threadId: 'thread-a', schedule: { type: 'fixed_time' },
  nextRunAt: '2030-01-02T09:00:00.000Z', ...fields });

test('native task schema projects only enabled display fields and sorts dated tasks first', () => {
  const page = scheduledTaskPage({ tasks: [
    scheduled('webhook', { schedule: { type: 'webhook' }, threadId: null, nextRunAt: null }),
    scheduled('disabled', { enabled: false }),
    scheduled('fixed', { prompt: 'private prompt', webhook: { url: 'private URL' },
      blockedByPolicy: 'private policy', nextRunAt: '2030-01-02T10:00:00+02:00' }),
  ] });
  assert.deepEqual(page, { tasks: [
    { id: 'fixed', title: 'Review releases', projectId: 'project-a', threadId: 'thread-a',
      scheduleKind: 'fixed_time', nextRunAt: '2030-01-02T08:00:00.000Z', blocked: true },
    { id: 'webhook', title: 'Review releases', projectId: 'project-a', threadId: null,
      scheduleKind: 'webhook', nextRunAt: null, blocked: false },
  ], totalCount: 2, more: false });
  assert.deepEqual(scheduledTaskPage({ tasks: [] }), { tasks: [], totalCount: 0, more: false });
});

test('native task schema rejects missing fields, impossible dates and duplicate identities', () => {
  for (const result of [
    {}, { tasks: [scheduled('a', { threadId: undefined })] },
    { tasks: [scheduled('a', { nextRunAt: '2030-02-30T10:00:00Z' })] },
    { tasks: [scheduled('a', { nextRunAt: '2030-01-02' })] },
    { tasks: [scheduled('a'), scheduled('a')] },
  ]) assert.throws(() => scheduledTaskPage(result), { code: 'incompatible' });
});

test('task projection bounds counts and bytes, and reports omitted enabled rows', () => {
  const tasks = Array.from({ length: 103 }, (_, i) => scheduled(String(i)));
  const count = scheduledTaskPage({ tasks });
  assert.equal(count.tasks.length, 100);
  assert.equal(count.totalCount, tasks.length);
  assert.equal(count.more, true);
  const bytes = scheduledTaskPage({ tasks: tasks.map(task => ({
    ...task, projectId: 'p'.repeat(4096), threadId: 't'.repeat(4096),
    title: '🧪'.repeat(300),
  })) });
  assert.ok(bytes.tasks.length < 100);
  assert.ok(Buffer.byteLength(JSON.stringify(bytes.tasks)) <= 64 * 1024);
  assert.equal(bytes.more, true);
  assert.equal(Buffer.byteLength(bytes.tasks[0].title), 512);
});

class Socket extends EventTarget {
  readyState = 1;
  sent = [];
  send(frame) { this.sent.push(JSON.parse(frame)); }
  close() {}
}

test('native RPC first chunk cancels subscription and ignores later updates', async () => {
  const socket = new Socket(), rpc = new Rpc(socket);
  try {
    const read = firstScheduledTasks(rpc, new AbortController().signal);
    assert.deepEqual(socket.sent[0], { _tag: 'Request', id: '1', tag: 'scheduledTasks.subscribe',
      payload: {}, headers: [] });
    rpc.receive({ _tag: 'Chunk', requestId: '1', values: [{ tasks: [scheduled('first')] }, { tasks: [] }] });
    assert.equal((await read).tasks[0].id, 'first');
    assert.deepEqual(socket.sent.slice(1).map(frame => frame._tag), ['Ack', 'Interrupt']);
    assert.equal(rpc.pending.size, 0);
  } finally { rpc.close(); }
});

test('the installed RPC encoding for an unknown method is recognized as unsupported', async () => {
  const rpc = new Rpc(new Socket());
  try {
    const read = firstScheduledTasks(rpc, new AbortController().signal);
    rpc.receive({ _tag: 'Exit', requestId: '1', exit: { _tag: 'Failure',
      cause: [{ _tag: 'Die', defect: 'Unknown request tag: scheduledTasks.subscribe' }] } });
    await assert.rejects(read, { code: 'unsupported' });
  } finally { rpc.close(); }
});

test('aborting a quiet native stream interrupts its read', async () => {
  const abort = new AbortController();
  let cancelled = false;
  const rpc = {
    call() { return { promise: new Promise(() => {}), cancel() { cancelled = true; } }; },
  };
  const read = firstScheduledTasks(rpc, abort.signal);
  abort.abort();
  await assert.rejects(read, { code: 'cancelled' });
  assert.equal(cancelled, true);
});

test('cancellation closes a socket that has not opened', async () => {
  class ConnectingSocket extends EventTarget {
    static latest;
    constructor() { super(); ConnectingSocket.latest = this; }
    close() { this.closed = true; }
  }
  const abort = new AbortController();
  const connecting = connectSocket('ws://127.0.0.1:1/ws', () => {}, ConnectingSocket, abort.signal);
  abort.abort();
  await assert.rejects(connecting, { code: 'cancelled' });
  assert.equal(ConnectingSocket.latest.closed, true);
});

test('old native RPC failure is optional and a later conversation read still works', async () => {
  const backend = createFixture({ environmentId: 'fixture-env', baseUrl: 'http://127.0.0.1:1',
    token: 'fixture', fixture: { scheduledTasks: false } }, () => {});
  try {
    assert.equal((await backend.probe()).features.scheduledTasks, true);
    await assert.rejects(backend.scheduledTasks(), { code: 'unsupported' });
    assert.ok((await backend.list()).threads.length);
  } finally { backend.close(); }
});

test('real companion protocol serves tasks through the native fixture', async t => {
  const directory = await mkdtemp(join(tmpdir(), 't3oxide-schedule-test-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const tokenFile = join(directory, 'token');
  const configFile = join(directory, 'host.json');
  await writeFile(tokenFile, 'fixture-token', { mode: 0o600 });
  await writeFile(configFile, JSON.stringify({ environmentId: 'fixture-env',
    baseUrl: 'http://127.0.0.1:1', tokenFile, fixture: { scheduledTasks: true } }), { mode: 0o600 });
  await new Promise((resolve, reject) => {
    const child = execFile(process.execPath, ['tests/rust_fixture.mjs', '--config', configFile],
      { timeout: 8000 }, (error, stdout) => {
        if (error) return reject(error);
        try {
          const [hello, page] = stdout.trim().split('\n').map(line => JSON.parse(line));
          assert.equal(hello.result.features.scheduledTasks, true);
          assert.deepEqual(page.result.tasks.map(task => [task.id, task.nextRunAt]), [
            ['fixture-daily', '2030-01-02T09:00:00.000Z'], ['fixture-webhook', null],
          ]);
          assert.equal(page.result.more, false);
          resolve();
        } catch (error) { reject(error); }
      });
    const send = (id, op) => child.stdin.write(JSON.stringify({ v: 1, id, op, environmentId: 'fixture-env' }) + '\n');
    let output = '';
    child.stdout.on('data', data => {
      const previous = output.split('\n').length;
      output += data;
      const lines = output.split('\n').length;
      if (previous === 1 && lines === 2) send('read', 'scheduled-tasks');
      if (lines >= 3) child.stdin.end();
    });
    send('hello', 'hello');
  });
});
