# express-guru

**Express-style HTTP framework for Rust** — method routing with path parameters and wildcards, middleware chains with `next()`, mounted sub-routers, query parsing and a dependency-free HTTP/1.1 server on `std::net` with real end-to-end socket tests.

For small services, internal tools and embeddable HTTP endpoints in Rust that want Express's mental model — a router, middleware and handlers — without async runtimes or a dependency tree.

## Install

```toml
[dependencies]
express-guru = "0.1"
```

Dependencies: `serde_json` only.

## Usage

```rust
use express_guru::{Request, Response, Router};

let app = Router::new()
    .get("/ping", |_request, next| {
        let _ = next;
        Response::json(200, &serde_json::json!({"pong": true}))
    })
    .get("/users/:id", |request, next| {
        let _ = next;
        let id = request.param("id").unwrap_or("?").to_string();
        Response::json(200, &serde_json::json!({"id": id}))
    })
    .post("/users", |request, next| {
        let _ = next;
        match request.body_json() {
            Some(body) => Response::json(201, &body),
            None => Response::text(400, "invalid JSON"),
        }
    });

let mut request = Request::new("GET", "/users/42");
let response = app.dispatch(&mut request);
assert_eq!(response.status, 200);
```

## Routing

- **Parameters** — `/users/:id` fills `request.params` (`request.param("id")`).
- **Wildcards** — `/files/*` matches the rest of the path.
- **Methods** — `.get`, `.post`, `.put`, `.delete`, `.patch`; a path matched with a wrong method yields `405 Method Not Allowed`, an unmatched path yields the Express-flavored `Cannot GET /path`.
- **Mounts** — `router.mount("/api", nested)` strips the prefix and delegates; the outer path is restored afterwards.

## Middleware

```rust
let app = Router::new()
    .use_middleware(|request, next| {
        if request.header("authorization").is_none() {
            return Response::text(401, "unauthorized");
        }
        next(request)
    })
    .get("/secret", |_request, next| {
        let _ = next;
        Response::text(200, "granted")
    });
```

Middleware runs in registration order before the route; calling `next(request)` delegates down the chain, returning without it short-circuits.

## Queries and bodies

`/users?limit=10&q=a+b` fills `request.query` (`request.query_param("q") == Some("a b")`), percent-decoding included. Bodies arrive as bytes; `request.body_json()` parses them.

## Server

```rust
use express_guru::Server;

let (server, bound) = Server::bind(8080)?;
println!("listening on {}", bound.port);
server.serve_forever(&app)?;
```

The server speaks HTTP/1.1 with `Content-Length` bodies and `Connection: close` semantics, enough for health endpoints, local tools and test harnesses.

## What is verified

| Layer      | Fixture                                    | Compared                             |
| ---------- | ------------------------------------------ | ------------------------------------ |
| Router     | methods, params, wildcards, 404/405        | statuses, params, body text          |
| Middleware | wrapping and short-circuiting              | headers and bodies                   |
| Mounts     | prefixed sub-router                        | prefix stripping, outer path intact  |
| HTTP       | real sockets in-process                    | status line, JSON bodies, POST echo  |

## Differences from Express

- **No async.** The server is a thread-per-connection `std::net` loop; handlers run synchronously.
- **No template engines, static files or body parsers.** Bodies arrive raw; parse what you need.
- **No regular-expression routes.** Literals, `:params` and `*` wildcards cover the Express core.

## License

MIT OR Apache-2.0

Independent implementation inspired by Express; not affiliated with the OpenJS Foundation.
