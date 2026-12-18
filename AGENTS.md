# Printerino agent instructions

These rules apply throughout this repository, including production code, tests,
examples, benchmarks, generated code, build scripts, dependencies and CI.
Write code, comments, documentation and user-facing messages in English.

## Security comes first

Prioritize memory safety, user privacy and data integrity over features, speed,
convenience and compatibility. If an implementation requires bypassing a safety
check, use a safe alternative. If none is available, stop that part of the change,
explain the risk and continue independent work. Never weaken these rules to make
a change pass. Report any unresolved safety issue explicitly.

## Safe Rust only for new work

- Do not add or expand unsafe blocks, unsafe functions, unsafe traits or impls,
  unsafe attributes, foreign declarations, raw pointer operations, mutable
  statics, inline assembly or direct native calls. Do not add a safe-looking
  wrapper around an operation that callers must use unsafely.
- Never bypass ownership, borrowing, lifetimes, initialization, alignment,
  aliasing, provenance, thread safety or bounds checks. Prohibited shortcuts
  include transmute, fabricated references or lifetimes, unchecked indexing
  and conversions, unwrap_unchecked, unreachable_unchecked, assume_init,
  unverified zero initialization, Vec::set_len, raw ownership reconstruction,
  manual allocation or deallocation, and forced Send or Sync implementations.
- Do not move unsafe work into macros, generated bindings, native libraries,
  external helpers, plugins, scripts, dependencies or build steps to evade
  these rules. Do not use compiler bugs, unstable escape hatches, bootstrap
  flags or lint suppressions to bypass a safety guarantee.
- Add `#![forbid(unsafe_code)]` to new standalone Rust crates, module files
  and test targets. Keep existing safety lints and validation enabled. Never
  disable overflow checks or remove tests to make a failure disappear.

## Existing Windows integration

Printerino already contains unsafe Win32 interop. Its presence grants no
permission to add more. Reuse an existing safe API only when it enforces its
invariants for all safe callers. Keep new logic outside unsafe scopes.
Changes inside legacy unsafe code must strictly reduce or eliminate risk,
without adding unsafe operations or extending their reach.

When reviewing or reducing legacy interop, document each affected safety
invariant in a nearby `SAFETY:` comment. Check buffer sizes, pointer validity,
ownership, lifetimes, callback reentrancy, thread affinity and cleanup on every
exit path. Pair acquired resources with the correct release operation. Restore
previous GDI selections before destroying objects. Never allow a panic to
cross a native callback boundary. If an invariant cannot be demonstrated,
do not claim the boundary is safe.

## Input, privacy and dependencies

- Treat screen dimensions, coordinates, clipboard data, files, font data and
  OS return values as untrusted. Validate sizes and ranges before use. Use
  checked arithmetic and fallible conversions for lengths, offsets and
  allocations. Handle failures without panics, partial output or stale data.
- Keep capture and editing local and user-initiated. Never transmit, log or
  persist screenshots, clipboard contents or typed annotations without an
  explicit user action for that destination. Never add telemetry, background
  capture, global keystroke recording or unsolicited startup changes.
- Use least privilege. Prefer safe standard-library APIs. Before adding or
  updating dependencies, review provenance, maintenance, security advisories,
  licenses, enabled features, transitive dependencies and build-time code.
  Use free licenses, minimize features and keep Cargo.lock under version control.
  Do not introduce an unaudited native or unsafe dependency.

## Verification before handoff

1. Review the complete diff, including untracked files, manifests, lockfiles,
   scripts and workflows. Check for new unsafe operations and indirect bypasses.
2. For code changes, run `cargo test --locked` and `cargo build --release --locked`.
   Run `cargo clippy --locked --all-targets` when available. Investigate failures
   and new warnings. Add regression tests for safety-sensitive changes, including
   malformed inputs, boundary values and error paths.
3. Use synthetic images and disposable test data. Never overwrite the user's
   clipboard, alter login settings or capture private content for testing
   without explicit permission.
4. State which checks ran, which were skipped and what remains unverified.
   Passing tests alone cannot establish memory safety.
