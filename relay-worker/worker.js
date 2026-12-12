// The Cloudflare Worker: a doorbell the editor app answers.
//
//   the app  ──wss://<worker>/app  (Bearer <link token>)──▶  this Worker
//   the AI   ──https://<worker>/v1/mcp (Bearer <link token>)─▶ this Worker
//
// One Durable Object per link token (keyed by its SHA-256, so the token itself
// is never an id or a log line). The object holds the app's socket and a map of
// the calls waiting for an answer. It carries bytes: it never interprets MCP
// beyond the `id` it correlates on, so a protocol revision or a new tool cannot
// break it.
//
// Deploy: see README.md. Nothing here needs a secret: the link token is minted
// by the app and never stored.

import { RelayCore } from './relay.js';

const CORS = {
  'access-control-allow-origin': '*',
  'access-control-allow-headers': 'authorization, content-type, accept, mcp-protocol-version, mcp-session-id',
  'access-control-allow-methods': 'POST, GET, DELETE, OPTIONS',
  'access-control-expose-headers': 'mcp-session-id',
};

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method === 'OPTIONS') return new Response(null, { status: 204, headers: CORS });
    if (url.pathname === '/' || url.pathname === '/healthz') {
      return json({
        name: 'concat-relay',
        ok: true,
        app: '/app (WebSocket)',
        mcp: '/v1/mcp (Streamable HTTP, POST)',
      });
    }
    const token = linkToken(request, url);
    if (!token) return unauthorized('this endpoint needs the link token the editor shows');
    if (!looksLikeToken(token)) return unauthorized('that is not a link token');
    // The token never reaches the object: the object's name is its digest.
    const name = await digest(token);
    const stub = env.RELAY.get(env.RELAY.idFromName(name));
    const path = url.pathname === '/app' ? '/app' : url.pathname.startsWith('/v1/mcp') ? '/mcp' : null;
    if (!path) return new Response('not found', { status: 404, headers: CORS });
    // A clean request: no token in its URL, no token in its headers, nothing for
    // a log to keep.
    const inner = new Request('https://relay.internal' + path, {
      method: request.method,
      headers: pick(request.headers, ['upgrade', 'content-type', 'accept', 'mcp-protocol-version', 'user-agent']),
      body: request.method === 'GET' || request.method === 'DELETE' ? undefined : request.body,
      duplex: 'half',
    });
    return stub.fetch(inner);
  },
};

/** One link: the app's socket, the calls waiting on it, and the counters. */
export class Relay {
  constructor(state, env) {
    this.state = state;
    this.env = env;
    this.core = new RelayCore();
  }

  /** After a hibernation the object is new but its sockets are not. */
  adopt() {
    for (const socket of this.state.getWebSockets()) {
      if (!this.core.sockets.includes(socket)) this.core.attach(socket);
    }
  }

  async fetch(request) {
    this.adopt();
    const url = new URL(request.url);
    if (url.pathname === '/app') return this.app(request);
    if (url.pathname === '/mcp') return this.mcp(request);
    if (url.pathname === '/status') return json(this.core.status(), CORS);
    return new Response('not found', { status: 404 });
  }

  app(request) {
    if ((request.headers.get('upgrade') || '').toLowerCase() !== 'websocket') {
      return new Response('the app connects with a WebSocket', { status: 426, headers: CORS });
    }
    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);
    this.state.acceptWebSocket(server);
    this.core.attach(server);
    return new Response(null, { status: 101, webSocket: client });
  }

  webSocketMessage(socket, message) {
    const text = typeof message === 'string' ? message : new TextDecoder().decode(message);
    this.core.fromApp(text);
  }

  webSocketClose(socket) {
    this.core.detach(socket);
  }

  webSocketError(socket) {
    this.core.detach(socket);
  }

  async mcp(request) {
    if (request.method === 'DELETE') {
      this.core.revoke();
      return json({ revoked: true }, CORS);
    }
    if (request.method !== 'POST') {
      return new Response('POST one JSON-RPC message', { status: 405, headers: { allow: 'POST, DELETE', ...CORS } });
    }
    const body = await request.text();
    const reply = await this.core.call(body);
    if (reply.status === 202) return new Response(null, { status: 202, headers: CORS });
    return new Response(reply.body, {
      status: reply.status,
      headers: { 'content-type': 'application/json', ...CORS },
    });
  }
}

function json(value, extra = {}) {
  return new Response(JSON.stringify(value), {
    status: 200,
    headers: { 'content-type': 'application/json', ...extra },
  });
}

function unauthorized(why) {
  return new Response(JSON.stringify({ error: why }), {
    status: 401,
    headers: { 'content-type': 'application/json', 'www-authenticate': 'Bearer', ...CORS },
  });
}

/** The token, from the header a connector can send or the path a URL can carry. */
function linkToken(request, url) {
  const header = request.headers.get('authorization') || '';
  const bearer = header.toLowerCase().startsWith('bearer ') ? header.slice(7).trim() : '';
  if (bearer) return bearer;
  const query = url.searchParams.get('token');
  if (query) return query;
  const path = url.pathname.match(/^\/v1\/mcp\/([A-Za-z0-9_-]{32,})$/);
  return path ? path[1] : '';
}

/** 32 characters of base64url at least: 192 bits, and the app mints 256. */
function looksLikeToken(token) {
  return typeof token === 'string' && /^[A-Za-z0-9_-]{32,128}$/.test(token);
}

async function digest(token) {
  const bytes = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(token));
  return [...new Uint8Array(bytes)].map((byte) => byte.toString(16).padStart(2, '0')).join('');
}

function pick(headers, names) {
  const out = new Headers();
  for (const name of names) {
    const value = headers.get(name);
    if (value) out.set(name, value);
  }
  return out;
}
