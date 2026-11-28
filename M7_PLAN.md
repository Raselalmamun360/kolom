# M7 Self-Compilation: Codegen Gap Plan

## Stage 1: Postfix on call results
- Handle `func().field`, `func()[i]`, `func().field[i]` in lower_expr Postfix arm
- Currently only struct constructors and user funcs with trailing suffix are handled
- Need to also handle builtin functions returning structs/arrays/maps

## Stage 2: Tuple support
- Add `Ty::Tuple`, `CVal::Tuple` 
- Handle Lit::Tuple, tuple indexing
- Update type dispatch, print, decref

## Stage 3: Nested block expressions
- Already partially handled via ExprKind::Nested
- Ensure all block-as-expression cases work

## Stage 4: Char type (done)
- Ty::Ch, CVal::Ch added
- Lit::Char supported

## Stage 5: Full build verification
- Build selfhost/compiler/main.ক natively
- Run and verify output matches interpreter

## Current blocker: Stage 1
