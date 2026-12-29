# Windows PowerShell wrapper for the cross-platform startup self-test.
# Usage: powershell -ExecutionPolicy Bypass -File scripts/start-test.ps1 [options]
# Options are forwarded as-is to scripts/start-test.mjs (use --help for details).
$ErrorActionPreference = 'Stop'
$node = Get-Command node -ErrorAction SilentlyContinue
if (-not $node) {
    Write-Error 'node not found in PATH; install Node.js 22+ first.'
    exit 1
}
& $node.Source (Join-Path $PSScriptRoot 'start-test.mjs') @args
exit $LASTEXITCODE
