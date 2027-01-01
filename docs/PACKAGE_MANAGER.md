# Vykro Package Manager

## Implemented

- `vykro add <name> [version]`
- `vykro remove <name>`
- `vykro lock`
- `vykro install`
- `vykro inspect`
- Semantic-version exact and `major.*` matching.
- Local dependency validation from `dependency.path/vykro.toml`.
- Directory SHA-256 lock digests.
- Lockfile stale detection.
- Caret, tilde, exact, and wildcard SemVer ranges.

## Lockfile behavior

`vykro.lock` contains sorted dependency entries with source and digest fields. Local dependencies
are hashed from package files. Registry and Git entries are lockable as source declarations but
are not downloaded or cryptographically verified against a real registry.

## Not implemented

- Registry/network resolution.
- Git checkout and pinned source verification.
- Dependency conflict solver.
- Checksums from package registries.
- Signature verification.
- Package publishing.
- Build caching.
