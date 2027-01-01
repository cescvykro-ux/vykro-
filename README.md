# Vykro

Vykro is a new general-purpose programming language implemented in Rust. It targets native
machine code and WebAssembly, with static typing, ownership-inspired memory safety, and secure
defaults.

## Repository status

Frontend, interpreter, and initial backend stages are implemented. The executable currently
supports lexical/parser/semantic validation, execution, native builds for a documented subset,
Wasm integer-expression modules, project initialization, test execution, cleanup, manifest
inspection, and VS Code syntax metadata.

## Web app

```powershell
cargo run -p vykro -- target web .\examples\web_app.vyk
cargo run -p vykro -- serve 8000
```

Open `http://127.0.0.1:8000`. The generated app includes a responsive runtime shell and loads the
compiled WebAssembly module from the local browser.

## Code samples

See [Vykro Code Samples](./docs/SAMPLES.md) for variables, functions, conditions, loops, records,
choices, pattern matching, modules, async syntax, arrays, DataFrames, machine learning, and
Python interoperability. The guide identifies which examples are runnable today.

## Build

```powershell
cargo build --workspace
```

## Run

```powershell
cargo run -p vykro -- --version
cargo run -p vykro -- --help
```
