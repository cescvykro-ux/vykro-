# Vykro Feature Status

Status categories: Implemented and tested, Implemented but experimental, Partially implemented,
Planned, and Blocked.

| Feature | Status |
|---|---|
| Lexer, parser, AST | Implemented but experimental |
| Semantic analysis | Partially implemented |
| Development interpreter | Implemented but experimental |
| Typed IR lowering and verification | Implemented for the core expression/function subset |
| Constant folding optimizer | Implemented for integer expression sequences |
| Native executable subset | Partially implemented |
| WebAssembly integer-expression subset | Partially implemented |
| Dense arrays, DataFrame, CSV, linear regression | Implemented but experimental |
| Optional Python subprocess | Implemented but experimental |
| Arena and resource guards | Implemented but experimental |
| Capability-gated file streams | Implemented and tested |
| Capability-gated TCP networking | Implemented and tested |
| Task groups, cancellation, and timeout primitives | Implemented and tested |
| Formatter | Implemented for core syntax |
| Linter | Implemented with unused-binding and duplicate warnings |
| Language server protocol foundation | Implemented but experimental |
| Motion easing, keyframes, timelines, and springs | Implemented and tested |
| 2D vectors, transforms, and paths | Implemented and tested |
| QR least-squares and rank diagnostics | Implemented and tested |
| Numeric DataFrame transform pipeline | Implemented and tested |
| CPU dense-network baseline | Implemented and tested |
| Media timeline metadata | Implemented and tested |
| 2D scene graph and camera | Implemented and tested |
| Freestanding memory-region model | Implemented but experimental |
| HTTP/1.1 request parsing and routing | Implemented and tested |
| Web app shell | Implemented and tested |
| Local web server | Implemented but experimental |
| Package manifest parsing | Partially implemented |
| Dependency ranges and local lock resolution | Implemented for exact, caret, tilde, and wildcard ranges |
| Local package registry | Implemented for local filesystem registry roots |
| HTTPS client | Implemented but experimental via ureq/rustls |
| SQLite database | Implemented and tested |
| Ownership/lifetime analysis | Experimental identifier-state pass |
| Verified typed IR | IR types exist; lowering and verification are experimental |
| Android and iOS | Planned |
| GPU acceleration | Planned |
| CPU dense neural baseline | Implemented and tested |
| GPU graphics and full animation engine | Planned |
| Language server | Experimental diagnostics, formatting, symbols, hover, definition, references, rename, signature help |
| Vykro Studio project index | Implemented JSON project/symbol index |
| VPM Ed25519 lock signing | Implemented and tested |
| Runtime profiles | Implemented full/server/wasm/bare-metal capability validation |
| Debugger | Planned |
| Embedded targets | Blocked by target/toolchain integration |
