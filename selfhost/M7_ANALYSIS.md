# M7 Analysis: Self-Compilation (Stage 1 → Stage 2)

## M7 Goal

**কলম কম্পাইলার নিজেকে নিজে কম্পাইল করে (Stage 1 → Stage 2)**

Objective: The Kolom compiler (written in Kolom) compiles its own source code using the Rust compiler (Stage 0), producing a working native binary.

## Current Status After M6

M6 Completion verified:
- ✅ Backend bridge infrastructure exists
- ✅ Linker produces executables
- ✅ CLI build command works
- ✅ Extern declarations work in Kolom source
- ✅ Native binaries build and execute successfully

## M7 Requirements

From the plan (§10 would have details if it existed), M7 requires:

1. **Self-hosted compiler components must compile natively**:
   - `টোকেন.ক` (token model)
   - `শ্রেণি.ক` (class/struct model)
   - `নরমাল.ক` (normalization)
   - `এস্ট.ক` (AST)
   - `টাইপ.ক` (type system)
   - `লেক্সার.ক` (lexer)
   - `পার্সার.ক` (parser)
   - `সিমা.ক` (semantic analyzer)

2. **Native codegen must support all features used by self-hosted compiler**:
   - ✅ Enums (non-generic) - Already implemented
   - ✅ Match expressions - Already implemented
   - ✅ Character literals - Already implemented
   - ⚠️ First-class functions - Limited (interpreter-only for now)
   - ⚠️ Generics - Type-erased only (generic enums rejected)

3. **No circular dependencies**:
   - Self-hosted compiler must not require features that don't exist yet
   - Can use features that Rust compiler provides (Stage 0)

## Current Gaps Blocking M7

From the plan (line 318):
> M6-এর জন্য এখনো generic type substitution/specialization এবং first-class function values দরকার।

From M6 status check:
- First-class functions: "interpreter-only for now" (line 281-287 of emit.rs)
- Generics: Type-erased only (line 295-302 of emit.rs), generic enums rejected (line 5055-5060)

## Analysis of Self-Hosted Compiler Features

Let me check what features the self-hosted compiler actually uses:

1. **First-class functions**:
   - Do `লেক্সার.ক`, `পার্সার.ক`, `সিমা.ক` use first-class functions?
   - Check for function values stored in variables, passed as arguments

2. **Generics**:
   - Do they use generic types like `বিকল্প<T>`?
   - We already added generic utilities in `টাইপ.ক`
   - Are there generic enums?

## Next Steps

1. Audit self-hosted compiler files for first-class function usage
2. Audit self-hosted compiler files for generic type usage
3. Determine if these features are actually needed for M7
4. If needed, implement missing codegen support
5. If not needed, proceed with M7 bootstrap test

## Strategy

The plan suggests path (ক) for M7: native backend must support all features used by self-hosted compiler. However, we should first check if those features are actually used by the self-hosted compiler code before implementing them.
