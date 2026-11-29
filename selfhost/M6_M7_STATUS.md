# M6/M7 Status Check

## Current Implementation Status

### M6: Backend Bridge Native Binary ✅ MOSTLY COMPLETE

**What M6 Requires**:
1. ✅ Extern function support in interpreter - DONE (path খ implemented)
2. ✅ Backend bridge functions in Rust - EXISTS (kolom-codegen-cranelift)
3. ✅ Linker to produce executables - EXISTS (kolom-codegen-cranelift/link.rs)
4. ✅ CLI command to build - EXISTS (`kolom build` command)

**Implemented Components**:

1. **Codegen Bridge** (`kolom-codegen-cranelift/src/emit.rs`):
   - `emit_for(prog, target)` - Generates machine code from AST
   - Declares extern function imports (kl_print_num, kl_print_text, etc.)
   - Supports Windows, Linux, Android targets
   - Links with kolom-runtime

2. **Linker** (`kolom-codegen-codegen-cranelift/src/link.rs`):
   - `link_executable_for(target, obj_path, exe_path)` - Links object files
   - Uses system linker (rust-lld or Android NDK)
   - Binds kolom-runtime library
   - Produces native executables

3. **CLI Build Command** (`kolom-cli/src/main.rs`):
   - `cmd_build()` - Complete build pipeline
   - Flow: lex → parse → resolve modules → sema → codegen → link
   - Output: native executable in temp directory

**What's Missing for Full M6**:
- ❌ Self-hosted Kolom frontend calling Rust backend via extern
- ❌ Test program that demonstrates Kolom frontend + Rust bridge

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

### M6 Status: 🟡 80% Complete
- ✅ Codegen and linker infrastructure exists
- ✅ Extern support in interpreter
- ❌ Missing: Self-hosted Kolom program that calls backend bridge
- **Next Step**: Create test program that uses Kolom frontend + Rust codegen

### M7 Status: 🟡 70% Complete
- ✅ Enum layout and match lowering exist
- ✅ Char support is complete
- ⚠️ First-class functions and generics are limited
- ❌ Missing: Full generic support, first-class function codegen
- **Next Step**: Complete first-class function and generic support in codegen

## Key Finding

**The Rust implementation is much further along than expected!**
- M6 infrastructure is nearly complete
- M7 core features (enums, match, chars) are implemented
- Main gaps are in self-hosted Kolom using these features, not in the Rust codegen itself

## Recommendation

**Focus on M6 completion first**:
1. Create a Kolom program that declares extern bridge functions
2. Have that program call the Rust codegen via extern
3. This would unblock the self-hosting pipeline
4. M7 gaps (first-class functions, generics) can be addressed later since they're not blocking the initial bootstrap
