# v2rayA Internal REST API

This document describes the internal HTTP/REST API of the
[v2rayA]([https://v2raya.org](https://github.com/v2rayA/v2rayA)) daemon as consumed by `v2actl`. Everything here
mirrors the actual implementation:

- [`src/api/models.rs`](../src/api/models.rs) — the data structures and their
  exact JSON field names.
- [`src/api/endpoints.rs`](../src/api/endpoints.rs) — the request bodies,
  query parameters and response shapes of every endpoint.
- [`src/api/client.rs`](../src/api/client.rs) — the transport concerns
  (authentication, the shared envelope, retries and recovery).

## Overview

### Base URL

The daemon listens on `http://localhost:2017` by default
(`config::DEFAULT_URL`). Override it via the `url` key in
`~/.config/v2actl/config.toml` or with `v2actl login --url <url>`.

```toml
# ~/.config/v2actl/config.toml
url = "http://localhost:2017"
```

### Transport

- Plain blocking HTTP with `Content-Type: application/json` on every request
  that carries a body.
- The client is built with `.no_proxy()`, so it deliberately ignores
  `HTTP_PROXY`/`HTTPS_PROXY` and never tunnels through the proxy it manages.
- The default per-request timeout is 30 seconds.

### Response envelope

Every JSON endpoint wraps its payload in a uniform envelope:

```json
{
  "code": "SUCCESS",
  "message": "ok",
  "errorCode": "",
  "data": {}
}
```

| Field | Type | Description |
| --- | --- | --- |
| `code` | `string` | `"SUCCESS"` or `"FAIL"`. |
| `message` | `string \| null` | Human-readable message. May be `null` or absent; both decode to `""`. |
| `errorCode` | `string \| null` | Machine-readable error code. May be `null` or absent; both decode to `""`. |
| `data` | `any \| null` | Payload. Missing or `null` decodes to no value. |

The decoding is deliberately tolerant: v2rayA frequently emits explicit `null`s
(for example `"message": null` in the `/api/login` response), and the client
accepts both `null` and omission for every optional field.

A successful call always carries `code == "SUCCESS"`; a failed call carries
`code == "FAIL"` together with `errorCode` and/or `message`.

```json
{ "code": "SUCCESS", "data": { "token": "eyJhbGciOiJIUzI1NiJ9.payload.sig" }, "message": null }
```

```json
{ "code": "FAIL", "message": "busy", "errorCode": "REQUEST_IN_PROGRESS" }
```

> **Exception:** `GET /api/logger` does **not** use the envelope. It returns the
> raw log as `text/plain`.

### Error codes

| `errorCode` | Meaning | Client behaviour |
| --- | --- | --- |
| `SESSION_INVALID` | The JWT token has expired or is no longer valid. | Transparent single re-login, then the request is retried once. |
| `REQUEST_IN_PROGRESS` | The daemon is busy reconfiguring. | Only for `GET` requests: retried up to 3 times with delays of 400 ms, 800 ms and 1600 ms. |

Any other non-`SUCCESS` envelope is surfaced as an API error carrying `code` and
`message`.

## Authentication

### `POST /api/login`

Authenticate and obtain a JWT token.

**Request body**

```json
{
  "username": "alice",
  "password": "secret"
}
```

**Response** — the token is returned in `data.token`:

```json
{
  "code": "SUCCESS",
  "data": { "token": "eyJhbGciOiJIUzI1NiJ9.payload.sig" },
  "message": null
}
```

A missing or `null` `token` decodes to an empty string so the caller can report
a clear error instead of a parse failure.

### Authorization header

Every subsequent request carries the token verbatim:

```http
Authorization: eyJhbGciOiJIUzI1NiJ9.payload.sig
```

> **Important:** the header value is the **raw JWT without the `Bearer `
> prefix**. Sending `Authorization: Bearer <token>` will be rejected.

### Token expiry

v2rayA signals an expired or invalid session in one of two ways:

- an HTTP **`401 Unauthorized`** response, or
- an HTTP `200 OK` envelope with `code == "FAIL"` and
  `errorCode == "SESSION_INVALID"`.

In both cases the client reads the stored password from the secret store,
calls `POST /api/login` again, saves the fresh token and replays the original
request **exactly once**. If the retry still fails, the request is reported as
an authentication error (`UNAUTHORIZED`).

## Endpoints Reference

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/version` | Daemon and core versions, capability flags. |
| `GET` | `/api/touch` | Full state: running, subscriptions, servers, connections. |
| `POST` | `/api/v2ray` | Start the core and the transparent proxy. |
| `DELETE` | `/api/v2ray` | Stop the core and the transparent proxy. |
| `PUT` | `/api/outboundConnections` | Assign a node list to an outbound. |
| `PUT` | `/api/outboundSelection` | Pin (or reset) one node inside a balancer group. |
| `GET` | `/api/outbounds` | Names of all configured outbounds. |
| `GET` | `/api/outbound` | Settings of a single outbound (`?outbound=<name>`). |
| `PUT` | `/api/subscription` | Update one subscription (flat `Which` body). |
| `POST` | `/api/import` | Import a subscription URL or a raw share link. |
| `GET` | `/api/nodeLatency` | TCP latency of the given nodes. |
| `GET` | `/api/httpLatency` | HTTP latency of the given nodes. |
| `GET` | `/api/logger` | Read core logs from a byte offset (`text/plain`). |

> **Note on naming.** This implementation has no `/api/connection` or
> `/api/pingLatency` endpoints. "Connecting" a node is done with
> `PUT /api/outboundConnections` plus `PUT /api/outboundSelection`, and the TCP
> latency endpoint is `/api/nodeLatency`.

---

### `GET /api/version`

Daemon and core versions plus capability flags. Takes no parameters.

**Response `data`**

```json
{
  "version": "2.2.6.7",
  "coreVersion": "1.8.24",
  "os": "linux",
  "isRoot": true,
  "tunSupported": false,
  "lite": 0
}
```

| Field | Type | Description |
| --- | --- | --- |
| `version` | `string` | v2rayA daemon version. |
| `coreVersion` | `string \| null` | Core (xray/v2ray) version; may be absent. |
| `os` | `string` | Host operating system. |
| `isRoot` | `bool` | Whether the daemon runs as root. |
| `tunSupported` | `bool` | Whether TUN mode is supported. |
| `lite` | `integer` | v2rayA "lite" mode flag. |

**Notes**

- `coreVersion` is the only optional field; all others fall back to a default
  when absent.

---

### `GET /api/touch`

Returns the complete state of the daemon: whether the core runs, whether
networking is paused, every standalone server and subscription, and the current
connections. Takes no parameters.

**Response `data`**

```json
{
  "running": true,
  "networkPaused": false,
  "touch": {
    "servers": [
      {
        "id": 9,
        "name": "Root Node",
        "address": "r.example:80",
        "net": "tcp",
        "pingLatency": "77ms",
        "connected": true
      }
    ],
    "subscriptions": [
      {
        "id": 1,
        "remarks": "My subscription",
        "profileTitle": "profile",
        "host": "example.com",
        "address": "https://example.com/sub",
        "status": "success",
        "info": "last updated just now",
        "servers": [
          {
            "id": 1,
            "name": "Node A",
            "address": "a.example:443",
            "net": "ws",
            "pingLatency": "12ms",
            "connected": true
          }
        ],
        "autoSelect": false
      }
    ],
    "connectedServer": [
      { "_type": "subscriptionServer", "id": 1, "sub": 0, "outbound": "proxy" }
    ]
  }
}
```

**Notes**

- `running` — whether the core is running.
- `networkPaused` — whether networking is paused.
- `touch.servers` — standalone servers (`_type: "server"`).
- `touch.subscriptions` — subscriptions (`_type: "subscription"`), each with
  its own nested `servers` (`_type: "subscriptionServer"`).
- `touch.connectedServer` — the nodes currently assigned to outbounds, **one
  entry per outbound**. Each entry is a [`Which`](#which) and carries an
  `outbound` field; the member the backend flagged with `selected: true` is the
  pinned/active one.
- **Indexing:** `id` values are **1-based positions** in their arrays
  (`id = index + 1`). Inside a `Which`, `id` is the 1-based server index and
  `sub` is the **0-based** subscription index. See
  [Domain Types](#domain-types).
- `connectedServer` reflects *membership* only; the true pinned selection of a
  group lives in `GET /api/outbound` as `setting.selected`.

---

### `POST /api/v2ray`

Start the core and the transparent proxy.

**Request body**

```json
{}
```

**Response** — a normal envelope; `data` is typically `null`:

```json
{ "code": "SUCCESS", "message": "ok", "data": null }
```

**Notes**

- If the request fails at the transport level (the daemon may drop the socket
  while reconfiguring routes), the client does **not** fail immediately: it
  polls `GET /api/touch` every 500 ms for up to 15 seconds until `running` is
  `true` and `connectedServer` is non-empty.

---

### `DELETE /api/v2ray`

Stop the core and the transparent proxy. Takes no request body.

**Response**

```json
{ "code": "SUCCESS", "message": "ok", "data": null }
```

---

### `PUT /api/outboundConnections`

Assign a list of nodes to an outbound. This is how a node becomes a *member* of
an outbound group (the `proxy` or `extra` outbound, for example).

**Request body**

```json
{
  "outbound": "proxy",
  "touches": [
    { "_type": "subscriptionServer", "id": 2, "sub": 0, "outbound": "proxy" }
  ]
}
```

| Field | Type | Description |
| --- | --- | --- |
| `outbound` | `string` | Target outbound name (e.g. `proxy`, `extra`). |
| `touches` | `Which[]` | The nodes to assign. |

**Response** — a normal envelope.

**Notes**

- Each element of `touches` is a full [`Which`](#which); the CLI sets its
  `outbound` field to match the target.
- As with `POST /api/v2ray`, a transport-level failure triggers the
  `wait_connected` recovery poll (500 ms interval, 15 s timeout).

---

### `PUT /api/outboundSelection`

Pin one node inside an outbound's balancer group, or reset the selection. This
is what switches the *active* node (`manual` mode).

**Request body** — to pin a node:

```json
{
  "outbound": "proxy",
  "which": { "_type": "subscriptionServer", "id": 2, "sub": 0, "outbound": "proxy" }
}
```

To reset the selection back to automatic balancing, send `which` as `null`:

```json
{ "outbound": "proxy", "which": null }
```

**Response** — a normal envelope.

**Notes**

- The pinned node is reflected in `GET /api/outbound` as `setting.selected`
  (a full share link). While `selected` is non-empty the group is in `manual`
  mode; otherwise it balances according to `setting.type`.

---

### `GET /api/outbounds`

Names of all configured outbounds. Takes no parameters.

**Response `data`** — either an object with an `outbounds` array, or a bare
array:

```json
{ "outbounds": ["proxy", "direct", "extra"] }
```

**Notes**

- The client accepts both shapes, and array items may be either plain strings or
  objects with a `name` field (`{"name": "proxy"}`); both are normalised to the
  outbound name.

---

### `GET /api/outbound?outbound=<name>`

Settings of a single outbound.

**Query parameters**

| Parameter | Required | Description |
| --- | --- | --- |
| `outbound` | yes | Outbound name, e.g. `proxy`. |

**Response `data`** — the settings are nested under a `setting` key:

```json
{
  "setting": {
    "probeURL": "https://www.gstatic.com/generate_204",
    "probeInterval": "60s",
    "type": "leastping",
    "selected": "hysteria2://user:pass@msk.example:8443?security=tls&sni="
  }
}
```

| Field | Type | Description |
| --- | --- | --- |
| `probeURL` | `string` | Probe URL used by the balancer. |
| `probeInterval` | `string` | Probe interval, e.g. `60s`. |
| `type` | `string` | Balancer type: `leastping`, `leastload`, `roundrobin`, `random`. |
| `selected` | `string \| null` | The pinned server as a full share link; empty when the group balances. |

**Notes**

- Do **not** decode `data` directly as the setting object — it is always wrapped
  in `{"setting": { ... }}`. A missing or `null` `setting` degrades to defaults
  rather than failing.

---

### `PUT /api/subscription`

Update one subscription (re-fetch it from its source).

**Request body** — a **flat** object: the `Which` fields sit at the top level,
optionally alongside `bypassProxy`:

```json
{ "_type": "subscription", "id": 3 }
```

```json
{ "_type": "subscription", "id": 3, "bypassProxy": true }
```

| Field | Type | Description |
| --- | --- | --- |
| `_type` | `string` | Always `"subscription"`. |
| `id` | `integer` | Subscription id (1-based position in `touch.subscriptions`). |
| `bypassProxy` | `bool` | Optional. When `true`, the download bypasses the proxy. Omitted when `false`. |

**Response** — a normal envelope.

> **Important:** the body must **not** nest the reference under a `which` key.
> The daemon (and the web UI) expect the flat form
> `{"_type": "subscription", "id": <id>}` — unlike `POST /api/import`, which
> *does* use a nested `which`.

---

### `POST /api/import`

Import a subscription URL or a raw share link.

**Request body**

```json
{
  "url": "https://example.com/sub",
  "which": null,
  "bypassProxy": false
}
```

| Field | Type | Description |
| --- | --- | --- |
| `url` | `string` | Subscription URL or a raw share link. |
| `which` | `Which \| null` | Nested reference; `null` for a fresh import. |
| `bypassProxy` | `bool` | Whether the download bypasses the proxy. |

**Response** — a normal envelope.

> **Important:** unlike `PUT /api/subscription`, here the node reference is a
> **nested** `which` field (sent as `null` for a plain import).

---

### `GET /api/nodeLatency?whiches=<url-encoded json>`

Measure TCP latency for a set of nodes.

**Query parameters**

| Parameter | Required | Description |
| --- | --- | --- |
| `whiches` | yes | URL-encoded JSON array of [`Which`](#which) objects. |

**Example request**

```http
GET /api/nodeLatency?whiches=%5B%7B%22_type%22%3A%22server%22%2C%22id%22%3A1%7D%5D
```

which decodes to `whiches=[{"_type":"server","id":1}]`.

**Response `data`** — an object with a `whiches` array (a bare array is also
accepted). Each element is the input `Which` with its `pingLatency` filled in:

```json
{
  "whiches": [
    { "_type": "subscriptionServer", "id": 1, "sub": 2, "pingLatency": "356ms" }
  ]
}
```

**Notes**

- A successful measurement is a string like `"356ms"`. Backend failures are
  returned as strings starting with a letter, e.g. `"TIMEOUT"` or
  `"server #1 of subscription #4 does not exist; reload the page"`.
- The `sub` index in the reply is 0-based, matching the request.

---

### `GET /api/httpLatency?whiches=<url-encoded json>`

Measure HTTP latency for a set of nodes. Identical request/response shape to
[`GET /api/nodeLatency`](#get-apinodelatencywhichesurl-encoded-json), but the
probe is an HTTP request rather than a TCP connect.

---

### `GET /api/logger?skip=<byte_offset>`

Read the core log from a byte offset.

**Query parameters**

| Parameter | Required | Description |
| --- | --- | --- |
| `skip` | yes | Byte offset to start reading from; `0` reads from the beginning. |

**Response** — **`text/plain`**, *not* the JSON envelope. The body is the raw
log chunk starting at `skip`:

```text
2026/12/28 12:00:00 [Info] v2rayA started
```

**Notes**

- To stream, poll the endpoint repeatedly and advance `skip` by the number of
  bytes received (`skip += chunk.len()`). An empty chunk means no new output.
- The CLI's `v2actl logs --follow` uses a 500 ms polling interval.

## Domain Types

All types below live in [`src/api/models.rs`](../src/api/models.rs).

### `TouchType`

The kind of entity a [`Which`](#which) points at. Serialized as a camelCase
string.

| Value | Meaning |
| --- | --- |
| `"server"` | A standalone server. |
| `"subscription"` | A subscription. |
| `"subscriptionServer"` | A server that belongs to a subscription. |

### `Which`

A lightweight reference to a server or subscription.

```json
{
  "_type": "subscriptionServer",
  "id": 42,
  "sub": 3,
  "pingLatency": "34ms",
  "link": "hysteria2://user:pass@host:8443",
  "outbound": "proxy",
  "selected": true
}
```

| Field | JSON key | Type | Required | Description |
| --- | --- | --- | --- | --- |
| `type_` | `_type` | `TouchType` | yes | Entity kind. |
| `id` | `id` | `integer` | yes | Entity id (see indexing below). |
| `sub` | `sub` | `integer` | no | Owning subscription index (for `subscriptionServer`). |
| `ping_latency` | `pingLatency` | `string` | no | Cached ping latency. Also accepted as `ping_latency`. |
| `link` | `link` | `string` | no | Share link; also accepted as `Link`. |
| `outbound` | `outbound` | `string` | no | Outbound the entity is assigned to. |
| `selected` | `selected` | `bool` | no | Whether the entity is selected inside a balancer group. |

Optional fields are omitted from the serialized JSON when unset, so a bare
reference is compact:

```json
{ "_type": "server", "id": 7 }
```

**Which type requires what**

| `_type` | Required fields | Indexing |
| --- | --- | --- |
| `server` | `id` | `id` = 1-based index in `touch.servers`. No `sub`. |
| `subscription` | `id` | `id` = subscription id (1-based position in `touch.subscriptions`). |
| `subscriptionServer` | `id`, `sub` | `id` = 1-based index in the subscription's `servers`; `sub` = **0-based** index in `touch.subscriptions`. |

> **Indexing caveat.** `TouchServer.id` and `TouchSubscription.id` are **1-based
> positions** (`id = index + 1`). A `Which` carries a 1-based `id` but a
> **0-based** `sub`, so the user-facing `3:1` (subscription 3, server 1) becomes
> `{"_type": "subscriptionServer", "id": 1, "sub": 2}` on the wire.

### `TouchServer`

A fully described server, as returned inside `GET /api/touch`.

| Field | JSON key | Type | Description |
| --- | --- | --- | --- |
| `id` | `id` | `integer` | Server id (1-based position). |
| `type_` | `_type` | `TouchType` | `"server"` or `"subscriptionServer"`. |
| `name` | `name` | `string` | Display name. |
| `address` | `address` | `string` | Host address. |
| `net` | `net` | `string` | Network protocol (`tcp`, `ws`, …). |
| `ping_latency` | `pingLatency` | `string` | Cached ping latency. |
| `sub` | `sub` | `integer \| null` | Owning subscription id. |
| `connected` | `connected` | `bool \| null` | Whether the core currently has an active connection. |

### `TouchSubscription`

A subscription, as returned inside `GET /api/touch`.

| Field | JSON key | Type | Description |
| --- | --- | --- | --- |
| `id` | `id` | `integer` | Subscription id (1-based position). |
| `type_` | `_type` | `TouchType` | `"subscription"`. |
| `remarks` | `remarks` | `string \| null` | Human-readable remark. |
| `profile_title` | `profileTitle` | `string \| null` | Subscription profile title. |
| `host` | `host` | `string` | Subscription host. |
| `address` | `address` | `string` | Subscription URL. |
| `status` | `status` | `string` | Last update status. |
| `info` | `info` | `string` | Informational message (e.g. last update time). |
| `servers` | `servers` | `TouchServer[]` | Servers contained in the subscription. |
| `auto_select` | `autoSelect` | `bool` | Whether the subscription auto-selects the fastest server. |

### `TouchResponse`

The full payload of `GET /api/touch`.

| Field | JSON key | Type | Description |
| --- | --- | --- | --- |
| `running` | `running` | `bool` | Whether the core is running. |
| `network_paused` | `networkPaused` | `bool` | Whether networking is paused. |
| `touch` | `touch` | `TouchData` | Detailed connection state. |

`TouchData` holds `servers` (`TouchServer[]`), `subscriptions`
(`TouchSubscription[]`) and `connectedServer` (`Which[] | null`).

### `OutboundSetting` / `OutboundResponse`

`OutboundSetting` is the inner object of `GET /api/outbound`:

| Field | JSON key | Type | Description |
| --- | --- | --- | --- |
| `probe_url` | `probeURL` | `string` | Probe URL used by the balancer. |
| `probe_interval` | `probeInterval` | `string` | Probe interval. |
| `type_` | `type` | `string` | Balancer type. |
| `selected` | `selected` | `string \| null` | Currently pinned server (share link). |

`OutboundResponse` wraps it as `{"setting": OutboundSetting}`.

### `VersionResponse`

The payload of `GET /api/version` (see the endpoint for field details).

### `ApiEnvelope<T>`

The uniform wrapper described in [Response envelope](#response-envelope).
`code == "SUCCESS"` is the only success condition.
