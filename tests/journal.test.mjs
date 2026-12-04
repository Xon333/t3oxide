import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFile, mkdtemp, rm, chmod, readdir, writeFile, symlink, stat } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawn } from 'node:child_process';
import { closeSync } from 'node:fs';
import { Journal, journalScope } from '../adapter/journal.mjs';
import { T3 } from '../adapter/t3.mjs';
import { Fault, hash, requests } from '../adapter/core.mjs';

const scope = hash({ principal: 'fixture', environment: 'env-a' });
const action = { id: 'durable-stop', environmentId: 'env-a', threadId: 'thread-a', runId: 'run-a' };
const prepared = { tag: 'orchestration.dispatchCommand', payload: {
  type: 'run.interrupt', commandId: action.id, threadId: 'thread-a', runId: 'run-a', holdQueue: true } };
async function directory(t) {
  const root = await mkdtemp(join(tmpdir(), 't3oxide-journal-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  return join(root, 'operations-v1');
}
function backend(path, state, otherScope = scope) {
  const journal = new Journal(path, otherScope);
  const server = new T3({ environmentId: 'env-a', allowWrites: true }, () => {}, { journal });
  server.connect = async () => {};
  server.descriptor = { capabilities: { serverResolvedCommandContext: true } };
  server.bounded = async () => {
    state.reads++;
    return { projection: structuredClone(state.projection) };
  };
  server.rpc = { close() {}, call(tag, payload) {
    state.calls.push(structuredClone({ tag, payload }));
    return { promise: state.dispatch(tag, payload), cancel() {} };
  } };
  return server;
}
function state() {
  return { reads: 0, calls: [], dispatch: async () => ({ sequence: 12 }),
    projection: { thread: { id: 'thread-a' }, visibleTurnItems: [], turnItems: [], runtimeRequests: [],
      runs: [{ id: 'run-a', status: 'running' }] } };
}

test('restart replays prepared exact Stop, never derives a new run from fresh state', async t => {
  const path = await directory(t), s = state();
  let server = backend(path, s);
  s.dispatch = async () => { s.projection.runs = [{ id: 'run-b', status: 'running' }]; throw new Fault('disconnected', 'Lost acknowledgement.', true); };
  await assert.rejects(server.act('stop', action), { uncertain: true });
  server.close(); server = backend(path, s);
  s.dispatch = async () => ({ sequence: 12 });
  assert.deepEqual(await server.act('stop', action), { sequence: 12 });
  assert.equal(s.reads, 1);
  assert.deepEqual(s.calls[0], s.calls[1]);
  assert.equal(s.calls[1].payload.runId, 'run-a');
  server.close();
});

test('attachment send recovers from the second history page after its pending upload expires', async t => {
  const path = await directory(t), s = state();
  const image = {type:'image', id:'pending-1', name:'image.gif', mimeType:'image/gif', sizeBytes:35};
  const a = {id:'older-image-send', environmentId:'env-a', threadId:'thread-a',
    message:'Original caption', attachments:[image]};
  let pendingUpload = image.id, accepted;
  s.dispatch = async (_tag, payload) => {
    if (payload.attachments[0].id !== pendingUpload) throw new Fault('rejected', 'Pending upload expired.');
    accepted = {threadId:payload.threadId, messageId:payload.messageId, type:'user_message',
      text:payload.text, attachments:[{...image, id:'claimed-1'}]};
    throw new Fault('disconnected', 'Lost acknowledgement.', true);
  };
  let server = backend(path, s);
  server.descriptor.capabilities.attachmentUploads = true;
  await assert.rejects(server.act('send', a), {uncertain:true});
  server.close();

  pendingUpload = null;
  server = backend(path, s);
  t.after(() => server.close());
  server.bounded = async () => ({snapshotSequence:20, historyCursor:'older-cursor', hasMoreHistory:true,
    projection:{...s.projection, visibleTurnItems:[{item:{...accepted, messageId:'newer-message'}}]}});
  const cursors = [];
  let secondPage;
  server.http = async request => {
    const url = new URL(request, 'https://fixture.invalid');
    assert.equal(url.pathname, '/api/orchestration/threads/thread-a/history');
    const cursor = url.searchParams.get('cursor');
    cursors.push(cursor);
    assert.equal(url.searchParams.get('throughEntryId'), accepted.messageId);
    assert.equal(url.searchParams.get('detach'), '1');
    if (cursor === 'older-cursor') return {snapshotSequence:20, items:[], nextCursor:'page-2', hasMoreHistory:true};
    assert.equal(cursor, 'page-2');
    return secondPage;
  };
  for (const pagination of [
    {nextCursor:'older-cursor', hasMoreHistory:true},
    {nextCursor:null, hasMoreHistory:true},
    {nextCursor:null, hasMoreHistory:false, detached:true},
  ]) {
    secondPage = {snapshotSequence:21, items:[], ...pagination};
    await assert.rejects(server.act('send', a), {code:'uncertain_send', uncertain:true});
    assert.deepEqual(cursors.splice(0), ['older-cursor', 'page-2']);
    assert.equal(s.calls.length, 1);
    assert.equal(server.journal.access(a.id, hash({op:'send',...a})).result, undefined);
  }
  secondPage = {snapshotSequence:21, items:[{item:accepted}], nextCursor:null, hasMoreHistory:false};
  const result = await server.act('send', a);
  assert.deepEqual(result, {sequence:21, reconciled:true});
  assert.deepEqual(cursors, ['older-cursor', 'page-2']);
  assert.equal(s.calls.length, 1);
  assert.deepEqual(server.journal.access(a.id, hash({op:'send',...a})).result, result);
});

test('attachment send reconciliation keeps the first durable acceptance evidence', async t => {
  const journal = new Journal(await directory(t), scope);
  const a = { ...action, id:'image-send' };
  const fingerprint = hash(a);
  const record = journal.access(a.id, fingerprint, { tag:prepared.tag, payload:{
    type:'message.dispatch', commandId:a.id, threadId:a.threadId,
    attachments:[{id:'pending-1'}],
  } });
  assert.deepEqual(journal.acknowledge(record, {sequence:12}), {sequence:12});
  assert.deepEqual(journal.acknowledge(record, {sequence:15,reconciled:true}), {sequence:12});
  assert.deepEqual(journal.access(a.id, fingerprint).result, {sequence:12});
  assert.throws(() => journal.acknowledge(record, {sequence:15}), {code:'journal'});
});

test('durable accepted answer survives restart without redispatch or new control validation', async t => {
  const path = await directory(t), s = state();
  s.projection.turnItems = [{ id: 'question', type: 'user_input_request', requestId: 'request-a',
    questions: [{ id: 'q', header: 'Fixture', required: true }] }];
  s.projection.runtimeRequests = [{ id: 'request-a', status: 'pending', responseCapability: { type: 'live' } }];
  const a = { id: 'answer-a', environmentId: 'env-a', threadId: 'thread-a', requestId: 'request-a',
    revision: requests(s.projection)[0].revision, answers: { q: 'Original answer' } };
  let server = backend(path, s);
  const result = await server.act('answer', a);
  assert.deepEqual(result.acknowledgement, {environmentId:'env-a',threadId:'thread-a',requestId:'request-a',revision:a.revision,operationId:'answer-a'});
  server.close(); s.projection.runtimeRequests[0].status = 'resolved';
  server = backend(path, s);
  assert.deepEqual(await server.act('answer', a), result);
  assert.equal(s.calls.length, 1); assert.equal(s.reads, 1);
  for (const changes of [{ answers: { q: 'Other' } }, { requestId: 'new-request' }, { revision: 'new-revision' }, { threadId: 'other' }]) {
    await assert.rejects(server.act('answer', { ...a, ...changes }), { code: 'invalid_request' });
  }
  server.close();
});

test('unacknowledged answer retry preserves exact answers and request after helper replacement', async t => {
  const path = await directory(t), s = state();
  s.projection.turnItems = [{ id: 'question', type: 'user_input_request', requestId: 'request-a',
    questions: [{ id: 'q', header: 'Fixture', multiSelect:true, options:[{label:'Original'},{label:'answer'}] }] }];
  s.projection.runtimeRequests = [{ id: 'request-a', status: 'pending', responseCapability: { type: 'message' } }];
  const a = { id: 'answer-a', environmentId: 'env-a', threadId: 'thread-a', requestId: 'request-a',
    revision: requests(s.projection)[0].revision, answers: { q: ['Original', 'answer'] } };
  let server = backend(path, s);
  s.dispatch = async () => { s.projection.runtimeRequests[0].status = 'resolved'; throw new Fault('timeout', 'Lost ACK', true); };
  await assert.rejects(server.act('answer', a), { uncertain: true }); server.close();
  server = backend(path, s); s.dispatch = async () => ({ sequence: 12 });
  assert.deepEqual(await server.act('answer', a), { sequence: 12, acknowledgement:{environmentId:'env-a',threadId:'thread-a',requestId:'request-a',revision:a.revision,operationId:'answer-a'} });
  assert.deepEqual(s.calls[0], s.calls[1]); assert.equal(s.reads, 1); server.close();
});

test('ack journal failure cannot return success and next helper recovers original upstream receipt', async t => {
  const path = await directory(t), s = state();
  let server = backend(path, s);
  server.journal.acknowledge = () => { throw new Error('Injected disk failure'); };
  await assert.rejects(server.act('stop', action), { uncertain: true }); server.close();
  server = backend(path, s); s.projection.runs = [];
  assert.deepEqual(await server.act('stop', action), { sequence: 12 });
  assert.deepEqual(s.calls[0], s.calls[1]); server.close();
});

test('private permissions, symlinks, corrupt records and environment/account mismatch fail closed', async t => {
  const path = await directory(t), fingerprint = hash(action), journal = new Journal(path, scope);
  const record = journal.access(action.id, fingerprint, prepared);
  assert.equal((await stat(path)).mode & 0o777, 0o700);
  assert.equal((await stat(record.path)).mode & 0o777, 0o600);
  assert.throws(() => new Journal(path, hash('different account')).access(action.id, fingerprint), { code: 'identity_mismatch' });
  await chmod(record.path, 0o644);
  assert.throws(() => journal.access(action.id, fingerprint), { code: 'journal', uncertain: true });
  await chmod(record.path, 0o600);
  await writeFile(record.path, '{broken');
  assert.throws(() => journal.access(action.id, fingerprint), { code: 'journal' });
  await rm(record.path); await symlink('/dev/null', record.path);
  assert.throws(() => journal.access(action.id, fingerprint), { code: 'journal' });
  await chmod(path, 0o755);
  assert.throws(() => journal.access(action.id, fingerprint), { code: 'journal' });
});

test('full journal preserves pending and accepted IDs and permits only their exact retries', async t => {
  const path = await directory(t), journal = new Journal(path, scope, { slots: 2 });
  const first = journal.access(action.id, hash(action), prepared);
  const second = { ...prepared, payload: { ...prepared.payload, commandId: 'other' } };
  const accepted = journal.access('other', hash('other'), second);
  journal.acknowledge(accepted, { sequence: 13 });
  assert.throws(() => journal.access('third', hash('third'), { ...prepared, payload: { ...prepared.payload, commandId: 'third' } }), { code: 'backpressure' });
  assert.equal(journal.access(action.id, hash(action)).payloadHash, first.payloadHash);
  assert.deepEqual(journal.access('other', hash('other')).result, { sequence: 13 });
  assert.throws(() => journal.access('other', hash('changed')), { code: 'invalid_request' });
});

test('renewed signed session preserves principal scope; changed principal/environment/opaque token cannot inherit it', () => {
  const token = claims => Buffer.from(JSON.stringify({ v: 1, kind: 'session', sub: 'same-account', sid: 'session-a', ...claims })).toString('base64url') + '.signature';
  const config = { environmentId: 'env-a', token: token({}) };
  const original = journalScope(config);
  assert.equal(journalScope({ ...config, token: token({ sid: 'session-b', exp: 2000 }) }), original);
  assert.notEqual(journalScope({ ...config, token: token({ sub: 'other-account' }) }), original);
  assert.notEqual(journalScope({ ...config, environmentId: 'env-b' }), original);
  assert.notEqual(journalScope({ ...config, token: 'opaque-one' }), journalScope({ ...config, token: 'opaque-two' }));
});

test('parallel helper processes publish one original payload, converge on a receipt and reject conflicts', async t => {
  const path = await directory(t), fingerprint = hash(action);
  const module = new URL('../adapter/journal.mjs', import.meta.url).href;
  const source = `import { Journal } from ${JSON.stringify(module)};
    const [path,scope,fingerprint,prepared] = process.argv.slice(1);
    const journal = new Journal(path,scope);
    const record = journal.access('durable-stop',fingerprint,JSON.parse(prepared));
    journal.acknowledge(record,{sequence:12});
    console.log(JSON.stringify({payload:record.payload,result:journal.access('durable-stop',fingerprint).result}));`;
  const run = (fp, payload) => new Promise((resolve, reject) => {
    const child = spawn(process.execPath, ['--input-type=module', '-e', source, path, scope, fp, JSON.stringify(payload)]);
    let out = '', err = '';
    child.stdout.on('data', b => { out += b; }); child.stderr.on('data', b => { err += b; });
    child.on('error', reject); child.on('exit', code => resolve({ code, out, err }));
  });
  const results = await Promise.all(Array.from({ length: 8 }, (_, i) => run(fingerprint,
    { ...prepared, payload: { ...prepared.payload, runId: `preflight-${i}` } })));
  for (const result of results) assert.equal(result.code, 0, result.err);
  const payloads = results.map(r => JSON.parse(r.out));
  for (const payload of payloads) assert.deepEqual(payload, payloads[0]);
  const conflict = await run(hash('changed'), prepared);
  assert.notEqual(conflict.code, 0); assert.match(conflict.err, /different content/);
  const files = await readdir(path);
  assert.equal(files.filter(x => x.endsWith('.json')).length, 1);
  assert.equal(files.filter(x => x.endsWith('.ack')).length, 1);
  assert.ok(!files.some(x => x.startsWith('.prepare-')));
});

test('journal creation/storage failure prevents the first dispatch', async t => {
  const path = await directory(t), s = state();
  await writeFile(path, 'not a directory', { mode: 0o600 });
  const server = backend(path, s);
  await assert.rejects(server.act('stop', action), { code: 'journal' });
  assert.equal(s.calls.length, 0); server.close();
});


test('fresh-helper authentication failure preserves prior uncertainty without returning its cached success', async t => {
  const path = await directory(t), s = state();
  let server = backend(path, s);
  await server.act('stop', action); server.close();
  server = backend(path, s);
  server.connect = async () => { throw new Fault('authorization', 'Renew this host credential.'); };
  await assert.rejects(server.act('stop', action), { code: 'authorization', uncertain: true });
  assert.equal(s.calls.length, 1); server.close();
});

test('legacy thread ACK decoration cannot hide a conflicting sequence, source or action', async t => {
  const path=await directory(t),journal=new Journal(path,scope);
  for(const [index,result] of [{sequence:99},{sequence:12,threadId:'other'},{sequence:12,action:'unsettle'}].entries()){
    const id='conflicting-legacy-'+index;
    const record=journal.access(id,hash(id),{tag:'orchestration.dispatchCommand',payload:{type:'thread.settle',commandId:id,threadId:'thread-a'}});
    // Publish the old bytes directly so this checks compatibility validation,
    // rather than requiring the current writer to create invalid metadata.
    const fd=journal.directoryFd();
    try {journal.publish(record.path+'.ack',{v:1,key:record.key,scope,fingerprint:record.fingerprint,payloadHash:record.payloadHash,result},fd)}
    finally {closeSync(fd)}
    assert.throws(()=>journal.acknowledge(record,{sequence:12}),{code:'journal',uncertain:true});
  }
});

test('upload journal binds the native ID and excludes signed tickets and image bytes', async t => {
  const path = await directory(t), s = state(), server = backend(path, s);
  const bytes = Buffer.from('GIF89a-private-fixture');
  const digest = createHash('sha256').update(bytes).digest('hex');
  const a = {id:'image-operation', threadId:'thread-a', environmentId:'env-a', imageGeneration:'draft-a',
    name:'image.gif', mimeType:'image/gif', sizeBytes:bytes.length, digest};
  const ticket = '/api/attachments/upload/private-fixture-ticket';
  server.config.baseUrl = 'http://127.0.0.1:1234/';
  server.descriptor.capabilities.attachmentUploads = true;
  const uploads = server.journal.imageUploads().directory;
  const evidence = async () => Promise.all((await readdir(uploads)).map(file => readFile(join(uploads,file),'utf8')));
  s.dispatch = async (tag, metadata) => {
    assert.equal(tag,'attachments.createUploadUrl');
    assert.deepEqual(metadata,{type:'image',name:a.name,mimeType:a.mimeType,sizeBytes:a.sizeBytes});
    assert.equal(JSON.parse((await evidence())[0]).payload.commandId,a.id);
    return {attachmentId:'pending-a',expiresAt:Date.now()+60_000,relativeUrl:ticket};
  };
  let posts = 0;
  server.fetch = async (url, init) => {
    posts++;
    assert.equal(url.href, new URL(ticket,server.config.baseUrl).href);
    assert.deepEqual(init.headers, {'content-type':'image/gif'});
    assert.deepEqual(init.body,bytes);
    assert.equal(init.redirect,'error');
    assert.ok((await evidence()).some(entry => JSON.parse(entry).result?.attachmentId === 'pending-a'));
    return new Response(null,{status:204});
  };
  const chunk = {environmentId:'env-a',uploadId:a.id,sizeBytes:bytes.length,offset:0,data:bytes.toString('base64')};
  assert.throws(() => server.imageChunk({...chunk, sizeBytes:10*1024*1024+1}));
  assert.throws(() => server.imageChunk({...chunk, data:chunk.data+'!'}));
  server.imageChunk(chunk);
  await assert.rejects(server.uploadImage({...a,digest:'0'.repeat(64)}), /changed image bytes/);
  assert.equal(s.calls.length,0);
  assert.deepEqual(await server.uploadImage(a),{attachmentId:'pending-a'});
  assert.deepEqual(await server.uploadImage({...a,reconcile:true}),{attachmentId:'pending-a'});
  assert.equal(s.calls.length,1);
  assert.equal(posts,1);
  const records = (await evidence()).join('');
  assert.ok(!records.includes(ticket) && !records.includes(bytes.toString()) && !records.includes(chunk.data));
  server.close();
});

test('native upload ticket must stay on the configured relative upload route', async t => {
  const path = await directory(t), s = state(), server = backend(path, s);
  server.config.baseUrl = 'http://127.0.0.1:1234/';
  server.descriptor.capabilities.attachmentUploads = true;
  const bytes = Buffer.from('GIF89a');
  let posts = 0;
  server.fetch = async () => { posts++; };
  for (const [index,relativeUrl] of ['https://other.invalid/image','//other.invalid/image',
    '/api/attachments/upload/..','/api/attachments/upload/a?redirect=1','/api/auth/token'].entries()) {
    const id = 'mint-' + index;
    s.dispatch = async () => ({attachmentId:'pending-a',relativeUrl,expiresAt:Date.now()+1000});
    server.imageChunk({environmentId:'env-a',uploadId:id,sizeBytes:bytes.length,offset:0,data:bytes.toString('base64')});
    await assert.rejects(server.uploadImage({id,environmentId:'env-a',threadId:'thread-a',imageGeneration:'draft-a',
      name:'image.gif',mimeType:'image/gif',sizeBytes:bytes.length,digest:createHash('sha256').update(bytes).digest('hex')}), /Invalid/);
  }
  assert.equal(posts,0);
  server.close();
});
