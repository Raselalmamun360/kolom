# M6 Analysis: Kolom Frontend + Extern Bridge Native Binary

## Current Status: M5 Complete ✅

M5 (Semantic Analyzer) is complete and verified:
- ✅ Sema module parses successfully
- ✅ Function declarations present
- ✅ Struct declarations present
- ✅ No extern dependencies (fully self-hosted)

## M6 Goal

**কলমে-লেখা ফ্রন্টএন্ড + এক্সটার্ন-ব্রিজ নেটিভ বাইনারি তৈরি করে**

Objective: Build a native binary that combines:
- Kolom-written frontend (lexer, parser, sema)
- Rust backend bridge (via `extern` declarations)
- Self-hosted compiler produces executable output

## Current Blocker ⛔

**M6 cannot start immediately - this is the only true blocker.**

### The Problem

1. **`extern` only works in native codegen** - The interpreter directly rejects it
2. **Kolom frontend uses features not in native codegen**:
   - `এনাম` (enums)
   - `মিলাও` (pattern matching)
   - Generics
   - First-class functions
3. **A program cannot use both simultaneously** - The conflict hasn't been exposed yet because existing fixtures only declare `extern`, never call it

## Two Paths to Unblock M6

### Path (খ): Enable Interpreter to Call Extern

**Scope**: Small, direct to goal
**Effort**: Low
**Rationale**: In M6, the Kolom frontend runs interpreted, only needs to call backend bridge

**What's Needed**:
1. Add C ABI layer to interpreter
2. Static dispatch table for bridge functions
3. Marshaling for used types:
   - `সংখ্যা` → i64
   - `দশমিক` → f64
   - `লেখা` → pointer
4. `extern` signature support for known types

**Advantages**:
- ✅ Small work
- ✅ Directly targets M6 goal
- ✅ No dynamic loading needed (bridge functions in same binary)
- ✅ Can start M6 sooner

**Disadvantages**:
- ❌ Adds complexity to interpreter
- ❌ Not general FFI (just internal bridge)
- ❌ Still needs path (ক) for M7 (native compilation)

### Path (ক): Native Enum Codegen

**Scope**: Large, cannot be avoided
**Effort**: High
**Rationale**: M7 requires Stage 1 = Kolom compiler compiled by Stage 0, meaning native codegen is mandatory

**What's Needed** (from `v2-prerequisites.md` §1):

1. **EnumLayout / Tagged Union Memory Layout**
   - Design from `compiler.md` §9.4
   - Currently designed but not implemented

2. **Tag-Switch-Based `মিলাও` Lowering**
   - Generate switch statements for pattern matching
   - Handle discriminant-aware code generation

3. **Discriminant-Aware Drop Generation**
   - Proper cleanup for enum variants
   - Handle different payload shapes

4. **Complete Native `অক্রর` Support**
   - Critical for lexer (§6 note 4)
   - Currently: no char literals compile natively

5. **First-Class Functions & Generics Native Support**
   - Dispatch tables for first-class functions
   - Generic instantiation

6. **Fix Codegen Error Messages**
   - Change from: `অজানা struct 'টোকেন_ধরন'`
   - To: "এখনো নেটিভে সমর্থিত নয়"

**Advantages**:
- ✅ Unblocks both M6 and M7
- ✅ Can work in parallel with M1-M5 (separate codebase, separate session)
- ✅ Required for full self-hosting anyway

**Disadvantages**:
- ❌ Large work
- ❌ Significant codegen complexity
- ❌ Delays M6

## Recommendation

**From the plan**: "M6-এর সময় এলে আগে (খ) মেপে দেখুন — সেটা ছোট হলে M6 অনেক আগে নামবে, আর (ক) তখন M7-এর প্রস্তুতি হিসেবে নিজের গতিতে এগোতে পারবে।"

**Strategy**:
1. Try path (খ) first - interpreter extern support
2. If path (খ) is small, M6 advances quickly
3. Path (ক) can proceed in parallel as M7 preparation
4. Neither path blocks M1-M5

## M6 Implementation (Once Unblocked)

**From §5**: Backend boundary via `extern`, no new IR (from §3)

**M6 Steps**:
1. Implement chosen unblocker path
2. Define backend bridge functions in Rust
3. Add `extern` declarations in Kolom frontend
4. Create main program that:
   - Uses Kolom lexer/parser/sema
   - Calls backend bridge functions
   - Produces native binary output

**Completion Condition**: "কলমে-লেখা ফ্রন্টএন্ড + Rust ব্যাকএন্ড-ব্রিজ মিলে একটা চলন্ত নেটিভ বাইনারি তৈরি করে"

## M7-M8 (After M6)

Once M6 is complete, bootstrapping begins:
- Stage 1 → Stage 2 → Stage 3 fixed-point
- Detailed planning should wait to see M6's actual state

## Current Assessment

**M5 Status**: ✅ Complete and verified
**M6 Status**: ⛔ Blocked by extern/enum codegen conflict
**M7-M8 Status**: 📋 Deferred (depends on M6)

**Next Action**: Choose between path (খ) or path (ক) to unblock M6
- Path (খ): Enable interpreter extern support (smaller)
- Path (ক): Native enum codegen (larger, required for M7)

**Recommendation**: Implement path (খ) first for quick M6 progress, while starting path (ক) in parallel for M7 preparation.
