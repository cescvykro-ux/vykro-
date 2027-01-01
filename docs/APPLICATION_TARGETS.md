# Vykro Application Targets

Vykro's application model is intentionally thin. The language compiler and runtime expose
platform-neutral application concepts, while each target invokes only the toolchain and APIs it
actually supports.

## Principles

- No universal widget or UI framework hidden behind an enormous abstraction layer.
- Web, Android, iOS, desktop, and operating-system targets share Vykro source semantics.
- Platform APIs remain explicit and optional.
- Cross-compilation is not advertised unless the required SDK and linker are installed.
- WebAssembly uses browser APIs and WebAssembly System Interface capabilities where appropriate.
- Native desktop builds use platform native binaries.

## Implemented now

- `vykro target native <file.vyk>` builds a real native executable on the current host.
- `vykro target wasm <file.vyk>` emits a validated WebAssembly module for the implemented subset.
- `vykro target web <file.vyk>` emits `index.html` and a WebAssembly module.
- `vykro test` executes initial Vykro source files through the development interpreter.

## Planned targets

| Target | Required integration |
|---|---|
| Android | Android SDK/NDK, Gradle, app packaging and AOT/runtime integration |
| iOS | Apple toolchain, signing, packaging and platform runtime integration |
| Windows cross-build | Windows SDK and linker validation |
| Linux cross-build | Linux sysroot, linker and runtime validation |
| macOS cross-build | Apple SDK and signing configuration |
| OS/kernel | bare-metal target, freestanding runtime and hardware drivers |

The compiler reports these targets as planned rather than generating fake success artifacts.
