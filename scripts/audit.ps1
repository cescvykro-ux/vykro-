$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$cargo = Join-Path $env:USERPROFILE ".rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe"
if (-not (Test-Path $cargo)) {
    $cargo = "cargo"
}

& $cargo check --workspace
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$audit = Get-Command cargo-audit -ErrorAction SilentlyContinue
if (-not $audit) {
    Write-Error "cargo-audit is unavailable. Dependency advisory review is blocked until cargo-audit is installed and runs on this host."
    exit 2
}

& $audit.Source audit
exit $LASTEXITCODE
