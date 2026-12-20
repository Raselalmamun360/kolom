# v2.0 self-host — dependency-ordered to-do

Snapshot: **2026-12-13**, `main` @ `c54a9ad`. Canonical status: [`../SELFHOST_STATUS.md`](../SELFHOST_STATUS.md).

This list is ordered by dependency, not by size. Do not start a later block while an earlier
gate is red. Every item gets its own commit, and the full suite must be green before it.

## 0. Verified baseline (what the list is built on)

| Check | Result |
|---|---|
| Golden fixtures | 72 |
| Interpreted golden fixtures | 72/72 |
| Native lexer driver vs `kolom lex --stable` | **72/72 exact** |
| Native AST driver vs `kolom ast --stable` | **72/72 exact** |
| Native sema driver vs `kolom sema --stable` | **27/72 exact, 45 differ** |
| Clean fixtures with false positives | **35** |
| Error fixtures with missed diagnostics | **2** (`11_err_type_assign`, `60_err_enum_struct_cycle`) |
| Error fixtures with message/location drift | **8** (`12`, `14`–`18`, `56`, `64`) |
| M6 bridge via interpreter | green (`M6_FRONTEND_OK`, exe runs) |
| M6 bridge via `kolom build` | **link error: undefined symbol `kl_codegen_compile_ast`** |
| Self-hosted frontend on its own source | **fails to parse `লেক্সার.ক`** |

The native lexer/AST result matters: M1–M4 are not just interpreter tricks. The gap starts at
sema and at the backend boundary.

---

## 1. P0 — Next step: make the compiler parse and check itself

This is the Stage 1 gate. It is currently blocked by an easy, concrete parser bug.

### P0.1 Fix the `ফাঁকা` unit literal in the self-hosted parser

**Evidence.** The native sema driver, run on its own driver:

```text
target\release\kolom.exe build selfhost\compiler\main_সিমা.ক
<built exe> selfhost\compiler\main_সিমা.ক
```

prints six `module-parse` diagnostics:

```text
ERR	module-parse	316	22	টাইপের নাম এখানে মান হিসেবে ব্যবহার করা যাবে না
ERR	module-parse	323	22	টাইপের নাম এখানে মান হিসেবে ব্যবহার করা যাবে না
ERR	module-parse	334	26	টাইপের নাম এখানে মান হিসেবে ব্যবহার করা যাবে না
ERR	module-parse	440	26	টাইপের নাম এখানে মান হিসেবে ব্যবহার করা যাবে না
ERR	module-parse	448	26	টাইপের নাম এখানে মান হিসেবে ব্যবহার করা যাবে না
ERR	module-parse	454	26	টাইপের নাম এখানে মান হিসেবে ব্যবহার করা যাবে না
```

All six lines are `রিটার্ন ফাঁকা` in `selfhost/compiler/লেক্সার.ক`. The reference parser has a
dedicated unit-literal case (`crates/kolom-syntax/src/parser.rs:1235`,
`Some(TokenKind::Kw("ফাঁকা")) => Lit::Null`), but the self-hosted `parse_primary` only handles
`ফাঁকা` through the primitive-type fallback, which rejects it in expression position.

**Fix.** In `selfhost/compiler/পার্সার.ক`, before the primitive-type fallback, consume `ফাঁকা`
and return `এক্সপ্র(লিট_এক(নাল_লি()), pজ)`.

**Acceptance.**
- `পার্সার.ক` parses `রিটার্ন ফাঁকা` with the same AST as Stage 0.
- The six diagnostics above disappear.
- Add `রিটার্ন ফাঁকা` (and `ফাঁকা` as a value where legal) to the M3/M4 corpus.

### P0.2 Add the compiler's own source to the frontend corpus

The 72 golden fixtures never contained `রিটার্ন ফাঁকা` in this position, which is why M4
looked complete. Add every `selfhost/compiler/*.ক` file to the lexer/AST differential run:

- `scripts/diff-ast-selfhost.sh` should accept a second corpus directory.
- Add a `--self` mode that diffs `selfhost/compiler/*.ক` against `kolom ast --stable`.
- Wire the same list into a Rust test (so `cargo test` catches it on Windows).

**Acceptance.** Every `selfhost/compiler/*.ক` file is byte-identical to Stage 0 at lex and AST
level, including error files.

### P0.3 Make self-hosted sema clean on the compiler's own module graph — ✅ done (interpreted)

**Status (2026-12-18):** the interpreted driver (`kolom চালাও main_সিমা.ক <file>`)
reports `OK` with zero diagnostics on every `selfhost/compiler/*.ক` module, including
`main_সিমা.ک` itself (merged graph: 13 imports, 186 functions). Work done:

- Tuple types replaced by named structs (`ফিল্ড_তথ্য`, `ভ্যারিয়েন্ট_তথ্য`) — Kolom has no tuples.
- Call resolution: struct/enum-ctor calls, builtin signatures (option API `কিছু_বি`/
  `খালি_বি`/`আছে_বি`/`খুলুন_বি`, `লেখায়`, map/array builtins), and a full port of the
  Rust `stdlib_lookup` table (`স্ট্যান্ডার্ড_সিগ_খোঁজো` + `st_*_সিগ` helpers).
- Map indexing `m[k]`, string indexing `s[i]`, foreach-variable scoping, single-eval
  loop conditions.
- Match sema wired: `মিলাও_স্ট` arm + `প্যাটার্ন_বাঁধা` (variant/literal/wildcard binds,
  `বিকল্প` payload → `অজানা`), and `ম্যাচ_এক` now checks every arm with unified result type.

**Caveat:** the *native* exe built by `kolom build` still crashes/hangs when checking
`সিমা.ک` while the interpreter completes — a Stage-0 codegen/runtime divergence, tracked
under P0.4.

Expected next failures (from the fixture-parity list): struct/enum constructor inference,
`বিকল্প<T>` payloads, map indexing, builtin signatures. Treat each one as a real sema bug, not
a special case for the compiler source.

**Acceptance.** `main_সিমা.ক` checks its own module graph with zero diagnostics; the same
files still build natively with Stage 0.

### P0.4 Remove the interpreted/native divergence from the driver

The same driver and fixture currently disagree depending on how the driver runs:

| Fixture | Native driver | Interpreted driver |
|---|---|---|
| `50_json_dom` | 26 diagnostics | 63 diagnostics |
| `55_module_stress` | 10 | 12 |
| `59_enum_in_struct` | 19 | 21 |
| `48_compound_assign` | 3 | 4 |

The extra interpreted diagnostics point into imported module source. Root-cause the import
expansion/merge path (`resolve_user_modules` + `ইউজার_মডিউল_রিজলভ`) and make both runs
byte-identical, or make the parity harness use **only** the native driver and document that
interpreted mode is not an oracle.

**Policy (2026-12-20).** The interpreted `চালাও` path is explicitly excluded from semantic
parity. It remains useful for source debugging, but it is not an oracle. Parity is now native
only: build `main_সিমা.ক`, run the produced executable, and compare exact diagnostics with
`kolom sema --stable`. This avoids treating interpreter/import-expansion drift as a sema
contract.

**Acceptance.** `scripts/diff-sema-selfhost.sh` builds and runs only the native driver, strips
the native `OK` summary, and compares exact stderr/stdout records to the Rust oracle.

### P0 gate

- [ ] `ফাঁকা` unit literal fixed
- [ ] selfhost source added to lex/AST corpus, 0 mismatches
- [ ] selfhost source passes self-hosted sema
- [x] interpreted driver explicitly excluded from parity; native-only harness in place
- [ ] `cargo test --workspace` green

Do not start P1 until this gate is green.

---

## 2. P1 — Complete M5: 72/72 exact sema parity

### P1.1 Fix the sema output contract

`main_সিমা.ক` prints `OK\t...` on clean input, but `scripts/diff-sema-selfhost.sh` assumes a
clean fixture produces **no output** (the documented contract), and `docs/m5-sema-dump.md` is
referenced by the script but does not exist.

- Make the driver print diagnostics only by default.
- Put the `OK` summary behind `--summary`.
- Write `docs/m5-sema-dump.md` with the exact record format.
- Re-run `scripts/diff-sema-selfhost.sh` on 72 fixtures.

Status (2026-12-20): implemented. The native and interpreted drivers print no
`OK` summary by default; `--summary` is opt-in. `docs/m5-sema-dump.md` defines
the tab-separated diagnostic contract.

### P1.2 Make the parity harness native and ratcheting

- Build `main_সিমা.ক` with Stage 0, run the **native** driver on all 72 fixtures.
- Compare exact stdout to `kolom sema --stable` (message + line + column + order).
- Check in a baseline of known mismatches; fail on new mismatches, and fail if the baseline
  does not shrink when a fix lands.
- Replace/extend `crates/kolom-cli/tests/selfhost_sema.rs` so `cargo test` runs this, not just
  three “no ERR” assertions through the interpreter.

Status (2026-12-20): the Rust regression test now builds the native
`main_সিমা.ক` driver, compares stdout for every golden fixture against
`kolom sema --stable`, and ratchets the 14 currently known mismatches. A new
mismatch or removal of a baseline mismatch fails the test.

### P1.3 Close the sema gaps by root cause

Status (2026-12-20, partial): shared fixes landed for Bengali diagnostics,
array inference and mixed elements, `সাজাও`, indirect calls, wildcard arm
ordering, block expressions, generic payload fields, and enum/struct cycle
detection. The ratchet currently retains only `11_err_type_assign`; assignment
lvalue checking is the remaining P1.3 root-cause gap.

| Root cause | Fixtures | Work |
|---|---|---|
| Struct/enum constructor inference | `30`, `32`, `33`, `39`, `40`, `48`, `55`, `59`, `62`, `71` | Infer `ব্যক্তি(...)` / `বিন্দু()` from the declared type; do not require an annotation; stop cascading “type annotation required” |
| Builtin function table | `20`, `29`, `46`, `47`, `58`, `67` | `শেয়ার_করো`, `ম্যাপ_তৈরি`, `লেখায়`, `দৈর্ঘ্য`, sort/parse builtins, generic signatures |
| Map/array/struct methods and indexing | `22`, `29`, `30`, `39`, `58`, `67` | Map key indexing, `যোগ_করো`, field access on `বিকল্প`, array push |
| Stdlib signatures | `22`–`27`, `41`–`47`, `49`, `50` | Complete the table for every module in `STDLIB_MODULES` (string, io, random, fs, json, graphics, path, matrix, geometry, statistics, system, time) |
| Core type rules | `11`, `13`, `20`, `71` | Assignment target type check, `ধরি` inference from call returns, `এবং`/`অথবা` result type, block-expression type |
| Enum/match | `51`, `56`, `59`, `60`, `64` | Variant constructors, unreachable-arm detection, exhaustive-match rules, enum/struct by-value cycle detection |
| Generics | `53`, `62` | Type-parameter substitution and inference for generic functions/structs/enums |
| First-class functions / lvalues | `48`, `61` | Indirect calls, compound assignment, complex lvalues |
| Diagnostics | `12`, `14`–`18`, `56`, `64` | Exact Bengali text, no extra cascade records, correct primary position |

Do **not** add per-fixture special cases. Each row should be one general rule with a unit test.

### P1.4 Module and package semantics

- Replace the driver's sibling-only resolver with the same rules as `kolom-cli::resolve_user_modules`
  (packages under `কলম_প্যাকেজ/<name>/`, nested imports, global package name claiming).
- Keep duplicate/namespace diagnostics identical to Stage 0.
- Cover `34_module_struct`, `55_module_stress`, and a package fixture.

### P1.5 M5 acceptance

- [ ] 72/72 fixtures byte-identical to `kolom sema --stable` (clean and error)
- [ ] 0 false positives on clean fixtures
- [ ] 0 missed diagnostics on error fixtures
- [ ] message + line + column + record order all match
- [ ] native and interpreted driver agree
- [ ] `diff-sema-selfhost.sh` exits 0 with no baseline exceptions

Tag only when this is true.

---

## 3. P2 — Generalize M6 and make the backend boundary real

### P2.1 Choose the AST interchange ABI

The current `kl_codegen_compile_ast(প্রোগ্রাম)` only works in-process because it receives an
interpreter `Value`. A native Stage 1 has no interpreter value to hand over.

Recommended: serialize the parsed AST to the already-specified **M4 stable text format** and
pass `(pointer, length)` to the backend. The format is complete, already tested at 72/72, and
works identically interpreted and natively. Add a Rust reader and a `dump → read → dump`
round-trip test. Do not serialize source text and re-parse it.

### P2.2 Export a real C-ABI bridge symbol

- Extract the CLI's `compile_m6_ast` / `build_program_for_target` into a library crate.
- Export `kl_codegen_compile_ast` from `libkolom_runtime.a` (or add a second sysroot static
  library and teach `link.rs` to link it).
- Verify the currently failing command:

```text
kolom build selfhost\compiler\test_m6_codegen.ক
# rust-lld: error: undefined symbol: kl_codegen_compile_ast
```

### P2.3 Generalize the bridge to the full AST

Cover, in order: literals/idents/operators, `ধরি`/assign/compound assign, if/loop/for/return,
arrays/maps/structs/enums, match and patterns, functions (including generic), imports/constants/
externs/app, first-class functions and closures. Keep the interpreter path working.

**Acceptance.** The bridge compiles, natively and with identical output, at least:
`01_hello`, `28_user_module`, `29_map_type`, `30_struct_type`, `51_enum_match`, `55_module_stress`,
then `main_সিমা.ক`.

### P2.4 Deterministic output

- Add an explicit output path and target flag to the bridge.
- Stop using random `kolom-build-*` / `kolom-m6-*` temp directories for build identity.
- Ensure the object/binary bytes are stable for the same input (needed for Stage 2 vs Stage 3).

### P2.5 Decide the sema trust boundary

Today the backend runs Rust sema on the reconstructed AST, so the self-hosted sema is a gate,
not the compiler's actual checker. For v2.0, either:

- document that Stage 1/2 are “self-hosted frontend + Rust backend/checker” (the plan's
  documented scope), or
- pass typed results through the ABI and make the backend trust them.

Pick one and write it in `SELFHOST_STATUS.md`. Do not leave it implicit.

---

## 4. P3 — Bootstrap: Stage 1 → Stage 2 → fixed point

### P3.1 Stage 1 CLI

Give the self-hosted compiler a real driver: `kolomc build <file> -o <out>`, `--emit ast|sema|exe`,
file/import resolution, exit codes, diagnostics on stderr. Reuse `main_সিমা.ক`'s resolver.

### P3.2 Stage 1

- Stage 0 builds `selfhost/compiler` into `kolomc1`.
- `kolomc1` compiles the 72 fixtures and the compiler's own source.
- AST/sema output and produced executables match Stage 0.

### P3.3 Stage 2

- `kolomc1` compiles its own source into `kolomc2`.
- `kolomc2` passes the same 72-fixture suite and self-source check.

### P3.4 Stage 3 / fixed point

- `kolomc2` compiles its own source into `kolomc3`.
- `kolomc2` and `kolomc3` produce identical normalized output (object hash or binary hash).
- Add a deterministic-build test; no timestamps, random dirs, or hash-map iteration order.

### P3.5 Release gate

- [ ] `kolomc1` built by Stage 0
- [ ] `kolomc1` compiles itself → `kolomc2`
- [ ] `kolomc2` compiles itself → `kolomc3`
- [ ] `kolomc2` output == `kolomc3` output
- [ ] full golden suite + workspace suite green under `kolomc1`/`kolomc2`
- [ ] documented in `SELFHOST_STATUS.md` with tags

---

## 5. P4 — Deferred language/native gaps

Only do these if bootstrap or the release criteria demand them; do not expand the subset
speculatively.

- [ ] Tuple patterns in `প্রতি` (roadmap §14)
- [ ] Tuple-index sema support
- [ ] Interpreter complex lvalues
- [ ] Generic extern calls in the interpreter
- [ ] Loop-body move-state audit (self-hosting plan §4)
- [ ] Full generic monomorphization (M9 leftover; type-erased today)
- [ ] Advanced closure capture (M9 leftover)
- [ ] Native platform matrix: Windows, Linux/musl, macOS, Android — decide what v2.0 supports
- [ ] Performance pass once Stage 1 exists (compile the compiler, measure)

---

## 6. P5 — Tooling and release

- [ ] Version: CLI `১.০.০` → `২.০.০`; workspace `0.1.0` → `2.0.0`; update `--version` tests and help
- [ ] `dist/` rebuild via `scripts/make-sysroot.sh` (current `dist/` is stale, Sep 14)
- [ ] Ship Stage 1/2 binaries, sysroot, licenses, third-party notices
- [ ] Verify an installed sysroot compiles without the repository
- [ ] CI: Windows + Linux, `cargo test --workspace`, `diff-ast-selfhost.sh`, `diff-sema-selfhost.sh`,
      Stage 1/2 fixed-point job (none exist today under `.github/workflows`)
- [ ] Tags: `m5-sema-parity`, `m6-bridge`, `stage1`, `stage2`, `bootstrap-fixed-point`, `v2.0.0`
- [ ] Docs: update `roadmap.md` §14, `self-hosting-plan.md`, `SELFHOST_STATUS.md`; write release notes
- [ ] Fix stale docs: `selfhost/compiler/README.md` lists non-existent `main_সিমা_ast.ক` and
      `main_সিমা_simple.ক`; add `simple_native.ক` / `test_m6_*`; correct “M3 (AST)” label
- [ ] Merge or archive the historical root `M7_*`–`M9_*` snapshots to remove the milestone-name clash

---

## 7. Dependency order and rough effort

```text
P0.1 ফাঁকা unit literal
  └─→ P0.2 self-source lex/AST corpus
        └─→ P0.3 self-source sema clean
              └─→ P0.4 native == interpreted
                    └─→ P1 72/72 sema parity
                          └─→ P2.1 AST ABI
                                └─→ P2.2 native bridge symbol
                                      └─→ P2.3 full AST bridge
                                            └─→ P3.1 Stage 1 CLI
                                                  └─→ P3.2 Stage 1
                                                        └─→ P3.3 Stage 2
                                                              └─→ P3.4 fixed point
                                                                    └─→ P5 release
P4 is parallel/optional; P5 docs and CI can start early.
```

Rough effort for one focused developer: P0 1–2 days · P1 1–2 weeks · P2 1–2 weeks ·
P3 1–2 weeks · P4 3–5 days if needed · P5 3–5 days. Total **6–9 weeks**, dominated by sema
parity and bridge breadth.

## 8. Rules / do not

- Never delete the Rust implementation while it is the oracle.
- Do not change syntax to make the port easier; `v1.5-frozen` is closed.
- Do not trust the interpreted driver as the sema oracle until P0.4 is fixed.
- Do not count a test that only asserts “no `ERR`”; compare exact output.
- Do not let the `OK` summary pollute a differential dump.
- Do not call M6 “full self-hosting”; it is one AST shape with Rust sema still running.
- Every item lands as its own commit, full suite green before it.

## 9. Repro commands

```powershell
cargo build --release
cargo test --workspace

# native lexer / AST parity (build the drivers first)
target\release\kolom.exe build selfhost\compiler\main.ক
target\release\kolom.exe build selfhost\compiler\main_এস্ট.ক

# self-parse failure (P0.1)
target\release\kolom.exe build selfhost\compiler\main_সিমা.ক
<built exe> selfhost\compiler\main_সিমা.ক

# M6 interpreter path (green)
target\release\kolom.exe run selfhost\compiler\test_m6_codegen.ক

# M6 native path (currently fails to link)
target\release\kolom.exe build selfhost\compiler\test_m6_codegen.ক
```
