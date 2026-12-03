import test from 'node:test';
import assert from 'node:assert/strict';
import { setImmediate as tick } from 'node:timers/promises';
import { T3 } from '../adapter/t3.mjs';
import { LIMIT, view, historyAnchor, identifier } from '../adapter/core.mjs';

const row = (i, text = `Row ${i}`) => ({ position:i, sourceThreadId:'thread-a', sourceItemId:`i${i}`,
  item:{id:`i${i}`,threadId:'thread-a',type:'assistant_message',messageId:`m${i}`,text} });
const snapshot = (rows, sequence=10) => ({ snapshotSequence:sequence, historyCursor:null, hasMoreHistory:false,
  projection:{ thread:{id:'thread-a',title:'Fixture'}, runs:[], runtimeRequests:[], visibleTurnItems:rows } });
test('native nested request identities remain intact beyond 256 bytes',()=>{
  const id='turn-item:runtime-request:'+('thread%253Adelegated-task%253A'.repeat(12));
  const source={...row(0),sourceItemId:id,item:{...row(0).item,id}};
  const result=view(snapshot([source]),'thread-a');
  assert.equal(result.items[0].itemId,id);
  assert.equal(JSON.parse(Buffer.from(historyAnchor(result.items[0],10),'base64url')).si,id);
  assert.throws(()=>identifier('x'.repeat(4097)),{code:'invalid_request'});
});
function backend(rows = [row(0)]) {
  const emitted = [], subscriptions = [];
  const server = new T3({baseUrl:'http://127.0.0.1:3773',environmentId:'env-a',token:'fixture'}, (event,data)=>emitted.push({event,data}));
  const rpc = { call(_tag,_args,callback) {
    let resolve, reject;
    const promise = new Promise((a,b)=>{resolve=a;reject=b;});
    const sub = {promise,callback,reject,cancel(){resolve(null);}};
    subscriptions.push(sub); return sub;
  }, close(){} };
  server.connect = async()=>{server.rpc=rpc;};
  server.bounded = async()=>snapshot(rows);
  return {server,emitted,subscriptions};
}
function update(server, i, sequence, text) {
  server.onEvent({kind:'event',sequence,event:{type:'message.updated',threadId:'thread-a',payload:{id:`m${i}`,text,streaming:true}}});
}
// This fixture follows the pinned upstream's exclusive identity-first cursor.
// It deliberately returns large complete-turn pages, as the real endpoint can.
function historySource(server, rows) {
  server.http = async path => {
    const params = new URL(path,'http://fixture').searchParams;
    assert.notEqual(params.get('view'), 'conversation', 'T3 filters tools and file changes out of conversation history');
    const cursor = JSON.parse(Buffer.from(params.get('cursor'),'base64url'));
    const at = rows.findIndex(r=>r.sourceThreadId===cursor.st && r.sourceItemId===cursor.si);
    assert.ok(at>=0, 'anchor must reference a row retained by the source');
    return {snapshotSequence:10,items:rows.slice(0,at),nextCursor:null,hasMoreHistory:false};
  };
}
async function collectPages(server) {
  const seen=[]; let pages=0;
  do {
    assert.ok(++pages<150,'paging must make progress');
    assert.ok(server.current.items.length<=LIMIT.items);
    assert.ok(Buffer.byteLength(JSON.stringify(server.current.items))<=LIMIT.view);
    seen.unshift(...server.current.items.map(r=>r.itemId));
    if (!server.current.hasMore) break;
    assert.ok(server.current.historyCursor);
    await server.history(server.current.historyCursor);
  } while (true);
  return seen;
}
test('one update among 60 rows emits one upsert and reconstructs the exact view',async()=>{
  const {server,emitted,subscriptions}=backend(Array.from({length:60},(_,i)=>row(i)));
  try {
    await server.watch('thread-a'); server.flushView();
    assert.equal(emitted.at(-1).event,'view'); assert.equal(emitted.at(-1).data.state,'synchronizing');
    const initial=emitted.at(-1).data;
    subscriptions[0].callback({kind:'synchronized'});server.flushView();
    assert.equal(emitted.at(-1).event,'delta'); assert.equal(emitted.at(-1).data.upserts.length,0);
    update(server,50,11,'Only this row changed');server.flushView();
    const delta=emitted.at(-1).data;
    assert.equal(emitted.at(-1).event,'delta'); assert.equal(delta.upserts.length,1);
    assert.equal(delta.upserts[0].itemId,'i50'); assert.equal(delta.baseRevision,initial.revision+1);
    assert.equal(delta.revision,delta.baseRevision+1); assert.equal(delta.metadata.state,'live');
    const map=new Map(initial.items.map(r=>[r.key,r]));
    delta.removed.forEach(k=>map.delete(k));delta.upserts.forEach(r=>map.set(r.key,r));
    assert.deepEqual(delta.order.map(k=>map.get(k)),server.current.items);
  } finally {server.close();}
});
test('100 readable rows remain reachable after the 24-row initial trim; Earlier retains its old bounds',async()=>{
  const rows=Array.from({length:100},(_,i)=>row(i));const {server}=backend(rows);
  try {await server.watch('thread-a');historySource(server,rows);
    assert.equal(server.current.items.length,24);assert.equal(server.current.hasMore,true);
    assert.ok(Buffer.byteLength(JSON.stringify(server.current.items))<=LIMIT.latestView);
    assert.deepEqual(await collectPages(server),rows.map(r=>r.sourceItemId));
  } finally {server.close();}
});
test('Earlier pages retain 80-row bounds through flush; Latest restores the reduced tail',async()=>{
  const rows=Array.from({length:200},(_,i)=>row(i)),{server}=backend(rows);
  try {await server.watch('thread-a');historySource(server,rows);
    await server.history(server.current.historyCursor);server.flushView();
    assert.equal(server.current.historical,true);assert.equal(server.current.items.length,80);
    assert.equal(server.current.items[0].itemId,'i96');assert.equal(server.current.items.at(-1).itemId,'i175');
    assert.equal(server.current.historyCursor,historyAnchor(server.current.items[0],10));
    await server.watch('thread-a');server.flushView();
    assert.equal(server.current.historical,false);assert.equal(server.current.items.length,24);
    assert.equal(server.current.items[0].itemId,'i176');assert.equal(server.current.items.at(-1).itemId,'i199');
  } finally {server.close();}
});
test('byte trimming on initial and history pages leaves every readable row reachable',async()=>{
  const rows=Array.from({length:100},(_,i)=>row(i,'x'.repeat(20000)));const {server}=backend(rows);
  try {await server.watch('thread-a');historySource(server,rows);
    assert.ok(server.current.items.length<80);
    assert.deepEqual(await collectPages(server),rows.map(r=>r.sourceItemId));
  } finally {server.close();}
});
test('streaming growth removes bounded rows with a continuation before the retained anchor',async()=>{
  const rows=Array.from({length:60},(_,i)=>row(i));const {server,emitted}=backend(rows);
  try {await server.watch('thread-a');server.flushView();
    for(let i=0;i<60;i++) update(server,i,11+i,'x'.repeat(20000));
    server.flushView();const delta=emitted.at(-1).data;
    assert.ok(delta.removed.length>0);assert.equal(delta.metadata.hasMore,true);
    assert.equal(delta.metadata.historyCursor,historyAnchor(server.current.items[0],server.current.sequence));
    historySource(server,rows);
    assert.deepEqual(await collectPages(server),rows.map(r=>r.sourceItemId));
  } finally {server.close();}
});
test('failed history is unavailable and historical; reconnect does not jump to Latest',async()=>{
  const rows=Array.from({length:100},(_,i)=>row(i));const {server,subscriptions,emitted}=backend(rows);
  try {await server.watch('thread-a');subscriptions[0].callback({kind:'synchronized'});server.flushView();
    server.http=async()=>{throw new Error('fixture HTTP failure');};
    await assert.rejects(server.history(server.current.historyCursor));server.flushView();
    assert.equal(server.current.state,'unavailable');assert.equal(server.current.live,false);
    assert.equal(server.current.historical,true);assert.equal(server.following,false);
    const keys=server.current.items.map(r=>r.key);
    server.wantConnection=true;server.retryDelay=0;
    server.disconnected();await new Promise(r=>setTimeout(r,10));server.flushView();
    assert.equal(server.current.state,'historical');assert.equal(server.current.historical,true);
    assert.equal(server.current.live,false);assert.equal(subscriptions.length,1);
    assert.equal(emitted.at(-1).event,'view');assert.deepEqual(server.current.items.map(r=>r.key),keys);
  } finally {server.close();}
});
test('Latest failure preserves historical intent and subscription failure emits unavailable',async()=>{
  const rows=Array.from({length:100},(_,i)=>row(i));const {server,subscriptions}=backend(rows);
  try {await server.watch('thread-a');historySource(server,rows);await server.history(server.current.historyCursor);
    server.bounded=async()=>{throw new Error('fixture');};
    await assert.rejects(server.watch('thread-a'));server.flushView();
    assert.equal(server.current.historical,true);assert.equal(server.current.state,'unavailable');assert.equal(server.following,false);
    server.bounded=async()=>snapshot(rows);await server.watch('thread-a');
    subscriptions.at(-1).reject(new Error('subscription failed'));await tick();server.flushView();
    assert.equal(server.current.state,'unavailable');assert.equal(server.current.live,false);
  } finally {server.close();}
});
test('cancelNavigation aborts the in-flight HTTP body but not independent control reads',async()=>{
  const {server}=backend();const reads=[];
  server.fetch=async(_url,{signal})=>{
    const entry={signal}; reads.push(entry);
    return new Response(new ReadableStream({start(controller){
      entry.finish=()=>{controller.enqueue(Buffer.from(JSON.stringify(snapshot([row(0)]))));controller.close();};
      signal.addEventListener('abort',()=>controller.error(new DOMException('Aborted','AbortError')),{once:true});
    }}));
  };
  delete server.bounded; // exercise the real HTTP read and its AbortSignal
  try {
    const navigation=server.watch('thread-a');await tick();
    const control=server.bounded('thread-a');await tick();
    server.cancelNavigation();
    await assert.rejects(navigation,{code:'cancelled'});
    assert.equal(reads[0].signal.aborted,true);assert.equal(reads[1].signal.aborted,false);
    reads[1].finish();await control;assert.equal(server.current,null);
  } finally {server.close();}
});
test('superseded history completion cannot overwrite a newer watched thread',async()=>{
  const rows=Array.from({length:100},(_,i)=>row(i));const {server}=backend(rows);
  try {await server.watch('thread-a');let resolve;
    server.http=()=>new Promise(r=>{resolve=r;});
    const history=server.history(server.current.historyCursor);
    server.bounded=async()=>snapshot([row(500)],20);await server.watch('thread-a');
    resolve({snapshotSequence:10,items:[row(0)],nextCursor:null,hasMoreHistory:false});await history;
    assert.equal(server.current.items[0].itemId,'i500');assert.equal(server.current.historical,false);
  } finally {server.close();}
});
test('reconnect live view takes a new snapshot and waits for synchronization',async()=>{
  const {server,subscriptions,emitted}=backend();
  try {await server.watch('thread-a');subscriptions[0].callback({kind:'synchronized'});server.flushView();
    const revision=emitted.at(-1).data.revision;
    server.wantConnection=true;server.retryDelay=0;server.disconnected();server.flushView();
    assert.equal(server.current.state,'unavailable');assert.equal(server.current.live,false);
    await new Promise(r=>setTimeout(r,10));server.flushView();
    assert.equal(server.current.state,'synchronizing');assert.equal(emitted.at(-1).event,'view');
    assert.ok(emitted.at(-1).data.revision>revision);assert.equal(subscriptions.length,2);
    subscriptions[0].callback({kind:'synchronized'});assert.equal(server.current.live,false);
    subscriptions[1].callback({kind:'synchronized'});assert.equal(server.current.live,true);
  } finally {server.close();}
});
test('escaped text still admits a bounded readable row and continues paging',async()=>{
  const rows=Array.from({length:5},(_,i)=>row(i,'\u0000'.repeat(LIMIT.text)));const {server}=backend(rows);
  try {await server.watch('thread-a');historySource(server,rows);
    assert.ok(server.current.items.length>0);assert.ok(server.current.items.every(r=>r.truncated));
    assert.deepEqual(await collectPages(server),rows.map(r=>r.sourceItemId));
  } finally {server.close();}
});
test('single long escaped row keeps its existing text cap even above the latest page target',async()=>{
  const body='\n'.repeat(LIMIT.text),rows=[row(0,'Earlier'),row(1,body)];
  const {server}=backend(rows);
  try {await server.watch('thread-a');server.flushView();
    assert.equal(server.current.items.length,1);assert.equal(server.current.items[0].text,body);
    assert.equal(server.current.items[0].truncated,false);assert.equal(server.current.limited,true);
    assert.ok(Buffer.byteLength(JSON.stringify(server.current.items))>LIMIT.latestView);
    assert.ok(Buffer.byteLength(JSON.stringify(server.current.items))<=LIMIT.view);
    assert.equal(server.current.historyCursor,historyAnchor(server.current.items[0],10));
    historySource(server,rows);assert.deepEqual(await collectPages(server),['i0','i1']);
    await server.watch('thread-a');assert.equal(server.current.items[0].text,body);assert.equal(server.current.historical,false);
  } finally {server.close();}
});
test('one over-target row has no invented Earlier cursor when no older rows exist',()=>{
  const result=view(snapshot([row(0,'\n'.repeat(LIMIT.text))]),'thread-a');
  assert.equal(result.items[0].text.length,LIMIT.text);assert.equal(result.items[0].truncated,false);
  assert.equal(result.limited,true);assert.equal(result.hasMore,false);assert.equal(result.historyCursor,null);
});
test('delayed reconnect cannot restart a newer navigation',async()=>{
  const {server,subscriptions}=backend();
  try {await server.watch('thread-a');server.wantConnection=true;server.retryDelay=5;server.disconnected();
    await server.watch('thread-a');await new Promise(r=>setTimeout(r,15));
    assert.equal(subscriptions.length,2);assert.equal(server.current.state,'synchronizing');
  } finally {server.close();}
});
test('failed refresh emits unavailable and cannot leave live controls on screen',async()=>{
  const {server,subscriptions,emitted}=backend();
  try {await server.watch('thread-a');subscriptions[0].callback({kind:'synchronized'});server.flushView();
    server.bounded=async()=>{throw new Error('fixture');};await assert.rejects(server.refresh());server.flushView();
    assert.equal(emitted.at(-1).event,'delta');assert.equal(emitted.at(-1).data.metadata.state,'unavailable');
    assert.equal(emitted.at(-1).data.metadata.live,false);
  } finally {server.close();}
});
test('a newer stream reset cannot be overwritten by an older pending HTTP refresh',async()=>{
  const {server}=backend();
  try {await server.watch('thread-a');let resolve;server.bounded=()=>new Promise(r=>{resolve=r;});
    const refreshing=server.refresh();server.onEvent({kind:'snapshot',...snapshot([row(200)],30)});
    resolve(snapshot([row(100)],20));await refreshing;
    assert.equal(server.current.items[0].itemId,'i200');assert.equal(server.snapshotSequence,30);
  } finally {server.close();}
});
test('successful refresh recovers live only while the subscription is synchronized',async()=>{
  const {server,subscriptions}=backend();
  try {await server.watch('thread-a');subscriptions[0].callback({kind:'synchronized'});
    server.bounded=async()=>{throw new Error('fixture');};await assert.rejects(server.refresh());
    assert.equal(server.current.state,'unavailable');
    server.bounded=async()=>snapshot([row(0)],20);await server.refresh();assert.equal(server.current.state,'live');
    subscriptions[0].reject(new Error('lost subscription'));await tick();
    await server.refresh();assert.equal(server.current.live,false);assert.equal(server.current.state,'synchronizing');
  } finally {server.close();}
});
test('connection loss during Latest from history retains historical reconnect intent',async()=>{
  const rows=Array.from({length:100},(_,i)=>row(i));const {server}=backend(rows);
  try {await server.watch('thread-a');historySource(server,rows);await server.history(server.current.historyCursor);
    let resolve;server.bounded=()=>new Promise(r=>{resolve=r;});
    const latest=server.watch('thread-a');await tick();server.disconnected();
    resolve(snapshot(rows));await latest;
    assert.equal(server.following,false);assert.equal(server.current.historical,true);
    assert.equal(server.current.state,'unavailable');
  } finally {server.close();}
});

test('stream updates carry provided native run identity without changing row identity', async () => {
  const {server} = backend();
  await server.watch('thread-a');
  server.onEvent({kind:'synchronized'});
  const event = (sequence, fields) => server.onEvent({kind:'event',sequence,event:{type:'turn-item.updated',threadId:'thread-a',payload:{id:'i0',type:'assistant_message',text:'Streamed response',streaming:true,...fields}}});
  event(11, {runId:'run-new'});
  assert.equal(server.current.items[0].runId, 'run-new');
  assert.equal(server.current.items[0].key, 'thread-a/i0');
  event(12, {text:'More response'});
  assert.equal(server.current.items[0].runId, 'run-new');
  event(13, {runId:null});
  assert.equal(server.current.items[0].runId, undefined);
  event(14, {runId:'bad\nrun'});
  assert.equal(server.current.items[0].runId, undefined);
  server.close();
});


// The pinned T3 contracts put display fields on the turn item and identity
// and position on the projected row. This fixture has the same boundaries.
function nativeRow(position, type, fields, source = 'thread-a') {
  const id = 'native-' + position;
  const at = '2026-10-24T10:00:00Z';
  return {position, sourceThreadId:source, sourceItemId:id, visibility:source === 'thread-a' ? 'local' : 'inherited',
    item:{id, type, threadId:source, runId:'run-native', ordinal:position,
      nodeId:null, providerThreadId:null, providerTurnId:null, nativeItemRef:null, parentItemId:null,
      startedAt:at, completedAt:null, updatedAt:at, status:'running', title:null, ...fields}};
}

test('native snapshots preserve card classes, exact source and readable prose',()=>{
  const questionId = 'runtime-request:thread-a:question-1';
  const rows = [
    nativeRow(0, 'assistant_message', {messageId:'m0', text:'I linked a PR. Rollover is next.'}),
    nativeRow(1, 'command_execution', {input:'npm test', outputOmitted:true}, 'parent'),
    nativeRow(2, 'dynamic_tool', {toolName:'t3-code-thread_opencode2-adapter_delegate_task',
      input:{title:'Review pagination', target:{model:'review-model'}, task:'Review fixture\nKeep source IDs'},
      output:{taskId:'task-7', threadId:'child-7'}, outputOmitted:true}),
    nativeRow(3, 'subagent', {subagentId:'agent-7', childThreadId:'child-7',
      origin:'app_owned', prompt:'Review fixture', progress:'Checking', result:'First result\nSecond result'}),
    nativeRow(4, 'user_input_request', {requestId:questionId,
      questions:[{id:'pick', header:'Pick scope', question:'Which workspace?', options:[]}],
      questionAnswer:{answers:['PRIVATE_ANSWER']}}),
    nativeRow(5, 'approval_request', {requestId:'approval-1', requestKind:'command',
      prompt:'Run checks?', reason:'Check the build'}),
    nativeRow(6, 'handoff', {contextHandoffId:'handoff-1', toModel:'new-model', strategy:'full_thread_summary'}),
    nativeRow(7, 'dynamic_tool', {toolName:'mcp__t3_code__link_pull_request',
      input:{url:'https://github.com/acme/repo/pull/42?signed=PRIVATE_TOKEN'}}),
    nativeRow(8, 'file_change', {fileName:'src/app.js', additions:2, deletions:1,
      changes:[{operation:'move', oldPath:'src/old.js', path:'src/app.js'}], diffStr:'-old\n+new'}),
    nativeRow(9, 'system_notice', {message:'PR and handoff receipt'}),
    nativeRow(10, 'dynamic_tool', {toolName:'weather.link_pull_request', input:{query:'PR outlook'}}),
    nativeRow(11, 'secret_request', {title:'PRIVATE_TITLE', reason:'PRIVATE_REASON', label:'PRIVATE_LABEL', secretStatus:'saved'}),
    nativeRow(12, 'dynamic_tool', {toolName:'mcp__t3_code__request_secret',
      title:'PRIVATE_TOOL_TITLE', input:{value:'PRIVATE_INPUT'}, output:[{type:'text',text:'PRIVATE_REF'}]}),
    nativeRow(13, 'dynamic_tool', {toolName:'mcp__t3_code__pull_request_read',
      input:{number:42, include:['diff']}, output:{diff:{patch:'-one\n+two'}}}),
    nativeRow(14, 'reasoning', {text:'PRIVATE_REASONING'}),
  ];
  const sample = snapshot(rows);
  sample.projection.subagents = [{id:'agent-7',threadId:'thread-a',title:'Review',model:'child-model'}];
  const result = view(sample,'thread-a');
  assert.deepEqual(result.items.map(r=>r.card?.kind), [undefined,'tool','delegate','delegate',
    'request','request','rollover','pr','diff',undefined,'tool','request','request','diff']);
  const [prose, tool, delegate, subagent, question, approval, handoff, pr, diff, notice, , secret, secretTool, prDiff] = result.items;
  assert.equal(prose.text,'I linked a PR. Rollover is next.');
  assert.equal(notice.text,'PR and handoff receipt');
  assert.deepEqual([tool.key, tool.sourceThreadId, tool.runId, tool.position], ['parent/native-1','parent','run-native',1]);
  assert.equal(tool.text,'npm test');
  assert.equal(tool.truncated,true);
  assert.equal(delegate.card.title,'Review pagination · review-model');
  assert.match(delegate.text,/Review fixture\nKeep source IDs/);
  assert.match(delegate.text,/Task: task-7\nThread: child-7/);
  assert.equal(subagent.card.title,'Review · child-model');
  assert.match(subagent.text,/First result\nSecond result$/);
  assert.equal(question.card.requestId,questionId);
  assert.equal(question.text,'Pick scope\nWhich workspace?');
  assert.equal(approval.card.requestId,'approval-1');
  assert.equal(approval.text,'Run checks?\nCheck the build');
  assert.match(handoff.text,/new-model/);
  assert.equal(pr.text,'https://github.com/acme/repo/pull/42');
  assert.match(diff.text,/-old\n\+new$/);
  assert.equal(secret.card.badge,'saved');
  assert.equal(secretTool.text,'');
  assert.equal(prDiff.text,'42\n-one\n+two');
  assert.doesNotMatch(JSON.stringify(result),/PRIVATE_/);
});

test('native tool deltas carry multiline display input and output within row limits',async()=>{
  const native = nativeRow(1, 'dynamic_tool', {toolName:'mcp__docs__read_file',
    input:{path:'README.md', prompt:'First line\nSecond line', config:{token:'PRIVATE_CONFIG'}}});
  const {server,emitted,subscriptions}=backend([row(0),native]);
  let refreshes = 0;
  server.scheduleRefresh = ()=>refreshes++;
  try {
    await server.watch('thread-a');
    subscriptions[0].callback({kind:'synchronized'});
    let sequence=10;
    const update = output => subscriptions[0].callback({kind:'event', sequence:++sequence,
      event:{type:'turn-item.updated', threadId:'thread-a', payload:{...native.item, status:'completed', output}}});
    update({content:[{type:'text',text:'First output\nSecond output'},{type:'text',text:'Third output'}],
      credentials:{token:'PRIVATE_TOKEN'}});
    server.flushView();
    assert.equal(emitted.at(-1).event,'delta');
    const [updated] = emitted.at(-1).data.upserts;
    assert.equal(updated.key,'thread-a/native-1');
    assert.equal(updated.position,1);
    assert.equal(updated.card.badge,'completed');
    assert.equal(updated.card.summary,'README.md');
    assert.equal(updated.text,'README.md\nFirst line\nSecond line\nFirst output\nSecond output\nThird output');
    assert.doesNotMatch(JSON.stringify(emitted),/PRIVATE_/);
    update('🙂'.repeat(LIMIT.text));
    server.flushView();
    const [large] = emitted.at(-1).data.upserts;
    assert.equal(large.truncated,true);
    assert.ok(Buffer.byteLength(large.text)<=LIMIT.text);
    assert.ok(!large.text.includes('\ufffd'));
    assert.equal(refreshes,0);
  } finally {server.close();}
});

test('native tool bursts remain pageable with prose, diffs and inherited source keys',async()=>{
  const rows = [row(0), ...Array.from({length:100},(_,i)=>nativeRow(i+1, 'command_execution',
    {input:'check fixture ' + i, outputOmitted:true}, i < 50 ? 'parent' : 'thread-a')),
    nativeRow(101,'file_change',{fileName:'README.md',additions:1}), row(102)];
  const {server}=backend(rows);
  try {
    await server.watch('thread-a');
    historySource(server,rows);
    assert.equal(server.current.items.at(-2).card.kind,'diff');
    assert.equal(server.current.items.at(-1).text,'Row 102');
    const seen = await collectPages(server);
    assert.deepEqual(seen,rows.map(r=>r.sourceItemId));
    assert.equal(server.current.items.find(r=>r.itemId==='native-1').key,'parent/native-1');
  } finally {server.close();}
});
