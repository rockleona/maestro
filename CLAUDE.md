# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project overview

Maestro is a reverse proxy HTTP server written in Rust, built on `hyper` + `tokio`. Per the README, it is "a graceful HTTP Web Server work in progress" — an early-stage, single-binary project (not a library, no tests yet).

## Commands

```bash
cargo build          # build
cargo run             # build and run (reads maestro.toml from the cwd)
cargo check           # fast type/borrow check without producing a binary
cargo clippy           # lint
cargo fmt              # format
```

There are no tests in the repo yet.

Running the server requires `maestro.toml` to be present in the working directory — `MaestroConfig::from_file("maestro.toml")` ([src/main.rs](src/main.rs)) will panic (`.unwrap()`) if it's missing or malformed.

## Architecture

Request flow: `main.rs` binds a `TcpListener` on the host/port from `maestro.toml`, and spawns one `tokio` task per accepted connection. Each connection is served with `hyper::server::conn::http1`, dispatching every request through `handle_proxy_request` in [src/handler.rs](src/handler.rs).

- **[src/config.rs](src/config.rs)** — `MaestroConfig` deserializes `maestro.toml` (via `serde`/`toml`) into a `Server { host, port }` and a `Vec<Route> { path, target }`. Loaded once at startup in `main`.
- **[src/handler.rs](src/handler.rs)** — `handle_proxy_request` is the core proxy logic: adds `X-Forwarded-For`/`X-Real-IP` headers, rewrites the request URI, forwards it with a shared `hyper_util` legacy `Client`, enforces a 5s timeout (`tokio::time::timeout`), and maps failures to 502 (connect error) / 504 (timeout) responses.
- **[src/utils.rs](src/utils.rs)** — `success_response`/`error_response` build `hyper::Response<Full<Bytes>>` and log the outcome via the `log` crate (output formatted by `colog`).

**Known gap (WIP)**: the backend target is currently hardcoded as `const BACKEND_URL: &str = "127.0.0.1:3000"` in [src/handler.rs](src/handler.rs) — every request is forwarded there regardless of path. The `routes` loaded from `maestro.toml` are parsed and logged at startup in `main.rs` but are **not yet used** to route requests by path/prefix. When implementing path-based routing, this is the place to wire `MaestroConfig::routes()` into `handle_proxy_request` (e.g. by passing the `Vec<Route>` — or a lookup built from it — into the service, matching `req.uri().path()` against each `Route.path`, and using the matched `Route.target` instead of the hardcoded constant).

## Configuration (maestro.toml)

```toml
[server]
host = "0.0.0.0"
port = 8080

[[routes]]
path = "/api"
target = "http://localhost:3000"
```

`[server]` sets the listen address. Each `[[routes]]` entry is meant to map a path prefix to a proxy target, but see the "known gap" above — this isn't wired up to actual request dispatch yet.
