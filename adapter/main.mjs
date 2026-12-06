#!/usr/bin/env node
import { resolve } from 'node:path';
import { homedir } from 'node:os';
import { pathToFileURL } from 'node:url';
import { realpathSync } from 'node:fs';
import { deflateSync } from 'node:zlib';
import { Fault, LIMIT, identifier, requireThat } from './core.mjs';
import { T3, readConfig } from './t3.mjs';

// Stop has reserved admission and its own serial lane. All other operations keep
// their input order; in particular no mutation can overtake another mutation.
const MAX_REGULAR = 8, MAX_STOP = 2, MAX_OUTPUT = 12;
const MAX_OUTPUT_BYTES = 4 * LIMIT.frame;
const MIN_DEFLATE_BYTES = 2048;
const READS = new Set(['list','scheduled-tasks','models','projects','launch-defaults','native-defaults','thread-preview','thread-review','activity','review-item','inspect-item','search-files','watch','history']);
const NAVIGATION = new Set(['watch', 'history']);

export async function run(argv = process.argv.slice(2), {
  input = process.stdin, output = process.stdout,
  createBackend = (config, emit) => new T3(config, emit),
  onFailure = () => { process.exitCode = 1; },
  trace = null, now = () => performance.now(),
} = {}) {
  const at = argv.indexOf('--config');
  const configPath = at >= 0 ? argv[at+1] : resolve(homedir(),'.config/t3oxide/host.json');
  requireThat(configPath, 'Missing --config path.');
  const [major,minor] = process.versions.node.split('.').map(Number);
  requireThat(major > 22 || major === 22 && minor >= 4, 'Node 22.4 or newer is required.', 'configuration');
  const config = await readConfig(configPath);
  let blocked = false, queued = [], queuedBytes = 0, ended = false;
  const reads = new Map();
  let helloComplete = false, viewDeflate = false;
  let backend, buffer = Buffer.alloc(0), navigation = 0;
  const lanes = { regular: { tail: Promise.resolve(), pending: 0, limit: MAX_REGULAR },
    stop: { tail: Promise.resolve(), pending: 0, limit: MAX_STOP } };
  function mark(stage, extra = {}) {
    // Optional content-free measurements of admission and Writable callbacks.
    // No command IDs, text, targets, credentials or native payloads escape.
    if (typeof trace === 'function') trace({stage,at:now(),queuedFrames:queued.length,queuedBytes,
      regularPending:lanes.regular.pending,stopPending:lanes.stop.pending,...extra});
  }
  function close() {
    if (ended) return;
    ended = true; ++navigation;
    for (const controller of reads.values()) controller.abort();
    reads.clear();
    queued = []; queuedBytes = 0; buffer = Buffer.alloc(0);
    backend?.close(); input.pause();
    input.off('data', receive); input.off('end', close); input.off('error', fail);
    output.off('drain', drain);
    process.off('SIGTERM', terminate); process.off('SIGINT', terminate);
  }
  function fail(error) {
    if (ended) return;
    mark('output-fail-close',{code:error.code ?? 'internal'});
    close();
    // A dropped delta would silently corrupt the view. Close the pipe instead:
    // the client must reconnect and acquire a new snapshot and revision base.
    input.destroy(); output.destroy();
    onFailure(error);
  }
  function terminate() { close(); input.destroy(); output.destroy(); }
  function write(packet) {
    if (ended) return;
    const header = {v:1,environmentId:config.environmentId};
    let encoded = JSON.stringify({...header,...packet})+'\n';
    let bytes = Buffer.byteLength(encoded);
    requireThat(bytes <= LIMIT.frame, 'Companion output exceeded its byte limit.', 'too_large');
    if (viewDeflate && bytes >= MIN_DEFLATE_BYTES && ['view','delta'].includes(packet.event)) {
      // The decoded packet is the same v1 event and fits the ordinary frame budget.
      const deflated = deflateSync(encoded).toString('base64');
      const envelope = JSON.stringify({...header,viewDeflate:{bytes,body:deflated}})+'\n';
      const wireBytes = Buffer.byteLength(envelope);
      if (wireBytes < bytes) { encoded = envelope; bytes = wireBytes; }
    }
    if (blocked) {
      requireThat(queued.length < MAX_OUTPUT && queuedBytes + bytes <= MAX_OUTPUT_BYTES,
        'Companion reader is stalled; reconnect for a fresh snapshot.', 'backpressure');
      queued.push(encoded); queuedBytes += bytes;
      mark('output-queued');
    } else blocked = !writeEncoded(encoded);
  }
  function writeEncoded(encoded) {
    if (typeof trace !== 'function') return output.write(encoded);
    const bytes=Buffer.byteLength(encoded);mark('output-write-start',{bytes});
    return output.write(encoded,error=>mark('output-write-complete',{bytes,failed:Boolean(error)}));
  }
  function drain() {
    try {
      blocked = false;
      while (queued.length && !blocked) {
        const next = queued.shift(); queuedBytes -= Buffer.byteLength(next);
        blocked = !writeEncoded(next);
      }
    } catch (error) { fail(error); }
  }
  function replyError(id, error) {
    write({id,error:{code:error.code ?? 'internal',
      message:error instanceof Fault ? error.message : 'Adapter failed. Inspect local setup; no automatic command retry was made.',
      uncertain:error.uncertain === true}});
  }
  output.on('drain', drain); output.on('error', fail);
  backend = createBackend(config, (event,data) => {
    try { write({event,data}); } catch (error) { fail(error); }
  });
  process.on('SIGTERM', terminate); process.on('SIGINT', terminate);
  if (argv.includes('--probe')) {
    try { write({id:'probe',result:await backend.probe()}); } finally { close(); }
    return { close };
  }
  async function handle(a, generation, controller) {
    const superseded = () => generation !== null && generation !== navigation;
    mark('operation-start',{lane:a.op==='stop'?'stop':'regular'});
    try {
      if (superseded() || controller?.signal.aborted) throw new Fault('cancelled','Navigation was superseded.');
      let result;
      switch (a.op) {
        case 'hello':
          result = await backend.probe();
          result = {...result, features:{...result?.features,readCancellation:true,viewDeflate:true}};
          break;
        case 'list': result = await backend.list(a.query ?? '', a); break;
        case 'scheduled-tasks': result = await backend.scheduledTasks(); break;
        case 'models': result = await backend.models(a.threadId); break;
        case 'projects': result = await backend.projects(a); break;
        case 'launch-defaults': result = await backend.launchDefaults(a); break;
        case 'native-defaults': result = await backend.nativeDefaults(a); break;
        case 'thread-preview': result = await backend.previewThread(a); break;
        case 'search-files': result = await backend.searchFiles(a); break;
        case 'thread-review': result = await backend.reviewThread(a); break;
        case 'activity': result = await backend.activity(a.threadId, a.cursor); break;
        case 'review-item': result = await backend.reviewItem(a); break;
        case 'inspect-item': result = await backend.inspectActivity(a); break;
        case 'watch':
          viewDeflate ||= a.acceptViewDeflate === true;
          result = await backend.watch(a.threadId, a.transcriptCards === true);
          break;
        case 'history': result = await backend.history(a.cursor); break;
        case 'image-chunk': result = backend.imageChunk(a); break;
        case 'upload-image': result = await backend.uploadImage(a); break;
        case 'send': case 'stop': case 'answer': case 'launch': case 'launch-project': case 'thread-action': case 'select-model': result = await backend.act(a.op,a); break;
        default: throw new Fault('invalid_request','Unsupported companion operation.');
      }
      if (superseded() || controller?.signal.aborted) throw new Fault('cancelled','Navigation was superseded.');
      write({id:a.id,result:result ?? {}});
      if (a.op === 'hello') helloComplete = true;
    } catch (error) {
      replyError(a.id, (superseded() || controller?.signal.aborted) ? new Fault('cancelled','Navigation was superseded.') : error);
    } finally {mark('operation-end',{lane:a.op==='stop'?'stop':'regular'});}
  }
  function accept(a) {
    let id = null;
    try {
      id = identifier(a?.id); requireThat(a.v === 1, 'Unsupported companion protocol.', 'incompatible');
      if (a.op !== 'hello') {
        requireThat(helloComplete, 'Complete the hello handshake before sending requests.', 'handshake_required');
        requireThat(a.environmentId === config.environmentId, 'Environment identity mismatch.', 'identity_mismatch');
      }
      if (a.op === 'cancel-read') {
        identifier(a.requestId, 'read request id');
        reads.get(a.requestId)?.abort();
        return; // One-way control: no admission slot, journal or mutation dispatch.
      }
      requireThat(!reads.has(id), 'Duplicate active read id.');
      if (a.op !== 'thread-preview') backend.cancelPreview?.();
      const lane = a.op === 'stop' ? lanes.stop : lanes.regular;
      requireThat(lane.pending < lane.limit, 'Too many pending companion requests.', 'backpressure');
      let generation = null;
      if (NAVIGATION.has(a.op)) {
        if (a.op === 'watch') identifier(a.threadId, 'thread id');
        else requireThat(typeof a.cursor === 'string' && a.cursor.length > 0, 'Missing history cursor.');
        // Cancel at admission, before waiting for the normal lane. The backend
        // owns aborting the read and guarding installation of its stale result.
        generation = ++navigation;
        backend.cancelNavigation();
      }
      const controller = READS.has(a.op) ? new AbortController() : null;
      if (controller) reads.set(id, controller);
      lane.pending++;
      mark('operation-admitted',{lane:a.op==='stop'?'stop':'regular'});
      lane.tail = lane.tail.then(() => {
        if (ended) return;
        const work = () => handle(a, generation, controller);
        return backend.read && controller ? backend.read(controller.signal, work) : work();
      })
        .catch(fail).finally(() => { lane.pending--; if (reads.get(id) === controller) reads.delete(id); });
    } catch (error) { replyError(id, error); }
  }
  function receive(chunk) {
    try {
      buffer = Buffer.concat([buffer,chunk]);
      let end;
      while (!ended && (end = buffer.indexOf(10)) >= 0) {
        requireThat(end <= LIMIT.input,'Companion input exceeds the byte limit.','too_large');
        const line = buffer.subarray(0,end); buffer = buffer.subarray(end+1);
        if (line.length) accept(JSON.parse(line.toString('utf8')));
      }
      requireThat(buffer.length <= LIMIT.input,'Unterminated companion input exceeds its limit.','too_large');
    } catch (error) { fail(error); }
  }
  input.on('data', receive); input.on('end', close); input.on('error', fail);
  return { close };
}
// The host installer selects a release through current/. Node resolves that
// symlink for import.meta.url but leaves argv[1] as the invoked client path.
if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  run().catch(e => { process.stderr.write(`t3oxide: ${e instanceof Fault ? e.message : 'Could not initialize host configuration.'}\n`); process.exitCode = 1; });
}
