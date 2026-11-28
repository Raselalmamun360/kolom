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

## Stage 3: Nested block expressions (next)
- Already partially handled via ExprKind::Nested
- Ensure all block-as-expression cases work

## Stage 4: Char type (done)
- Ty::Ch, CVal::Ch added
- Lit::Char supported

## Stage 5: Full build verification
- Build selfhost/compiler/main.ক natively
- Run and verify output matches interpreter

## Current blocker: Stage 3 — nested block expressions
