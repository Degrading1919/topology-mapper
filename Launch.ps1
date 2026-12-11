Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$exe = Join-Path $PSScriptRoot 'topology-mapper.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    $exe = Join-Path $PSScriptRoot 'dist\TopologyMapper\topology-mapper.exe'
}
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw 'Portable executable missing. Run Build.ps1 first.'
}
& $exe @args
exit $LASTEXITCODE
