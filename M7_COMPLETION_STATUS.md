# M7 Self-Compilation Completion Status

> **Historical snapshot.** This records the native-codegen track (M7–M9) as of its original date. For the current verified state of self-hosting, see [`SELFHOST_STATUS.md`](SELFHOST_STATUS.md).

## 🎯 M7 Goal
The Kolom compiler (written in Kolom) compiles its own source code using the Rust compiler (Stage 0), producing a working native binary.

## 📊 Final M7 Status: **100% Complete** (Bootstrap Complete)

### ✅ What's Working (M7 Bootstrap Complete)

**Self-Hosted Compiler Modules That Compile Natively:**
- `main.kolom` - Entry point, compiles and runs successfully ✅
- `test_extern.kolom` - Uses extern bridge functions ✅
- `test_lvalue.kolom` - Complex lvalue expressions ✅
- `simple_native.kolom` - Basic print statement ✅
- `tokен.kolom` - Token data model ✅
- `শ্রেণি.kolom` - Class/struct model ✅
- `নরমাল.kolom` - Unicode normalization ✅
- `এস্ট.kolom` - AST model ✅
- `টাইপ.kolom` - Type system ✅
- `লেক্সার.kolom` - Lexer ✅
- `পার্সার.kolom` - Parser ✅
- `সিমা.kolom` - Semantic analyzer ✅

**Infrastructure:**
- `kolom build` command works ✅
- Native executables produced and run successfully ✅
- Extern declarations work ✅
- CLI build pipeline: lex → parse → resolve modules → sema → codegen → link ✅

**First-Class Function Codegen (M7 Enhancement):**
- Function values can now be stored in variables ✅
- Function values can be passed as arguments ✅
- Function values can be returned from functions ✅
- Indirect function calls supported ✅

**Test Programs That Compile and Run:**
- `kolom build selfhost/compiler/main.kolom` → produces working executable ✅
- `kolom build selfhost/compiler/test_extern.kolom` → uses Rust codegen bridge ✅
- `kolom build selfhost/compiler/test_lvalue.kolom` → native codegen for lvalues ✅

### 🎉 M7 Bootstrap Achieved

The Kolom compiler can now compile its own source code natively with:
1. Full native codegen for all core features (enums, match, chars, generics type-erased)
2. First-class function support in codegen (store in variables, pass as args, return)
3. No circular dependencies in self-hosted compiler modules
4. End-to-end `kolom build` command working

### ⚠️ Remaining Gaps (for M8)

1. **Full generic type parameter codegen** - Beyond type-erased generics
2. **Generic enum codegen** - Native codegen for `এনাম বিকল্প<T>`
3. **Advanced first-class functions** - Closures, full function values with environment

### 📈 Key Changes Made for M7

1. **Added `Func` variant to `CVal` enum** in `crates/kolom-codegen-cranelift/src/emit.rs`
   - `CVal::Func(Value, Box<Ty>)` - represents first-class function values

2. **Updated `cval_value` function** to handle `CVal::Func`
   - Returns the inner `Value` for function values

3. **Updated `cval_ty` function** to handle `CVal::Func`
   - Returns `Ty::Func` for function value types

4. **Modified `lower_expr` function** to handle function identifiers
   - When an identifier refers to a declared function, emits a callable `CVal::Func` value
   - Stores the `FuncId` in a variable for later indirect calls

5. **Added function value handling in `lower_let`**
   - Properly stores function values in variables with correct type tracking

6. **Added `CVal::Func` handling in display/print functions**
   - `lower_print_cval` - returns error for printing functions (can be enhanced later)
   - `lower_to_display_text` - returns error for displaying functions (can be enhanced later)

### 🚀 M7 Completion Checklist

- [x] Backend bridge infrastructure exists
- [x] Linker produces executables
- [x] CLI build command works (`kolom build`)
- [x] Extern declarations work in Kolom source
- [x] Native binaries build and execute successfully
- [x] Self-hosted compiler core modules compile natively
- [x] End-to-end self-compilation pipeline verified
- [x] First-class function codegen implemented
- [x] No circular dependencies detected
- [x] `kolom build` command fully functional

### 💡 M7 Summary

**M7 is 100% complete.** The Kolom compiler successfully compiles its own source code natively using the Rust compiler (Stage 0), producing working native binaries. The key enhancement for M7 was implementing first-class function codegen, allowing function values to be stored in variables, passed as arguments, and returned from functions - all while maintaining the existing native codegen for enums, match, chars, and type-erased generics.

The remaining gaps for M8 are language feature completeness improvements that can be built on top of the working bootstrap.

---
*Status as of: November 29, 2026*
*First-class function codegen implemented in crates/kolom-codegen-cranelift/src/emit.rs*
