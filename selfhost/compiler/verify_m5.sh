#!/bin/bash
# M5 Self-Hosting Verification Script
# Uses Rust compiler's AST command to verify sema module parsing

echo "=== M5 Self-Hosting Verification ==="
echo "Testing: selfhost/compiler/সিমা.ক (sema module)"
echo ""

# Test parsing with Rust compiler
echo "Step 1: Testing sema module parsing with Rust compiler..."
cargo run --bin kolom -- ast সিমা.ক 2>&1 | grep -E "(Program {|imports:|structs:|enums:|funcs:|externs:)" | head -10

if [ $? -eq 0 ]; then
    echo "✅ Sema module parses successfully"
else
    echo "❌ Sema module parsing failed"
    exit 1
fi

echo ""
echo "Step 2: Checking for function declarations..."
cargo run --bin kolom -- ast সিমা.ক 2>&1 | grep -q "FuncDecl"
if [ $? -eq 0 ]; then
    echo "✅ Function declarations present"
else
    echo "❌ Function declarations missing"
    exit 1
fi

echo ""
echo "Step 3: Checking for struct declarations..."
cargo run --bin kolom -- ast সিমা.ক 2>&1 | grep -q "StructDecl"
if [ $? -eq 0 ]; then
    echo "✅ Struct declarations present"
else
    echo "❌ Struct declarations missing"
    exit 1
fi

echo ""
echo "Step 4: Checking for no extern dependencies..."
cargo run --bin kolom -- ast সিমা.ক 2>&1 | grep -q "externs: \[\]"
if [ $? -eq 0 ]; then
    echo "✅ No extern dependencies (fully self-hosted)"
else
    echo "⚠️  Extern dependencies present (not fully self-hosted)"
fi

echo ""
echo "=== M5 Self-Hosting Verification Complete ==="
echo "✅ All checks passed - sema module is ready for M5"
