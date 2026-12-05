# M6: Kolom Frontend + Rust Backend Bridge

## Status (2026-12-05): Acceptance slice verified; M6 complete at the documented scope

The documented M6 condition is a Kolom-written frontend and Rust backend bridge
producing a native executable that runs. The integration test now satisfies
that condition using the self-hosted frontend's parsed `প্রোগ্রাম` value rather
than sending source text for Rust to parse.

This is a deliberately narrow acceptance slice, not a claim that the full
self-hosted compiler or the v2.0 bootstrap is complete.

## Verified flow

- `selfhost/compiler/test_m6_codegen.ক` runs the self-hosted lexer, parser, and
  semantic checker, then passes the parsed `প্রোগ্রাম` directly to
  `kl_codegen_compile_ast`.
- `kolom-cli` receives the interpreter's `Value`, validates the supported AST
  shape, and reconstructs the corresponding Rust AST. This bridge currently
  accepts an app with no name or other top-level declarations and exactly one
  `লেখো` call with one string-literal argument.
- The Rust backend emits and links a native executable; the integration test
  runs it and checks its output. The path does not re-lex or re-parse source
  text. The Rust codegen pipeline still runs Rust semantic analysis on the
  reconstructed AST; self-hosted sema is a gate, and its typed result is not
  transferred to codegen.
- `kolom-interp::run_with_host_extern` provides the narrow host callback used
  for this bridge. It does not add general native C-ABI execution to the
  interpreter.

## Verification

```text
cargo test -p kolom-cli --bin kolom m6_ast_bridge_tests
  1 passed
cargo test -p kolom-cli --test build_standalone selfhost_frontend_extern_bridge_builds_and_runs_native_binary
  1 passed
```

## Remaining work outside this acceptance slice

- Focused self-hosted sema coverage now verifies stdlib math calls, recursive
  sibling imports, and extern signatures via `cargo test -p kolom-cli --test
  selfhost_sema`. Full stdlib signatures and diagnostic parity across all error
  fixtures remain unverified (M5 follow-up).
- The AST bridge supports only the single smoke-program shape above; broader
  AST support is not demonstrated by this test.
- Stage 1/2 bootstrap and fixed-point verification are separate milestones
  and remain incomplete. M6 passing is not evidence of M7/M8 completion.
