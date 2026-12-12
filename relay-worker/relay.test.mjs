// The relay's logic, run with node's own test runner: `node --test test/`.
// No Cloudflare account, no network, no wrangler.

import { test } from 'node:test';
import assert from 'node:assert/strict';

import { RelayCore, LIMITS } from './relay.js';

class FakeSocket {
  constructor(core, { echo = true, reply = null } = {}) {
    this.core = core;
    this.echo = echo;
    this.custom = reply;
    this.sent = [];
    this.closed = null;
  }

  send(text) {
    this.sent.push(text);
    if (this.custom) {
      queueMicrotask(() => this.core.fromApp(this.custom(text)));
      return;
    }
    if (!this.echo) return;
    const message = JSON.parse(text);
    if (message.id === undefined) return;
    queueMicrotask(() =>
      this.core.fromApp(JSON.stringify({ jsonrpc: '2.0', id: message.id, result: { echoed: true } })),
    );
  }

  close(code, reason) {
    this.closed = { code, reason };
  }
}

const call = (id = 1, method = 'tools/list') =>
  JSON.stringify({ jsonrpc: '2.0', id, method, params: {} });

test('a call with no app connected is a 503 that says what to do', async () => {
  const core = new RelayCore();
  const reply = await core.call(call());
  assert.equal(reply.status, 503);
  assert.match(reply.body, /editor is not connected/);
});

test('a call is carried to the app and its answer comes back unchanged', async () => {
  const core = new RelayCore();
  const socket = new FakeSocket(core);
  core.attach(socket);
  const reply = await core.call(call(7, 'tools/call'));
  assert.equal(reply.status, 200);
  const parsed = JSON.parse(reply.body);
  assert.equal(parsed.id, 7);
  assert.deepEqual(parsed.result, { echoed: true });
  assert.equal(JSON.parse(socket.sent[0]).method, 'tools/call');
});

test('a notification is forwarded and answered 202, as MCP expects', async () => {
  const core = new RelayCore();
  const socket = new FakeSocket(core);
  core.attach(socket);
  const reply = await core.call(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }));
  assert.equal(reply.status, 202);
  assert.equal(reply.body, undefined);
  assert.equal(socket.sent.length, 1);
});

test('an app that never answers is a 504 inside the wait, not a hung request', async () => {
  const core = new RelayCore({ timeoutMs: 25 });
  const socket = new FakeSocket(core, { echo: false });
  core.attach(socket);
  const started = Date.now();
  const reply = await core.call(call());
  assert.equal(reply.status, 504);
  assert.match(reply.body, /did not answer/);
  assert.ok(Date.now() - started < 2_000);
  assert.equal(core.pending.size, 0, 'the pending call is cleaned up');
});

test('a body over the limit is refused before it reaches the app', async () => {
  const core = new RelayCore({ body: 100 });
  const socket = new FakeSocket(core);
  core.attach(socket);
  const reply = await core.call(JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'x'.repeat(200) }));
  assert.equal(reply.status, 413);
  assert.equal(socket.sent.length, 0);
});

test('a batch is refused with a reason instead of being half carried', async () => {
  const core = new RelayCore();
  core.attach(new FakeSocket(core));
  const reply = await core.call(JSON.stringify([{ jsonrpc: '2.0', id: 1, method: 'a' }]));
  assert.equal(reply.status, 400);
  assert.match(reply.body, /batches/);
});

test('a broken body is a parse error, not a crash', async () => {
  const core = new RelayCore();
  core.attach(new FakeSocket(core));
  assert.equal((await core.call('{not json')).status, 400);
  assert.equal((await core.call('')).status, 400);
});

test('one link cannot be used as a free-for-all: the minute has a ceiling', async () => {
  const core = new RelayCore({ perMinute: 2 });
  core.attach(new FakeSocket(core));
  assert.equal((await core.call(call(1))).status, 200);
  assert.equal((await core.call(call(2))).status, 200);
  const third = await core.call(call(3));
  assert.equal(third.status, 429);
  assert.match(third.body, /a minute/);
});

test('a revoked link refuses everything and hangs up on the app', async () => {
  const core = new RelayCore();
  const socket = new FakeSocket(core);
  core.attach(socket);
  core.revoke();
  assert.deepEqual(socket.closed, { code: 4000, reason: 'the link was revoked' });
  const reply = await core.call(call());
  assert.equal(reply.status, 410);
  assert.equal(core.connected, false);
});

test('a reply too large for the relay is refused with advice, not truncated', async () => {
  const core = new RelayCore({ reply: 120 });
  const socket = new FakeSocket(core, {
    reply: (text) =>
      JSON.stringify({ jsonrpc: '2.0', id: JSON.parse(text).id, result: { png: 'A'.repeat(500) } }),
  });
  core.attach(socket);
  const reply = await core.call(call());
  assert.equal(reply.status, 502);
  assert.match(reply.body, /smaller frame/);
});

test('a second app socket replaces the first, so one link is one editor', async () => {
  const core = new RelayCore();
  const first = new FakeSocket(core);
  const second = new FakeSocket(core);
  core.attach(first);
  core.attach(second);
  assert.deepEqual(first.closed, { code: 4001, reason: 'replaced by a newer connection' });
  assert.equal(core.sockets.length, 1);
  assert.equal(core.sockets[0], second);
});

test('an app that goes away answers the calls it was holding', async () => {
  const core = new RelayCore({ timeoutMs: 5_000 });
  const socket = new FakeSocket(core, { echo: false });
  core.attach(socket);
  const pending = core.call(call(9));
  await new Promise((resolve) => setTimeout(resolve, 10));
  core.detach(socket);
  const reply = await pending;
  assert.equal(reply.status, 503);
  assert.match(reply.body, /closed the connection/);
});

test('the limits the worker ships with are the ones this file tested', () => {
  assert.equal(LIMITS.perMinute, 120);
  assert.equal(LIMITS.timeoutMs, 30_000);
  assert.ok(LIMITS.reply > 1_000_000, 'a 1280 px frame fits');
});
