# M7 Self-Compilation: Codegen Gap Plan

## Stage 1: Postfix on call results (complete)
- [x] Handle `func().field`, `func()[i]`, and chained suffixes on user-function and struct-constructor results.
- [x] Lower direct `module.func()` calls (added in commit `88189db`).
- [x] Apply postfix suffixes after module/builtin calls that return structs, arrays, or maps.

## Stage 2: Tuple support (complete)
- [x] Map tuple type expressions to `Ty::Tuple` and carry tuple values in `CVal::Tuple`.
- [x] Lower tuple literals and positional access (`value.০`, `value.১`, ...), including access after calls and array indexing.
- [x] Support tuples in function signatures, nested tuples, and arrays of tuples.
- [x] Match interpreter display formatting and release owning tuple fields through generated drop callbacks.
- [x] Type-check tuple indices and reject out-of-range indices.

## Additional native codegen gap (complete)
- [x] Support assignments to struct fields, array/map indices, and chained writable paths.
- [x] Let `যোগ_করো(array_lvalue, item)` write growth-updated array pointers back to locals and container slots.

## Stage 3: Nested block expressions (complete)
- [x] Parse standalone `{ ... }` block expressions.
- [x] Yield the final expression's value in the interpreter and native codegen.
- [x] Preserve scope cleanup and owning values returned from nested blocks.

## Stage 4: Char type (done)
- [x] Native scalar representation, literals, function arguments/returns, and comparisons.
- [x] Unicode string indexing, `কোডে`/`অক্ষরে`, and text conversion.

## Native enum/match support (complete for non-generic enums)
- [x] Construct tagged enum values and lower enum payload reads in variant and wildcard matches.
- [x] Generate discriminant-aware drop callbacks for enums nested in structs, arrays, tuples, and shared cells.
- [x] Support enum display and statement-form matches.
- [x] Keep generic enums explicitly unsupported by native codegen until generic type substitution is implemented.

## Stage 5: Full build verification (complete)
- [x] Build `selfhost/compiler/main.ক` natively and run the produced executable.
- [x] Compare native output with both the interpreter and `kolom lex --stable` (637 records; byte-for-byte identical).
- [x] Verify the self-hosted interpreter output matches `kolom lex --stable` (637 records).
