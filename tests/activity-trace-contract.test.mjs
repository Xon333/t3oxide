import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { T3 } from '../adapter/t3.mjs';

const fixture = JSON.parse(readFileSync(new URL('./fixtures/loupe-activity.json', import.meta.url), 'utf8'));

function snapshot(threadId, sequence, environmentId) {
  const projection = structuredClone(fixture[threadId]);
  for (const item of projection.turnItems) item.threadId = threadId;
  if (environmentId === 'env-b' && threadId === 'root') {
    projection.turnItems.find(item => item.id === 'shell').status = 'failed';
  }
  if (sequence > 10 && threadId === 'child') {
    projection.turnItems.find(item => item.id === 'check').updatedAt = '2026-11-11T12:04:00Z';
  }
  projection.visibleTurnItems = projection.turnItems.map((item, position) => ({
    sourceThreadId: threadId, sourceItemId: item.id, position, item,
  }));
  return { snapshotSequence: sequence, projection };
}

// Exercise the companion's normal reads. Only its native HTTP and socket peers are fixtures.
function host(t, environmentId) {
  let sequence = 10;
  const subscriptions = [];
  const config = { environmentId, baseUrl: 'http://127.0.0.1:1', token: 'AUTH_FIXTURE', allowWrites: false };
  const server = new T3(config, () => {}, {
    fetch: async (url, options) => {
      if (url.pathname === '/.well-known/t3/environment') {
        return Response.json({ environmentId, serverVersion: 'fixture', orchestrationProtocolVersion: 2, capabilities: {} });
      }
      assert.equal(options.headers.Authorization, 'Bearer AUTH_FIXTURE');
      if (url.pathname === '/api/auth/websocket-ticket') return Response.json({ ticket: 'ticket-fixture' });
      const match = /^\/api\/orchestration\/threads\/(root|child)\/bounded$/.exec(url.pathname);
      assert.ok(match, `unexpected read ${url.pathname}`);
      return Response.json(snapshot(match[1], sequence, environmentId));
    },
    connectSocket: async () => ({
      close() {},
      call(tag, args, receive) {
        assert.equal(tag, 'orchestration.subscribeThread');
        subscriptions.push({ args, receive });
        return { promise: new Promise(() => {}), cancel() {} };
      },
    }),
  });
  t.after(() => server.close());
  return { server, subscriptions, advance: () => { sequence++; } };
}

test('Activity and native offers keep their source across a continuation and reconnect', async t => {
  const a = host(t, 'env-a');
  const b = host(t, 'env-b');
  for (const [peer, environmentId] of [[a, 'env-a'], [b, 'env-b']]) {
    const hello = await peer.server.probe();
    assert.equal(hello.environmentId, environmentId);
    const page = await peer.server.activity('root');
    assert.equal(page.threadId, 'root');
    assert.deepEqual(page.activity.items.map(row => [row.sourceThreadId, row.runId, row.itemId]), [
      ['root', 'first', 'timed'], ['root', 'resume', 'shell'],
    ]);
    const shell = page.activity.items[1];
    assert.equal(shell.status, environmentId === 'env-a' ? 'completed' : 'failed');
    assert.equal(shell.startedAt ?? null, null);
    assert.equal(shell.completedAt ?? null, null);
    assert.equal(shell.updatedAt, fixture.root.turnItems[1].updatedAt);
    assert.doesNotMatch(JSON.stringify(page), /OUTPUT_FIXTURE|AUTH_FIXTURE|SECRET_FIXTURE|PROMPT_FIXTURE|RESULT_FIXTURE/);
  }

  await a.server.watch('root', false);
  assert.equal(a.server.current.activeRunId, 'resume');
  assert.deepEqual(a.server.current.requests, []); // An assistant question alone creates no offer.
  assert.equal(a.server.current.items[0].text, 'Can you review the result?');
  assert.doesNotMatch(JSON.stringify(a.server.current), /OUTPUT_FIXTURE|AUTH_FIXTURE|SECRET_FIXTURE/);

  await a.server.watch('child');
  const first = a.subscriptions.at(-1);
  first.receive({ kind: 'synchronized' });
  assert.equal(a.server.current.lineage.parentThreadId, 'root');
  assert.equal(a.server.current.activeRunId, 'child-run');
  const itemSources = () => a.server.current.activity.items.map(row => [row.sourceThreadId, row.runId, row.itemId]);
  const before = itemSources();
  assert.deepEqual(before, [['child', 'child-run', 'check']]);
  const [offer] = a.server.current.requests;
  assert.equal(offer.id, 'permission');
  assert.equal(offer.supported, true);
  assert.ok(offer.revision);

  a.server.disconnected();
  assert.equal(a.server.current.live, false);
  a.advance();
  await a.server.watch('child');
  const second = a.subscriptions.at(-1);
  assert.deepEqual([first, second].map(sub => sub.args.afterSequence), [10, 11]);
  first.receive({ kind: 'synchronized' });
  assert.equal(a.server.current.live, false);
  second.receive({ kind: 'synchronized' });
  assert.equal(a.server.current.live, true);
  assert.equal(a.server.current.threadId, 'child');
  assert.equal(a.server.current.activeRunId, 'child-run');
  assert.deepEqual(itemSources(), before);
  assert.equal(a.server.current.activity.items[0].updatedAt, '2026-11-11T12:04:00Z');
  assert.deepEqual(a.server.current.requests, [offer]);
});
