# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project overview

Maestro is a reverse proxy HTTP server written in Rust, built on `hyper` + `tokio`. Per the README, it is "a graceful HTTP reverse proxy" — a single-binary project (not a library) that routes requests by path to different backends, defined in `maestro.toml`.

## Commands

```bash
cargo build          # build
cargo run             # build and run (reads maestro.toml from the cwd)
cargo check           # fast type/borrow check without producing a binary
cargo clippy           # lint
cargo fmt              # format
cargo test             # run all tests (unit tests are inline, #[cfg(test)] mod tests, in each src file)
cargo test <name>      # run a single test by name substring, e.g. `cargo test exact_match`
```

Running the server requires `maestro.toml` to be present in the working directory. A missing/malformed config, or a route `target` that isn't a valid `scheme://authority` URL, logs an error via `log::error!` and exits with status 1 ([src/main.rs](src/main.rs)) — it does not panic.

## Architecture

Request flow: `main.rs` binds a `TcpListener` on the host/port from `maestro.toml`, parses `routes` into `Vec<ParsedRoute>` once at startup, then loops accepting connections. Each accepted connection is wrapped in `hyper_util::server::graceful::GracefulShutdown::watch(..)` and spawned as its own `tokio` task, served with `hyper::server::conn::http1`, dispatching every request through `handle_proxy_request` in [src/handler.rs](src/handler.rs). On `Ctrl+C` the accept loop breaks (stops taking new connections) and `main` awaits `graceful.shutdown()`, which resolves once every in-flight connection's request has finished.

- **[src/config.rs](src/config.rs)** — `MaestroConfig` deserializes `maestro.toml` (via `serde`/`toml`) into a `Server { host, port }` and a `Vec<Route> { path, target }`. `Route.target` is a raw string at this stage (e.g. `"http://localhost:3000"`), not yet parsed.
- **[src/router.rs](src/router.rs)** — `parse_routes(&[Route]) -> Result<Vec<ParsedRoute>, _>` parses each `target` into scheme + authority once at startup (fails fast on a bad URL). `find_route(&[ParsedRoute], path) -> Option<&ParsedRoute>` does longest-prefix, segment-aware matching: `/api` matches `/api` and `/api/users` but not `/apikey`; `/` is a catch-all (lowest priority) so it never shadows a more specific route regardless of declaration order; on an exact tie the first-declared route wins. The original request path/query is always forwarded unmodified — routing never strips the matched prefix.
- **[src/handler.rs](src/handler.rs)** — `handle_proxy_request` is the core proxy logic: adds `X-Forwarded-For`/`X-Real-IP` headers, looks up the target via `router::find_route` (no match → `404`), rewrites the request URI to `{route.scheme}://{route.authority}{original_path_and_query}`, forwards it with a shared `hyper_util` legacy `Client`, enforces a 5s timeout (`tokio::time::timeout`), and maps failures to 502 (connect error) / 504 (timeout) responses.
- **[src/utils.rs](src/utils.rs)** — `success_response`/`error_response`/`not_found_response` build `hyper::Response<Full<Bytes>>` and log the outcome via the `log` crate (output formatted by `colog`).

**Known gaps, intentionally out of scope**: no TLS, no load balancing / multiple targets per route, no hot config reload, no SIGTERM handling (only `Ctrl+C`/`SIGINT` via `tokio::signal::ctrl_c()`).

## Configuration (maestro.toml)

```toml
[server]
host = "0.0.0.0"
port = 8080

[[routes]]
path = "/api"
target = "http://localhost:3000"
```

`[server]` sets the listen address. Each `[[routes]]` entry maps a path prefix to a proxy target — see [src/router.rs](src/router.rs) above for the exact matching rule.
