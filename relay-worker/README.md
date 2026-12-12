# concat-relay

A Cloudflare Worker that lets an AI's MCP connector reach Concat running on a
phone, without opening a port on the phone and without a tunnel daemon.

```
   Concat on the phone                     this Worker                 the AI
   ─────────────────────                   ───────────                 ──────
   wss://<worker>/app  ──────────────▶  ┌──────────────┐
   Bearer <link token>                  │ Durable      │  ◀──── https://<worker>/v1/mcp
                                        │ Object, one  │        Bearer <link token>
   answers each JSON-RPC call ◀──────── │ per link     │  ────▶ the reply
                                        └──────────────┘
```

The phone only ever makes an **outbound** connection, so the link works on
mobile data, behind CGNAT, on any network. The AI talks **Streamable HTTP** at
`/v1/mcp`, which is what Claude's custom connectors and ChatGPT's custom MCP
servers speak.

## Deploy

```sh
npm install -g wrangler        # once
wrangler login                 # the account that will host it
cd relay-worker
wrangler deploy                # prints https://<name>.<subdomain>.workers.dev
```

Nothing to configure and no secrets to set: the link token is minted by the app,
never stored here. `wrangler.toml` binds one Durable Object class, `Relay`, with
SQLite storage, which is what the Workers **free** plan allows (100,000
requests a day).

Point the app at the deployed origin (`https://<name>.<subdomain>.workers.dev`).
The AI gets `https://<name>.<subdomain>.workers.dev/v1/mcp`.

## Endpoints

| Endpoint | Who | What |
|---|---|---|
| `WS /app` | Concat | The app's socket. It presents the link token and answers the calls the relay forwards. One socket per link; a second replaces the first. |
| `POST /v1/mcp` | the AI | One JSON-RPC message in, the app's answer out. A notification (no `id`) is forwarded and answered `202`. |
| `DELETE /v1/mcp` | the AI | Ends the link for this token (`410` afterwards). The app's "new link" button does the same by reconnecting with a new token. |
| `GET /` | anyone | A few facts about the relay. No secrets. |

The token is read from `Authorization: Bearer <token>` first, then
`?token=<token>`, then `/v1/mcp/<token>`. Prefer the header: a URL ends up in
logs, screenshots and browser history. Claude's connector supports
"API key → Authorization: Bearer" directly, so the header is enough there.

## What it does and does not do

- **Carries bytes.** It reads only the JSON-RPC `id` to match a reply to its
  call. It does not know what a tool is, so a new tool or a new MCP revision
  cannot break it. Every tool, every schema and every refusal stays in the app
  (`concat-mcp` + `concat-api`), where it already is.
- **One link, one editor.** The Durable Object is named by the token's SHA-256,
  so the token itself is never an id and never a log line.
- **Bounded.** 2 MB request, 1.5 MB reply (a 1280 px preview frame fits), 30 s
  wait per call, 120 calls a minute per link, one app socket per link. A call
  that the app does not answer becomes a JSON-RPC error the AI can read, not a
  hung request.
- **No streaming.** Progress notifications from the app to the AI are not
  carried yet (the app's tools answer synchronously; `export_wait` is a poll).
  A long export should be followed with `export_status`, which the app's own
  tool descriptions already say.
- **No OAuth.** The token in the header is the whole of the authorization. That
  is the trade for a link that can be rotated from the phone in one tap.

## Tests

```sh
node --test relay.test.mjs
```

Thirteen tests over the logic in `relay.js`: the answer coming back
unchanged, notifications, a timeout, an oversized body, a batch, a broken body,
the minute ceiling, revocation, an oversized reply, socket replacement, and the
app going away mid-call. No Cloudflare account and no network needed.

## Files

| File | What it is |
|---|---|
| `relay.js` | The logic: the pending calls, the limits, the counters. Plain JavaScript, no Cloudflare globals. |
| `worker.js` | The Worker and the Durable Object around it: routing, the token, the WebSocket, the HTTP call. |
| `wrangler.toml` | The binding and the migration the free plan needs. |
| `relay.test.mjs` | The tests. |
