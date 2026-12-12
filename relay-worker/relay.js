// The relay's logic, with no Cloudflare globals in it, so a plain `node --test`
// can exercise it. `worker.js` is the thin Cloudflare shell around this.
//
// One job: carry one JSON-RPC message from an MCP client (an AI's connector) to
// the editor app over a WebSocket the app opened, and carry the app's reply
// back. It never interprets MCP beyond the `id` it correlates on, so a protocol
// revision cannot break it and every tool stays the app's business.

export const LIMITS = {
  /** The largest request body the relay will carry, bytes. */
  body: 2_000_000,
  /** The largest reply it will hand back, bytes. A 1280 px preview frame fits. */
  reply: 1_500_000,
  /** How long an MCP call waits for the app before giving up, ms. */
  timeoutMs: 30_000,
  /** Calls allowed per minute for one link. */
  perMinute: 120,
  /** App sockets kept per link. One app, one socket; a second replaces it. */
  sockets: 1,
};

/** A JSON-RPC error, shaped as the protocol wants it. */
export function jsonRpcError(id, code, message) {
  return JSON.stringify({ jsonrpc: '2.0', id: id ?? null, error: { code, message } });
}

export class RelayCore {
  constructor(limits = LIMITS, now = () => Date.now()) {
    this.limits = { ...LIMITS, ...limits };
    this.now = now;
    this.sockets = [];
    this.pending = new Map();
    this.calls = [];
    this.closed = false;
    this.stats = { requests: 0, notifications: 0, refused: 0, timeouts: 0 };
  }

  /** The app has opened (or re-opened) its socket. */
  attach(socket) {
    if (this.closed) return false;
    this.sockets.push(socket);
    while (this.sockets.length > this.limits.sockets) {
      const oldest = this.sockets.shift();
      try {
        oldest.close(4001, 'replaced by a newer connection');
      } catch {
        // already gone
      }
    }
    return true;
  }

  detach(socket) {
    this.sockets = this.sockets.filter((each) => each !== socket);
    for (const [, settle] of this.pending) settle(null);
    this.pending.clear();
  }

  /** The link is dead for good: the app rotated it or asked to stop. */
  revoke() {
    this.closed = true;
    for (const socket of this.sockets) {
      try {
        socket.close(4000, 'the link was revoked');
      } catch {
        // already gone
      }
    }
    this.sockets = [];
    for (const [, settle] of this.pending) settle(null);
    this.pending.clear();
  }

  get connected() {
    return !this.closed && this.sockets.length > 0;
  }

  /** A message from the app: a reply to a call we forwarded. */
  fromApp(text) {
    let parsed;
    try {
      parsed = JSON.parse(text);
    } catch {
      return;
    }
    const id = parsed && parsed.id;
    if (id === undefined || id === null) return;
    const settle = this.pending.get(String(id));
    if (!settle) return;
    this.pending.delete(String(id));
    settle(typeof text === 'string' ? text : JSON.stringify(parsed));
  }

  withinRate() {
    const now = this.now();
    this.calls = this.calls.filter((at) => now - at < 60_000);
    if (this.calls.length >= this.limits.perMinute) return false;
    this.calls.push(now);
    return true;
  }

  /**
   * One MCP request from a client. Returns `{status, body}` for the HTTP reply,
   * or `{status: 202}` for a notification, which has no answer.
   */
  async call(body) {
    this.stats.requests += 1;
    if (this.closed) {
      this.stats.refused += 1;
      return { status: 410, body: jsonRpcError(null, -32000, 'this link was revoked; ask the editor for a new one') };
    }
    if (typeof body !== 'string' || body.length === 0) {
      this.stats.refused += 1;
      return { status: 400, body: jsonRpcError(null, -32700, 'the request is empty') };
    }
    if (body.length > this.limits.body) {
      this.stats.refused += 1;
      return { status: 413, body: jsonRpcError(null, -32600, `the request is larger than ${this.limits.body} bytes`) };
    }
    let parsed;
    try {
      parsed = JSON.parse(body);
    } catch {
      this.stats.refused += 1;
      return { status: 400, body: jsonRpcError(null, -32700, 'the request is not JSON') };
    }
    if (Array.isArray(parsed)) {
      this.stats.refused += 1;
      return { status: 400, body: jsonRpcError(null, -32600, 'batches are not carried; send one message at a time') };
    }
    if (!this.withinRate()) {
      this.stats.refused += 1;
      return { status: 429, body: jsonRpcError(parsed.id, -32000, `more than ${this.limits.perMinute} calls a minute on this link`) };
    }
    const socket = this.sockets[this.sockets.length - 1];
    if (!socket) {
      this.stats.refused += 1;
      return {
        status: 503,
        body: jsonRpcError(parsed.id, -32000, 'the editor is not connected: open Concat and turn its AI link on'),
      };
    }
    const isNotification = parsed.id === undefined || parsed.id === null;
    if (isNotification) {
      this.stats.notifications += 1;
      socket.send(body);
      return { status: 202 };
    }
    const key = String(parsed.id);
    const reply = await new Promise((settle) => {
      const timer = setTimeout(() => {
        this.pending.delete(key);
        this.stats.timeouts += 1;
        settle(null);
      }, this.limits.timeoutMs);
      this.pending.set(key, (text) => {
        clearTimeout(timer);
        settle(text);
      });
      try {
        socket.send(body);
      } catch (error) {
        clearTimeout(timer);
        this.pending.delete(key);
        settle(null);
      }
    });
    if (reply === null) {
      const why = this.sockets.length
        ? `the editor did not answer within ${Math.round(this.limits.timeoutMs / 1000)}s`
        : 'the editor closed the connection before answering';
      return { status: this.sockets.length ? 504 : 503, body: jsonRpcError(parsed.id, -32000, why) };
    }
    if (reply.length > this.limits.reply) {
      return {
        status: 502,
        body: jsonRpcError(parsed.id, -32000, `the reply is ${reply.length} bytes, over the relay's ${this.limits.reply}; ask for a smaller frame`),
      };
    }
    return { status: 200, body: reply };
  }

  /** What the app's settings screen shows: connected or not, and the counters. */
  status() {
    return { connected: this.connected, revoked: this.closed, ...this.stats };
  }
}
