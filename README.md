# Maestro

A graceful HTTP reverse proxy written in Rust, built on `hyper` + `tokio`.

## Features

- **Path-based routing** — forwards requests to different backends based on longest-prefix match against the routes in `maestro.toml`. A `/` route acts as a catch-all fallback.
- **Graceful shutdown** — on Ctrl+C, stops accepting new connections and waits for in-flight requests to finish before exiting.
- **Clean startup failures** — a missing or malformed `maestro.toml` (or an invalid route target) logs a clear error and exits, instead of panicking.
- Adds `X-Forwarded-For` / `X-Real-IP` headers, and enforces a 5s timeout per proxied request (502 on connect failure, 504 on timeout).

## Configuration

`maestro.toml` in the working directory:

```toml
[server]
host = "0.0.0.0"
port = 8080

[[routes]]
path = "/api"
target = "http://localhost:3000"
[[routes]]
path = "/static"
target = "http://localhost:4000"
[[routes]]
path = "/"
target = "http://localhost:5000"
```

Each `[[routes]]` entry maps a path prefix to a backend `target`. The request's original path and query string are forwarded unchanged (no prefix stripping). Requests that don't match any route return `404`.

## Running

```bash
cargo run
```

## Testing

```bash
cargo test
```
