# Copilot instructions for `maestro`

## Build, test, and lint commands

Use Cargo from the repository root:

```bash
cargo build
cargo test
cargo test <test_name_substring>
cargo fmt --check
```

`cargo test <test_name_substring>` is the single-test form to use once unit or integration tests are added.

## High-level architecture

- `src/main.rs` is the binary entrypoint. It initializes logging with `colog`, loads `maestro.toml`, creates a shared Hyper client, binds a Tokio `TcpListener`, and serves each accepted connection through Hyper HTTP/1.
- `src/config.rs` owns config loading and sharing. It deserializes the TOML file into Rust structs and stores the result in a global `OnceLock`, so the rest of the code reads configuration through `get_config()` instead of threading config through function arguments.
- `src/handler.rs` is the request pipeline. It takes each inbound request, derives client IP information from the accepted socket, appends `X-Forwarded-For` and `X-Real-IP`, matches the request path against configured route prefixes, rewrites the upstream URI, and proxies the request with a timeout.
- `src/utils.rs` contains the response helpers used by the proxy path. Those helpers both log the request outcome and construct `Response<Full<Bytes>>` values, so response creation and request outcome logging are coupled there.
- `maestro.toml` is intended to be the routing source of truth. Routing changes need to stay aligned across the TOML schema, `src/config.rs` deserialization structs, and the call sites in `src/main.rs` and `src/handler.rs`.

## Key conventions

- This is a binary crate with modules declared from `src/main.rs`; there is no `lib.rs` abstraction layer.
- Configuration is treated as process-global state. Initialize it once at startup with `init_config(...)` and read it later with `get_config()`.
- Route matching is prefix-based (`starts_with`), not exact-match routing. Preserve that behavior unless the routing model is being intentionally changed.
- Forwarding headers are part of the proxy contract. Keep `X-Forwarded-For`, `X-Real-IP`, and `Host` rewriting in mind when editing request forwarding.
- Request/response changes usually span multiple files: `src/config.rs` for schema, `src/main.rs` for startup wiring, `src/handler.rs` for proxy behavior, and `src/utils.rs` for returned responses and logging.
