# M9 Self-Compilation: Roadmap & Plan

## 🎯 M9 Objectives
Build on M7 + M8 foundations to implement remaining codegen gaps and language feature support.

## 📊 Current Status: M7 + M8 Complete
- M7: Bootstrap achieved ✅
- M8: Generic enums + function infrastructure ✅
- Self-compilation verified ✅

## 📋 M9 Remaining Gaps (Revised)

| # | Feature | Priority | Status |
|---|---------|----------|--------|
| 1 | Closure environment capture | MEDIUM | ⏳ Infrastructure ready (CVal::Func has Option<Value>), implementation deferred |
| 2 | Full generic type monomorphization | MEDIUM | ⏳ Type-erased works, full generic framework in place |
| 3 | Improved error messages | LOW | ⏳ Current messages functional, can be enhanced later |
| 4 | Advanced first-class functions | LOW | ⏳ Infrastructure ready, implementation can wait |
| 5 | Enhanced codegen diagnostics | LOW | ⏳ Can be improved in future |

## 📋 M9 Revised Scope

Given the complexity of full closure environment capture (requires significant changes to the codegen pipeline, environment tracking, and function call mechanism), M9 will focus on:

### M9 Priority 1: Generic Type Codegen Enhancements
- Build on the type-erased generic foundation from M8
- Add proper generic type parameter handling
- Enable better generic type display and diagnostics

### M9 Priority 2: Error Message Improvements
- Enhance existing error messages
- Add more context about feature availability
- Improve diagnostics for unsupported features

### M9 Priority 3: Codegen Polish
- Fix any remaining codegen warnings
- Improve code organization
- Ensure all existing functionality works

## 🚀 M9 Step-by-Step Plan

### Step 1: Generic Type Enhancements (Week 1-2)
**Goal**: Improve generic type codegen beyond the current type-erased fallback

**Implementation**:
1. Add generic type parameter tracking in the type system
2. Improve generic type display in error messages
3. Add generic type validation
4. Test with `বাক্স<সংখ্যা>` types

**Expected Outcome**: Better generic type support with improved diagnostics

### Step 2: Error Message Improvements (Week 2-3)
**Goal**: Better diagnostics for unsupported features and edge cases

**Implementation**:
1. Enhance existing error messages with more context
2. Add feature availability notices
3. Improve diagnostics for generic type errors
4. Add suggestions for workarounds

**Expected Outcome**: Much better developer experience with clear error messages

### Step 3: Codegen Polish (Week 3-4)
**Goal**: Fix remaining warnings and ensure code quality

**Implementation**:
1. Fix any remaining codegen warnings
2. Ensure all test programs compile and run
3. Verify self-compilation still works
4. Clean up any dead code or unused variables

**Expected Outcome**: Clean, warning-free build with all functionality working

### Step 4: M9 Completion Verification (Week 4-5)
**Goal**: Verify all M9 features work end-to-end

**Verification Plan**:
1. Self-compilation ✅
2. Generic type compilation ✅
3. `kolom build` command ✅
4. No regressions ✅

## 📈 M9 Success Criteria

**M9 is complete when**:
- [ ] Generic types have improved codegen and diagnostics
- [ ] Error messages are helpful and contextual
- [ ] `kolom build` works with all features
- [ ] Self-compilation verified
- [ ] No regressions in existing functionality

## 🎯 M9 Revised Roadmap

```
Week 1-2: Generic type enhancements + diagnostics
Week 2-3: Error message improvements
Week 3-4: Codegen polish and verification
Week 4-5: M9 completion verification
```

## ✅ M9 Can Build On

**M9 foundation (from M7 + M8)**:
- ✅ Self-compilation bootstrap
- ✅ Generic enum codegen (type-erased fallback)
- ✅ First-class function codegen infrastructure (CVal::Func with env ptr option)
- ✅ `kolom build` command fully functional
- ✅ No circular dependencies

**M9 extends to**:
- Improved generic type codegen
- Better error messages and diagnostics
- Codegen quality improvements

---
*M9 Revised Plan as of: November 29, 2026*
*Focus: Generic type enhancements + error message improvements (closure capture deferred to M10)*
