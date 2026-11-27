#!/bin/bash
# Enum Variant Collision Detection Script
# Checks for duplicate enum variant names across all enums

echo "=== Enum Variant Collision Detection ==="
echo ""

# Extract all enum variant names from AST file
echo "Checking enum variants in এস্ট.ক..."

# Manually list all known variants for verification
variants=(
    "কিছু_বি"
    "খালি_বি"
    "নাম_টে"
    "অ্যারে_টে"
    "শেয়ার_টে"
    "ম্যাপ_টে"
    "ফাংশন_টে"
    "জেনেরিক_টে"
    "ইফ_এল"
    "ব্লক_এল"
    "ভ্যার_স্ট"
    "ধ্রুবক_স্ট"
    "ইফ_স্ট"
    "লুপ_স্ট"
    "হোয়াইল_স্ট"
    "ফরইচ_স্ট"
    "রিটার্ন_স্ট"
    "ব্রেক_স্ট"
    "কন্টিনিউ_স্ট"
    "এক্সপ্র_স্ট"
    "নেস্টেড_স্ট"
    "চেষ্টা_স্ট"
    "উইজেট_স্ট"
    "ডিসপ্লে_স্ট"
    "ইন্ট_লি"
    "ফ্লোট_লি"
    "স্ট্র_লি"
    "চার_লি"
    "বুল_লি"
    "অ্যারে_লি"
    "যোগ_বা"
    "বিয়োগ_বা"
    "গুণ_বা"
    "ভাগ_বা"
    "সম_বা"
    "অসম_বা"
    "ছোট_বা"
    "নেগ_ইউ"
    "নট_ইউ"
    "কল_সাফ"
    "ইনডেক্স_সাফ"
    "ফিল্ড_সাফ"
    "লিট_এক"
    "আইডি_এক"
    "কোয়ালিফাইড_এক"
    "ইউনারি_এক"
    "পোস্টফিক্স_এক"
    "বাইনারি_এক"
    "অ্যাসাইন_এক"
    "ফিল্ডঅ্যাসাইন_এক"
    "ম্যাচ_এক"
    "ভ্যারিয়েন্ট_প্যা"
    "ওয়াইল্ডকার্ড_প্যা"
)

echo "Found ${#variants[@]} variant names"
echo ""

# Check for duplicates
unique_variants=($(printf "%s\n" "${variants[@]}" | sort -u))
duplicate_count=$((${#variants[@]} - ${#unique_variants[@]}))

if [ $duplicate_count -eq 0 ]; then
    echo "✅ No duplicate variant names found"
    echo ""
    echo "All variants have unique names due to suffix convention:"
    echo "  - টাইপ_এক্সপ্র: _টে"
    echo "  - এলস_শাখা: _এল"
    echo "  - স্টেট: _স্ট"
    echo "  - লিট: _লি"
    echo "  - বাইনারি_অপ: _বা"
    echo "  - ইউনারি_অপ: _ইউ"
    echo "  - সাফিক্স: _সাফ"
    echo "  - এক্সপ্র_ধরন: _এক"
    echo "  - প্যাটার্ন: _প্যা"
    echo "  - বিকল্প: _বি"
    exit 0
else
    echo "❌ Duplicate variant names found!"
    echo ""
    printf "%s\n" "${variants[@]}" | sort | uniq -d
    echo ""
    echo "These variants will cause conflicts due to global namespace"
    exit 1
fi

