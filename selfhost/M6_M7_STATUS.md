# M6/M7 Status Check

> **Historical snapshot.** The M7 half of this file predates the completed native-codegen work. For current verified status, see [`../SELFHOST_STATUS.md`](../SELFHOST_STATUS.md).

## Current Implementation Status

### M6: Kolom Frontend + Rust Backend Bridge — Acceptance Met (Narrow Slice)

The documented M6 acceptance condition is met: `selfhost/compiler/test_m6_codegen.ক`
runs self-hosted lexing, parsing, and sema, passes the parsed `প্রোগ্রাম` value
through `kl_codegen_compile_ast`, and the integration test executes the
generated native binary and checks its output. The bridge consumes this
self-hosted AST value; it does not pass source text through the Rust lexer or
parser.

The bridge is intentionally limited to an unnamed app containing exactly one
`লেখো` call with one string literal and no other top-level declarations. The
CLI reconstructs a Rust AST for that shape, and the Rust codegen pipeline still
runs Rust sema on it; self-hosted sema gates the call but its typed result is
not transferred to codegen.

Remaining work outside M6's documented acceptance slice:
- Broader self-hosted sema coverage (imports, extern declarations, and
  module-aware checking) is still unverified.
- General AST bridge coverage and full compiler-feature compatibility are not
  proven.
- Bootstrap stages and fixed-point verification remain incomplete.

See `selfhost/M6_ANALYSIS.md` and `docs/self-hosting-plan.md` §১০ for current
evidence and the next steps.

### M7: Native Enum Codegen ✅ PARTIALLY COMPLETE

**What M7 Requires** (from v2-prerequisites.md §1):

1. ✅ **EnumLayout / Tagged Union Memory Layout** - EXISTS
   - Codegen has `EnumLayout` struct
   - Used in match statement lowering

2. ✅ **Tag-Switch-Based `মিলাও` Lowering** - EXISTS
   - `lower_match()` function (line 2034-2210)
   - `lower_match_stmt()` function (line 2212-2400+)
   - Implements discriminant-aware switching

3. ✅ **Discriminant-Aware Drop Generation** - EXISTS
   - `mangle_enum_drop()` and `mangle_enum_full_decref()` (line 346-352)
   - Enum-specific drop functions

4. ✅ **Complete Native `অক্ষর` Support** - EXISTS
   - Char literals compile to `CVal::Ch` (line 731)
   - Char runtime functions: `kl_char_from_num`, `kl_char_to_text`, `kl_str_char_at`
   - Char operations in codegen (line 899-909, 1333, 1673-1676)

5. ⚠️ **First-Class Functions & Generics Native Support** - LIMITED
   - First-class functions: "interpreter-only for now" (line 281-287)
   - Generics: Type-erased only (line 295-302)
   - Generic enums: Rejected at compile time (line 5055-5060)

6. ⚠️ **Codegen Error Messages** - COULD BE IMPROVED
   - Current: "অজানা struct 'X'" for unknown types
   - Could add: "এখনো নেটিভে সমর্থিত নয়"

**What's Missing for Full M7**:
- ❌ Complete first-class function support in codegen
- ❌ Generic type parameters (not just type-erased)
- ❌ Improved error messages for unsupported features

## Summary

### M6 Status: ✅ Acceptance met for the documented smoke-program scope
- ✅ The driver passes the self-hosted parsed `প্রোগ্রাম` value to `kl_codegen_compile_ast`.
- ✅ The integration test executes the generated native program and checks its output.
- ⚠️ The bridge accepts only one app containing one `লেখো` call with a string literal; Rust sema still runs on the reconstructed Rust AST.
- ✅ Focused M5 integration coverage now exercises stdlib math, recursive sibling modules, and extern calls.
- ⚠️ Full M5 diagnostic parity, complete stdlib signatures, and bootstrap remain unverified.
- **Next Step**: Complete M5's documented error-fixture parity, then continue Stage 1/2 bootstrap separately; do not overstate M6 as full self-hosting.

### M7 Status: 🟡 70% Complete
- ✅ Enum layout and match lowering exist
- ✅ Char support is complete
- ⚠️ First-class functions and generics are limited
- ❌ Missing: Full generic support, first-class function codegen
- **Next Step**: Complete first-class function and generic support in codegen

## Key Finding

The M6 integration test now proves that one self-hosted AST value drives the
Rust backend to a running native output. Its narrow AST support does not prove
general frontend parity, full compiler compatibility, or bootstrap.

## Recommendation

Treat the documented narrow M6 acceptance as met. Expand frontend coverage and
complete bootstrap as separate follow-up work; do not treat this smoke test as
M7 or bootstrap acceptance.
