# Self-Hosted Kolom Compiler

This directory contains the self-hosted implementation of the Kolom compiler components, written in Kolom itself.

## Module Structure

The modules are organized by naming convention since Kolom doesn't currently support subdirectory imports:

### Core Data Models
- `টোকেন.ক` - Token definitions and token types
- `শ্রেণি.ক` - Character classification (alphabetic, digit, etc.)
- `নরমাল.ক` - String normalization utilities
- `এস্ট.ক` - Abstract Syntax Tree definitions
- `টাইপ.ক` - Type system and type unification

### Implementation Modules
- `লেক্সার.ক` - Lexical analyzer (tokenizes source code)
- `পার্সার.ক` - Parser (builds AST from tokens)
- `সিমা.ক` - Semantic analyzer (type checking)

### Test Drivers
- `main.ক` - Basic test driver
- `main_এস্ট.ক` - AST test driver
- `main_পার্স.ক` - Parser test driver
- `main_সিমা.ক` - Semantic analyzer test driver
- `main_সিমা_ast.ক` - Alternative sema test driver
- `main_সিমা_simple.ক` - Simplified sema test driver
- `test_parser.ক` - Parser integration test
- `test_lvalue.ক` - Complex lvalue test
- `crates/kolom-cli/tests/selfhost_sema.rs` - Focused M5 integration coverage

### Verification & Analysis
- `verify_m5.sh` - Verification script for M5 self-hosting
- `check_enum_collisions.sh` - Enum variant collision detection
- `enum_variant_analysis.md` - Detailed enum analysis
- `SELFHOST_ANALYSIS.md` - Comprehensive self-hosting analysis

## Dependencies

The modules have a clear dependency hierarchy:

```
টোকেন.ক, শ্রেণি.ক, নরমাল.ক (foundational)
    ↓
এস্ট.ক, টাইপ.ক (data models)
    ↓
লেক্সার.ক (uses token, classification, string utilities)
    ↓
পার্সার.ক (uses AST and tokens)
    ↓
সিমা.ক (uses AST, type definitions, and tokens)
```

No circular dependencies exist in the module graph.

## Usage

### Verify M5 Self-Hosting
```bash
cd selfhost/compiler
bash verify_m5.sh
```

### Check Enum Collisions
```bash
cd selfhost/compiler
bash check_enum_collisions.sh
```

### Parse a Module
```bash
cd selfhost/compiler
cargo run --bin kolom -- ast সিমা.ক
```

### Run a Test Driver
```bash
cd selfhost/compiler
timeout 10s cargo run --bin kolom -- run test_lvalue.ক
```

## Self-Hosting Status

- **M1 (Lexer)**: ✅ Complete
- **M2 (Parser)**: ✅ Complete
- **M3 (AST)**: ✅ Complete
- **M4 (AST parity)**: ✅ Complete
- **M5 (Semantic Analyzer)**: ✅ Complete for the tested slices (imports, sibling modules, math stdlib, extern calls); full diagnostic parity and full stdlib signatures remain pending
- **M6 (Native bridge)**: 🟡 Narrow acceptance — the self-hosted frontend feeds `kl_codegen_compile_ast` and builds a runnable native binary (`build_standalone` test); full feature coverage is not claimed

The `M7`–`M9` files at the repository root are a **separate native-codegen/self-compilation track**, not the M1–M6 frontend port. See [`../../SELFHOST_STATUS.md`](../../SELFHOST_STATUS.md) for the canonical, date-stamped status of both tracks.

## Known Limitations

1. **Import Expansion**: The M5 driver resolves sibling `.ক` modules recursively, but the interpreter still expands imports inline during type-checking, which can make diagnostics point into expanded source.

2. **Global Enum Namespace**: Enum variants share a global namespace, requiring manual suffix management. Collision detection is available via `check_enum_collisions.sh`.

3. **Interpreter Complex Expressions**: Some complex expressions are not fully supported in the interpreter. Array indexing and field assignment on lvalues now work.

4. **Module Organization**: Kolom doesn't support subdirectory imports, so a flat structure with naming conventions is used.

5. **Sema Coverage**: The self-hosted stdlib signature table is currently focused on the math functions exercised by `21_stdlib_math`; full stdlib signatures and parity across all error fixtures remain unverified. Package module resolution is also outside the driver's sibling-file resolver.

## Future Improvements

- Add subdirectory import support to Kolom
- Implement proper enum namespacing (e.g., `টাইপ_এক্সপ্র::নাম_টে`)
- Fix interpreter import expansion to preserve source locations
- Enhance generic type system with more utilities
