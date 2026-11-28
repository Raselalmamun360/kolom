$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$exitCode = 0

Push-Location $repoRoot
try {
    if ($env:OS -eq 'Windows_NT') {
        cargo build -p kolom-runtime
    } else {
        cargo build --target x86_64-unknown-linux-musl -p kolom-runtime
    }

    if ($LASTEXITCODE -ne 0) {
        $exitCode = $LASTEXITCODE
    } else {
        cargo test -p kolom-codegen-cranelift
        $exitCode = $LASTEXITCODE
    }
} finally {
    Pop-Location
}

exit $exitCode
