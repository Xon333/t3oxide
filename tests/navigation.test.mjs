import test from 'node:test';
import assert from 'node:assert/strict';
import {threadList,threadType} from '../adapter/navigation.mjs';
import {lineage} from '../adapter/models.mjs';
function thread(id,type=null,parent=null,status='idle') {return {id,title:id,projectId:'project',status,updatedAt:'2026-10-22T12:00:00Z',
 modelSelection:{model:'fixture'},lineage:{relationshipToParent:type,parentThreadId:parent,rootThreadId:parent??id}};}
function shell(threads){return {threads,projects:[{id:'project',title:'Project'}]};}
function ids(v){return v.threads.map(t=>t.id);}
test('thread types derive solely from explicit lineage, never titles or fork presence',()=>{
  const main=thread('subagent named by human');assert.equal(threadType(main),'main');
  assert.equal(threadType(thread('child','subagent','main')),'subagent');assert.equal(threadType(thread('fork','fork','main')),'fork');
  assert.equal(threadType({id:'anything',forkedFrom:{threadId:'main'}}),'unknown');
  assert.equal(threadType({id:'anything',lineage:{}}),'unknown');assert.equal(lineage({parentThreadId:null}),null);
  assert.equal(threadType(thread('orphan','subagent',null)),'subagent');
  assert.equal(threadType(thread('future','future','main')),'unknown');
});
test('main threads first; collapsed subagents; forks remain separate roots',()=>{
  const data=shell([thread('child','subagent','main','running'),thread('fork','fork','main'),thread('main'),thread('z-main')]);
  const closed=threadList(data,'',{grouped:true});assert.deepEqual(ids(closed),['main','z-main','fork']);
  assert.equal(closed.threads[0].childCount,1);assert.equal(closed.threads[0].expanded,false);
  const open=threadList(data,'',{grouped:true,expanded:['main']});assert.deepEqual(ids(open),['main','child','z-main','fork']);
  assert.equal(open.threads[1].depth,1);assert.equal(open.threads[1].parentTitle,'main');assert.equal(open.threads.at(-1).depth,0);
});
test('nested subagents expand independently without conflating forks',()=>{
 const data=shell([thread('main'),thread('a','subagent','main'),thread('b','subagent','a'),thread('fork','fork','a'),thread('fc','subagent','fork')]);
 assert.deepEqual(ids(threadList(data,'',{grouped:true,expanded:['main']})),['main','a','fork']);
 const all=threadList(data,'',{grouped:true,expanded:['main','a','fork']});assert.deepEqual(ids(all),['main','a','b','fork','fc']);
 assert.deepEqual(all.threads.map(t=>t.depth),[0,1,2,0,1]);
});
test('all four filters preserve authoritative classification and status values',()=>{
 const rows=[thread('main'),thread('a','subagent','main','running'),thread('b','subagent','main','waiting'),thread('c','subagent','main','completed'),thread('d','subagent','main','failed'),thread('fork','fork','main'),{...thread('unknown'),lineage:null}];
 // Running/waiting status requires actual native execution identity.
 for (const row of rows.filter(row=>['running','waiting'].includes(row.status))) row.activeRunId=`run-${row.id}`;
 const data=shell(rows);
 assert.deepEqual(ids(threadList(data,'',{typeFilter:'main',grouped:true})),['main']);
 assert.deepEqual(ids(threadList(data,'',{typeFilter:'forks',grouped:true})),['fork']);
 const subs=threadList(data,'',{typeFilter:'subagents',grouped:true});assert.deepEqual(subs.threads.map(t=>t.status),['running','waiting','completed','failed']);
 assert.equal(subs.threads.every(t=>t.lineage.parentThreadId==='main'),true);
 assert.ok(ids(threadList(data,'',{grouped:true})).includes('unknown'));
});
test('search finds collapsed children and includes parent context without changing filter semantics',()=>{
 const data=shell([thread('root'),thread('child','subagent','root'),thread('needle','subagent','child'),thread('other')]);
 const matches=threadList(data,'needle',{grouped:true});assert.deepEqual(ids(matches),['root','child','needle']);
 assert.deepEqual(matches.threads.map(t=>t.contextOnly),[true,true,false]);assert.equal(matches.threads[0].expanded,true);
 assert.deepEqual(ids(threadList(data,'needle',{grouped:true,typeFilter:'subagents'})),['needle']);
 assert.deepEqual(ids(threadList(data,'needle',{grouped:true,typeFilter:'main'})),[]);
});
test('grouping precedes the 200-row limit and reserves roots against subagent flooding',()=>{
 const mains=Array.from({length:120},(_,i)=>thread(`root-${String(i).padStart(3,'0')}`));
 const children=Array.from({length:250},(_,i)=>({...thread(`child-${i}`,'subagent','root-000'),updatedAt:'2026-10-22T13:00:00Z'}));
 const data=shell([...children,...mains]);
 const closed=threadList(data,'',{grouped:true});assert.equal(closed.threads.length,120);assert.equal(closed.threads[0].childCount,250);
 const open=threadList(data,'',{grouped:true,expanded:['root-000']});assert.equal(open.threads.length,200);assert.equal(open.more,true);
 assert.equal(open.threads.filter(t=>t.threadType==='main').length,120);assert.equal(open.threads.filter(t=>t.threadType==='subagent').length,80);
 assert.ok(ids(threadList(data,'child-249',{grouped:true})).includes('child-249'));
});
test('legacy ungrouped list keeps recency order and old shape fields',()=>{
 const a=thread('main'),b={...thread('child','subagent','main'),updatedAt:'2026-10-22T13:00:00Z'};
 assert.deepEqual(ids(threadList(shell([a,b]))),['child','main']);
 const row=threadList(shell([a])).threads[0];for(const field of ['id','title','project','status','model'])assert.equal(typeof row[field],'string');
});
test('list includes exact optional project identity without deriving it from display labels',()=>{
 const t=thread('one');const r=threadList(shell([t])).threads[0];assert.equal(r.projectId,'project');
 delete t.projectId;assert.equal(Object.hasOwn(threadList(shell([t])).threads[0],'projectId'),false);
 t.projectId='bad\u0000project';assert.throws(()=>threadList(shell([t])));
});
test('orphan and cyclic lineages remain bounded and never fabricate a main classification',()=>{
 const data=shell([thread('orphan','subagent','missing'),thread('cycle-a','subagent','cycle-b'),thread('cycle-b','subagent','cycle-a'),thread('self','subagent','self')]);
 const result=threadList(data,'',{grouped:true,expanded:['cycle-a','cycle-b','self']});
 assert.equal(new Set(ids(result)).size,result.threads.length);assert.ok(result.threads.length<=4);
 assert.ok(ids(result).includes('orphan'));assert.ok(ids(result).includes('cycle-a'));assert.ok(ids(result).includes('self'));
 assert.equal(result.threads.every(t=>t.threadType==='subagent'),true);
});
test('archived/deleted parents do not hide an available child; archived rows are excluded',()=>{
 const p={...thread('gone'),archivedAt:'now'},child=thread('child','subagent','gone'),deleted={...thread('deleted'),deletedAt:'now'};
 assert.deepEqual(ids(threadList(shell([p,child,deleted]),'',{grouped:true})),['child']);
});
test('malformed options, duplicate IDs and oversized expansion sets fail closed',()=>{
 const data=shell([thread('one')]);
 assert.throws(()=>threadList(data,'',{typeFilter:'guess'}));assert.throws(()=>threadList(data,'',{expanded:Array(201).fill('one')}));
 assert.throws(()=>threadList(shell([thread('one'),thread('one')])));assert.throws(()=>threadList(data,'',{expanded:['bad\u0000id']}));
});
test('cycle fallbacks cannot exceed the row limit after roots consume most slots',()=>{
 const rows=Array.from({length:195},(_,i)=>thread(`root-${i}`));
 for(let i=0;i<20;i++) rows.push(thread(`cycle-${i}`,'subagent',`cycle-${(i+1)%20}`));
 const r=threadList(shell(rows),'',{grouped:true,expanded:Array.from({length:20},(_,i)=>`cycle-${i}`)});
 assert.equal(r.threads.length,200);assert.equal(r.more,true);assert.equal(r.threads.filter(t=>t.threadType==='main').length,195);
});
test('deep collapsed family and search stay bounded without losing ancestor identity',()=>{
 const rows=[thread('root')];for(let i=0;i<2500;i++)rows.push(thread(`child-${String(i).padStart(4,'0')}`,'subagent',i===0?'root':`child-${String(i-1).padStart(4,'0')}`));
 const data=shell(rows);assert.deepEqual(ids(threadList(data,'',{grouped:true})),['root']);
 const r=threadList(data,'child-2499',{grouped:true});assert.ok(r.threads.length<=200);assert.ok(r.threads.every(t=>t.depth<=12));assert.equal(r.more,true);
});

// B1: project navigation is independent of whether a project has a human question.
test('project inventory retains zero-thread projects with bounded completeness', () => {
  const source = shell([thread('one')]);
  source.projects.push({id:'empty',title:'Empty project'});
  const page = threadList(source);
  assert.deepEqual(page.projects.map(project => project.id), ['project','empty']);
  assert.equal(page.projectsMore, false);
  source.projects = Array.from({length:205},(_,index)=>({id:`project-${index}`,title:`Project ${index}`}));
  const bounded = threadList(source);
  assert.equal(bounded.projects.length,200);
  assert.equal(bounded.projectsMore,true);
});

test('thread paging computes the activity marker once per source before sorting', () => {
  let observed = 0;
  const count = 128;
  const rows = Array.from({length: count}, (_, index) => {
    const id = `thread-${index}`;
    return {
      ...thread(id, null, null, 'queued'),
      get latestVisibleMessage() {
        observed += 1;
        return {id: `message-${id}`, role: 'assistant', text: 'Previous reply',
          updatedAt: new Date(Date.UTC(2026, 9, 22, 12, count - index)).toISOString()};
      },
    };
  });
  const first = threadList(shell(rows), '', {lifecycle: 'all', limit: 3});
  assert.deepEqual(ids(first), ['thread-0', 'thread-1', 'thread-2']);
  assert.equal(first.nextCursor, 3);
  assert.equal(first.threads[0].inbox.activityKind, 'reply');
  assert.equal(observed, count + first.threads.length);
});

test('Browse ranks verified pinned hub targets before pagination', () => {
  const pins = Array.from({length: 200}, (_, index) => ({
    ...thread(`pin-${index}`), pinnedAt: '2026-10-22T12:00:00Z',
    pinOrderKey: `a${String(index).padStart(3, '0')}`,
  }));
  const hub = {...thread('hub'), title: 'Fixture hub', pinnedAt: pins[0].pinnedAt, pinOrderKey: 'z'};
  const wrongProject = {...pins[10], id: 'other-project', projectId: 'other', title: hub.title};
  const unpinned = {...thread('title-only'), title: hub.title, status: 'failed'};
  const data = shell([...pins, wrongProject, unpinned, hub]);
  const options = {lifecycle: 'all', includeChildren: true, browsePriority: true,
    browseHubs: [['project', hub.title]], limit: 200};
  const first = threadList(data, '', options);
  assert.deepEqual(ids(first).slice(0, 2), ['hub', 'pin-0']);
  const second = threadList(data, '', {...options, cursor: first.nextCursor});
  assert.equal(ids(second).at(-1), 'title-only');
  assert.equal(second.nextCursor, null);
  assert.equal(new Set([...ids(first), ...ids(second)]).size, data.threads.length);
});

test('dashboard admits active agents and current requests before pin overflow', () => {
  const pins = Array.from({length: 205}, (_, index) => ({
    ...thread(`pin-${index}`), pinnedAt: '2026-10-22T12:00:00Z', pinOrderKey: String(index),
  }));
  const current = new Date().toISOString();
  const old = '2000-01-01T00:00:00Z';
  const ask = (id, createdAt) => ({...thread(id), createdAt, updatedAt: current,
    pendingRuntimeRequest: {id: 'request-' + id, kind: 'approval', createdAt}});
  const agent = {...thread('running'), status: 'running', activeRunId: 'run'};
  const data = shell([...pins, ask('old', old), ask('fresh', current), agent]);
  const options = {lifecycle: 'all', includeChildren: true, browsePriority: true, dashboardPriority: true, limit: 3};
  const page = threadList(data, '', options);
  assert.deepEqual(ids(page), ['fresh', 'running', 'pin-0']);
  assert.equal(page.nextCursor, 3);
});

test('dashboard reserves loaded rows for snoozed threads before ordinary activity', t => {
  const now = '2026-12-03T12:00:00Z';
  const wake = '2026-12-03T14:00:00Z';
  t.mock.method(Date, 'now', () => Date.parse(now));
  const idle = {...thread('idle'), updatedAt: now};
  const sleeping = {...thread('sleeping'), pinnedAt: now,
    snoozedAt: '2026-12-01T12:00:00Z', snoozedUntil: wake};
  const page = threadList(shell([idle, sleeping]), '', {
    lifecycle: 'all', includeChildren: true, browsePriority: true, dashboardPriority: true, limit: 1,
  });
  assert.deepEqual(ids(page), ['sleeping']);
  assert.equal(page.threads[0].inbox.effectiveSnoozeUntil, wake);
  assert.equal(page.nextSnoozeWakeAt, wake);
});

test('dashboard ranks live top-level offers and work before children', t => {
  const now = '2026-12-03T12:00:00Z';
  t.mock.method(Date, 'now', () => Date.parse(now));
  const root = {...thread('root', null, null, 'running'), updatedAt: now, activeRunId: 'root-run'};
  const question = {id: 'question', kind: 'user_input', createdAt: now, blocking: false};
  const offer = (id, fields = {}) => ({...thread(id), updatedAt: now, pendingRuntimeRequest: question, ...fields});
  const child = (id, status, parent = root.id, fields = {}) =>
    ({...thread(id, 'subagent', parent, status), updatedAt: now, latestRunId: `run-${id}`, ...fields});
  const options = {lifecycle: 'all', includeChildren: true, browsePriority: true, dashboardPriority: true};
  const data = shell([
    root,
    offer('direct'),
    {...root, id: 'remote-delegate', delegatedFrom: {environmentId: 'other', threadId: 'unloaded-parent'}},
    offer('answered', {pendingRuntimeRequest: null}),
    offer('archived', {archivedAt: now}),
    offer('deleted', {deletedAt: now}),
    offer('settled', {settledOverride: 'settled'}),
    offer('sleeping', {snoozedAt: now, snoozedUntil: '2026-12-04T12:00:00Z'}),
    child('active', 'running'),
    child('live-question', 'waiting', root.id, {pendingRuntimeRequest: question}),
    child('finished-question', 'completed', root.id, {pendingRuntimeRequest: question}),
    child('grandchild', 'running', 'active'),
    child('archived-child', 'running', root.id, {archivedAt: now}),
    child('deleted-child', 'running', root.id, {deletedAt: now}),
    thread('fork', 'fork', root.id),
  ]);
  const first = threadList(data, '', {...options, limit: 2});
  assert.deepEqual(ids(first), ['direct', 'root']);
  assert.equal(first.threads[1].inbox.working, true);
  assert.equal(first.threads[1].inbox.pendingChildRequest, false);
  assert.equal(first.threads[1].knownChildCount, 3);
  assert.equal(first.threads[1].loadedChildCount, 0);
  const rows = new Map(threadList(data, '', options).threads.map(row => [row.id, row]));
  assert.equal(rows.get('remote-delegate').delegated, true);
  assert.equal(rows.get('answered').inbox.pendingRequestId, '');
  assert.equal(rows.get('archived'), undefined);
  assert.equal(rows.get('deleted'), undefined);
  assert.equal(rows.get('finished-question').inbox.pendingRequestId, question.id);
});
