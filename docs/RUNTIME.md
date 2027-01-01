# Vykro Runtime Status

## Implemented and tested

- Arena allocation for Rust-managed values.
- Deterministic resource cleanup guards.
- Capability-gated text and binary file streams.
- Capability-gated TCP client/server primitives.
- OS-thread task spawning.
- Task groups.
- Cooperative cancellation flags.
- Task timeouts.
- Channel communication.
- SQLite in-memory/file database transactions.
- Plain and HTTPS HTTP client foundations.

## Implemented but experimental

- Controlled filesystem canonicalization.
- Python process interoperability.

## Planned

- HTTP client/server.
- WebSockets.
- TLS.
- DNS integration.
- Async futures and executors.
- Structured concurrency.
- Database connections and transactions.
- Cryptography.
- OS process and signal APIs.
- Garbage collection or tracing runtime if ownership analysis requires it.
