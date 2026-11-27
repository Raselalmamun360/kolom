# Enum Variant Namespace Analysis

## Current State

The Kolom language has a **global enum variant namespace** - all enum variants share one namespace across all enums. This is a known limitation documented in `self-hosting-plan.md §2`.

## Current Mitigation

All 9 enums with ~60 variants use **manual suffixes** to avoid collisions:

### Suffix Convention
| Enum Type | Suffix | Example |
|-----------|--------|---------|
| টাইপ_এক্সপ্র | `_টে` | নাম_টে, অ্যারে_টে |
| এলস_শাখা | `_এল` | ইফ_এল, ব্লক_এল |
| স্টেট | `_স্ট` | ভ্যার_স্ট, ধ্রুবক_স্ট |
| লিট | `_লি` | ইন্ট_লি, ফ্লোট_লি |
| বাইনারি_অপ | `_বা` | যোগ_বা, বিয়োগ_বা |
| ইউনারি_অপ | `_ইউ` | নেগ_ইউ, নট_ইউ |
| সাফিক্স | `_সাফ` | কল_সাফ, ইনডেক্স_সাফ |
| এক্সপ্র_ধরন | `_এক` | লিট_এক, আইডি_এক |
| প্যাটার্ন | `_প্যা` | ভ্যারিয়েন্ট_প্যা, ওয়াইল্ডকার্ড_প্যা |

## Enum Breakdown

### 1. বিকল্প<T> (2 variants)
- `কিছু_বি(T)` - Some variant
- `খালি_বি` - None variant
- **Suffix**: `_বি` (special case, avoids function name conflicts)

### 2. টাইপ_এক্সপ্র (6 variants)
- `নাম_টে(আইডি)` - Named type
- `অ্যারে_টে(শেয়ার টাইপ_এক্সপ্র)` - Array type
- `শেয়ার_টে(শেয়ার টাইপ_এক্সপ্র)` - Shared type
- `ম্যাপ_টে(শেয়ার টাইপ_এক্সপ্র, শেয়ার টাইপ_এক্সপ্র)` - Map type
- `ফাংশন_টে(টাইপ_এক্সপ্র[], শেয়ার টাইপ_এক্সপ্র)` - Function type
- `জেনেরিক_টে(আইডি, টাইপ_এক্সপ্র[])` - Generic type
- **Suffix**: `_টে`

### 3. এলস_শাখা (2 variants)
- `ইফ_এল(শেয়ার ইফ_স্ট্যাট)` - If branch
- `ব্লক_এল(ব্লক)` - Block branch
- **Suffix**: `_এল`

### 4. স্টেট (13 variants)
- `ভ্যার_স্ট(ভ্যার_ডিক্ল)` - Variable declaration
- `ধ্রুবক_স্ট(ধ্রুবক_ডিক্ল)` - Constant declaration
- `ইফ_স্ট(ইফ_স্ট্যাট)` - If statement
- `লুপ_স্ট(লুপ_স্ট্যাট)` - Loop statement
- `হোয়াইল_স্ট(হোয়াইল_স্ট্যাট)` - While statement
- `ফরইচ_স্ট(ফরইচ_স্ট্যাট)` - For each statement
- `রিটার্ন_স্ট(রিটার্ন_স্ট্যাট)` - Return statement
- `ব্রেক_স্ট(পজ)` - Break statement
- `কন্টিনিউ_স্ট(পজ)` - Continue statement
- `এক্সপ্র_স্ট(এক্সপ্র)` - Expression statement
- `নেস্টেড_স্ট(ব্লক)` - Nested block statement
- `চেষ্টা_স্ট(চেষ্টা_স্ট্যাট)` - Try statement
- `উইজেট_স্ট(উইজেট_নোড)` - Using statement
- `ডিসপ্লে_স্ট(ব্লক)` - Display statement
- **Suffix**: `_স্ট`

### 5. লিট (5 variants)
- `ইন্ট_লি(সংখ্যা)` - Integer literal
- `ফ্লোট_লি(দশমিক)` - Float literal
- `স্ট্র_লি(লেখা)` - String literal
- `চার_লি(অক্ষর)` - Character literal
- `বুল_লি(বুলিয়ান)` - Boolean literal
- **Suffix**: `_লি`

### 6. বাইনারি_অপ (7 variants)
- `যোগ_বা` - Addition
- `বিয়োগ_বা` - Subtraction
- `গুণ_বা` - Multiplication
- `ভাগ_বা` - Division
- `সম_বা` - Equality
- `অসম_বা` - Inequality
- `ছোট_বা` - Less than
- **Suffix**: `_বা`

### 7. ইউনারি_অপ (2 variants)
- `নেগ_ইউ` - Negation
- `নট_ইউ` - Logical not
- **Suffix**: `_ইউ`

### 8. সাফিক্স (3 variants)
- `কল_সাফ(এক্সপ্র[], পজ)` - Call suffix
- `ইনডেক্স_সাফ(শেয়ার এক্সপ্র, পজ)` - Index suffix
- `ফিল্ড_সাফ(আইডি)` - Field suffix
- **Suffix**: `_সাফ`

### 9. এক্সপ্র_ধরন (9 variants)
- `লিট_এক(লিট)` - Literal expression
- `আইডি_এক(আইডি)` - Identifier expression
- `কোয়ালিফাইড_এক(আইডি, আইডি)` - Qualified identifier
- `ইউনারি_এক(ইউনারি_অপ, শেয়ার এক্সপ্র)` - Unary expression
- `পোস্টফিক্স_এক(শেয়ার এক্সপ্র, সাফিক্স[])` - Postfix expression
- `বাইনারি_এক(বাইনারি_অপ, শেয়ার এক্সপ্র, শেয়ার এক্সপ্র)` - Binary expression
- `অ্যাসাইন_এক(এলভ্যালু, শেয়ার এক্সপ্র)` - Assignment expression
- `ফিল্ডঅ্যাসাইন_এক(আইডি, আইডি, শেয়ার এক্সপ্র)` - Field assignment
- `ম্যাচ_এক(ম্যাচ_এক্সপ্র)` - Match expression
- **Suffix**: `_এক`

### 10. প্যাটার্ন (2 variants)
- `ভ্যারিয়েন্ট_প্যা(আইডি, আইডি[], পজ)` - Variant pattern
- `ওয়াইল্ডকার্ড_প্যা(পজ)` - Wildcard pattern
- **Suffix**: `_প্যা`

## Collision Analysis

### Current Status: ✅ No Collisions
All 51 variants have unique names due to the suffix convention.

### Potential Future Risks

1. **New Enum Addition**: Adding a new enum without proper suffixing could cause collisions
2. **Code Growth**: As the codebase grows, manual suffix management becomes error-prone
3. **Refactoring**: Refactoring might accidentally remove suffixes
4. **Function Name Conflicts**: Enum variants share namespace with function names

## Recommended Solutions

### Short-term (Current)
- ✅ Continue manual suffix management
- ✅ Document suffix conventions
- ✅ Add validation in test suite

### Medium-term
- Implement compile-time collision detection in parser
- Add warning for potential conflicts
- Create automated suffix generator

### Long-term
- Implement proper enum namespacing in compiler
- Allow enum-qualified variant names (e.g., `টাইপ_এক্সপ্র::নাম_টে`)
- Remove global enum variant namespace limitation

## Validation Status

**Current**: Manual review shows no collisions
**Needed**: Automated validation script
**Priority**: LOW (current convention works well)
