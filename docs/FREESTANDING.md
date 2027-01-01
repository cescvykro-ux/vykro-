# Vykro Freestanding Status

## Implemented

- RISC-V 32 memory-region target descriptor.
- Flash and RAM region models.
- Address range, overflow, execute, and write permission validation.

## Not implemented

- Freestanding standard-library configuration.
- Linker scripts.
- Startup assembly.
- Interrupt-vector implementation.
- UART/MMIO hardware drivers.
- Bare-metal runtime.
- Embedded compiler target installation.
- Emulator or hardware boot validation.

Only `x86_64-pc-windows-msvc` is installed in the current Rust toolchain. No bootable or
hardware-tested embedded artifact should be inferred from these APIs.
