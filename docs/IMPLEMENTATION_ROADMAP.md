# Vykro Implementation Roadmap

## Phase 1 - Stabilization and security

- Fix web-server path confinement and malformed requests.
- Fix `AllowedRoot` traversal and symlink handling.
- Add forward symbol resolution and remove duplicate diagnostics.
- Escape Rust keywords in generated native source.
- Define checked `Int` overflow semantics across interpreter, native, and WASM.
- Run strict Clippy and dependency checks.

## Phase 2 - Compiler foundation

Status: first foundation milestone implemented; full backend replacement and advanced frontend
features remain incomplete.

- Add source-map integration to diagnostics.
- Complete symbol and module resolution.
- Expand type inference and generic constraints.
- Implement trait/interface and pattern exhaustiveness analysis.
- Introduce verified typed IR lowering.
- Replace Rust-source native generation with a real backend.

## Phase 3 - Runtime and standard library

Status: foundational runtime primitives implemented; complete HTTP, database, async, and system
libraries remain incomplete.

- Define the memory/runtime model.
- Expand collections, IO, networking, async, concurrency, databases, security, and system APIs.

## Phase 4 - Developer tooling and VPM

- Real dependency resolution and lockfiles.
- Registry integrity and package publishing.
- Formatter, linter, language server, debugger, profiler, and documentation generator.

## Later phases

Phase 5 has a CPU-only motion/2D-graphics foundation. Rendering, UI, animation backends, and GPU
acceleration remain not implemented.

Phase 6 has a small HTTP/1.1 server foundation. It is not a production server framework and does
not yet include middleware, TLS, WebSockets, dynamic routing, or database integration.

Phase 7 has QR least-squares, numeric DataFrame transforms, and a small CPU dense-network baseline.
GPU tensors, ONNX, transformers, agents, and production ML are not implemented.

Phase 8 has media timeline metadata and a 2D scene graph/camera foundation. Codec playback,
rendering, particles, shaders, 3D meshes, physics, and GPU effects are not implemented.

Phase 9 has freestanding memory-region validation only. Only `x86_64-pc-windows-msvc` is installed
in this environment; no embedded target has been cross-compiled, linked, booted, or hardware-tested.

Graphics, animation, application frameworks, AI/ML expansion, multimedia, systems, and embedded
targets depend on the stabilized frontend, runtime, IR, and backend foundations.
