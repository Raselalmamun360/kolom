# Self-Host Status

**Canonical status for self-hosting in this repository.**
Last verified: **2026-12-13**, `main` @ `38348e2` (M5 native sema + access-chain writeback).

> If another file disagrees with this one, this file wins. The root `M7_*`–`M9_*`
> files are historical snapshots, not current status.

## TL;DR

- The compiler that builds Kolom programs is still the **Rust implementation** (Stage 0).
- The **frontend is written in Kolom** (`selfhost/compiler/`): lexer, parser, AST, type
  system, semantic analyzer. It runs both interpreted and as a native binary.
- Frontend-port stages **M1–M5 are complete** at their documented scope; **M6 is a narrow
  native-bridge acceptance slice**, not a full compiler.
- **Bootstrap has not started** (frontend-port M7–M8: Stage 1 → Stage 2 → fixed point).
- The root `M7_*`/`M8_*`/`M9_*` files track a **different** milestone set: native-codegen
  gaps for self-compilation. M7–M8 are complete there, and M9's scoped steps are done
  (~70% overall, with generics/closures work deferred).

## Verification (2026-12-13)

All commands were run from the repository root on Windows.

| Check | Command | Result |
|---|---|---|
| Release build | `cargo build --release` | ✅ success (warnings only) |
| Full workspace suite | `cargo test --workspace` | ✅ 167 tests, 0 failures |
| M5 self-hosted sema | `cargo test -p kolom-cli --test selfhost_sema` | ✅ 2/2 |
| M6 native bridge | `cargo test -p kolom-cli --test build_standalone selfhost_frontend_extern_bridge_builds_and_runs_native_binary` | ✅ 1/1 |
| Native M5 driver | `target\release\kolom.exe build selfhost\compiler\main_সিমা.ক` | ✅ produces a native `.exe` |
| Driver runtime | run the built exe on `crates/kolom-cli/tests/golden/21_stdlib_math/main.ক` | ✅ `OK imports=1 structs=0 enums=0 funcs=0 externs=0 consts=0 app=1` |

The native M5 driver also returns `OK` on `28_user_module` and `54_extern_ffi`. It still
reports **false-positive diagnostics** on `29_map_type` and `30_struct_type`; that is the
known stdlib/sema coverage gap below, not a regression.

> Note: `cargo test` exits with a non-zero PowerShell status because warnings are written
> to stderr and the shell surfaces them as a `NativeCommandError`. The test results above
> are the source of truth; no suite failed.

## Track A — Self-hosted frontend port

Plan and acceptance criteria: [`docs/self-hosting-plan.md`](docs/self-hosting-plan.md).

| Stage | Scope | Status |
|---|---|---|
| M1 | Kolom lexer runs under the interpreter | ✅ complete (2026-09-08) |
| M2 | Kolom lexer matches the Rust lexer | ✅ complete — tag `m2-lexer-parity` |
| M3 | Kolom lexer + parser work | ✅ complete (validated by M4 parity) |
| M4 | Kolom frontend matches the Rust frontend | ✅ complete — 72/72 fixtures, `m4-frontend-parity` |
| M5 | Kolom semantic analyzer works | ✅ complete at tested scope (2026-12-05) — imports, sibling modules, math stdlib, extern calls |
| M6 | Kolom frontend + extern bridge builds a native binary | 🟡 narrow acceptance — one AST shape (`লেখো` with one string literal), bridge test green |
| M7 | Compiler compiles itself (Stage 1 → Stage 2) | ⏳ not started |
| M8 | Stage 2 output == Stage 3 output (fixed point) | ⏳ not started |

### Known gaps

- **Diagnostic parity**: full message/line/column parity with Rust sema across all
  `*_err_*` fixtures is unverified.
- **Stdlib signatures**: the self-hosted sema table covers the math functions used by
  `21_stdlib_math`; map, struct, string, and other stdlib methods produce false positives
  (see `29_map_type`, `30_struct_type`).
- **Package modules**: the driver resolves sibling `.ক` files only; `kolom` packages are
  outside its resolver.
- **Source locations**: interpreter import expansion can still shift reported locations
  into expanded source.
- **M6 breadth**: the AST bridge supports only the narrow shape exercised by
  `test_m6_codegen.ক`; the Rust pipeline still runs Rust sema on the reconstructed AST.

## Track B — Native codegen / self-compilation (root `M7_*`–`M9_*`)

These milestones close codegen gaps so increasingly large Kolom programs (including the
self-hosted compiler) can compile natively. They are **not** the frontend-port M1–M6
stages above, despite sharing numbers.

| Stage | Scope | Status |
|---|---|---|
| M7 | Postfix/tuple/block-expr/char/enum codegen gaps | ✅ complete (`M7_PLAN.md`, `M7_COMPLETION_STATUS.md`) |
| M8 | Generic enums, first-class functions, closure capture | ✅ complete (`M8_FINAL_STATUS.md`) |
| M9 | Generic type-argument tracking, error messages, codegen polish | 🟡 scoped steps complete; ~70% overall (`M9_COMPLETION_STATUS.md`) |

Deferred from M9: full generic monomorphization (type-erased today) and advanced
first-class-function/closure patterns.

## Document map

| File | Meaning | Freshness |
|---|---|---|
| `SELFHOST_STATUS.md` | This canonical status | current |
| `docs/v2-selfhost-todo.md` | Dependency-ordered checklist to v2.0 self-host | current |
| `docs/self-hosting-plan.md` | Frontend-port plan, M1–M8 acceptance criteria | plan + current checklist |
| `selfhost/compiler/README.md` | Module layout, usage, current module status | current |
| `selfhost/M6_ANALYSIS.md` | M6 acceptance details and bridge limits | 2026-12-05 |
| `selfhost/SELFHOST_ANALYSIS.md` | Pre-M5 dependency/risk analysis | historical |
| `selfhost/M6_M7_STATUS.md` | M6 narrow acceptance; early M7 notes | historical |
| `M7_PLAN.md`, `M7_COMPLETION_STATUS.md` | Native-codegen M7 | historical |
| `M8_*.md` | Native-codegen M8 snapshots (use `M8_FINAL_STATUS.md`) | historical |
| `M9_PLAN.md`, `M9_STATUS.md`, `M9_COMPLETION_STATUS.md` | Native-codegen M9 | historical |
| `ERROR_MESSAGE_IMPROVEMENTS.md` | M9 error-message report | historical |

## Next work, in order

Detailed, dependency-ordered checklist: [`docs/v2-selfhost-todo.md`](docs/v2-selfhost-todo.md).

0. **Self-parse gate**: `ফাঁকা` literal ✅, lex/AST corpus (`--self`) ✅, self-hosted sema
   clean on its own module graph ✅ (interpreted driver, 2026-12-18 — see
   `docs/v2-selfhost-todo.md` P0.3). Remaining: native-vs-interpreted driver divergence
   (P0.4 — the `kolom build` exe crashes on `সিমা.ک` while the interpreter reports `OK`).
   This blocks Stage 1.
1. **Broaden self-hosted sema**: add stdlib signatures (map/string/array methods), then
   drive `*_err_*` fixtures to line/column parity. Fix the `29_map_type` /
   `30_struct_type` false positives first.
2. **Package resolution** in the M5 driver (beyond sibling imports).
3. **M6 breadth**: generalize the AST bridge beyond the single `লেখো` shape.
4. **Bootstrap**: port the remaining backend-boundary pieces, then Stage 1 → Stage 2 →
   Stage 3 fixed-point verification.
5. **M9 leftovers**: generic monomorphization and advanced closures.

When a stage or tag changes, update this file in the same commit.
