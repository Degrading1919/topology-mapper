[CmdletBinding()]
param(
    [switch] $Test,
    [string] $OutputDirectory
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString() -ne 'X64') {
    throw 'The supplied compiler targets x64 Windows.'
}

$root = $PSScriptRoot
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $root 'dist\TopologyMapper' }
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$vendor = Join-Path $root 'vendor\toolchain'
$manifest = Get-Content -LiteralPath (Join-Path $vendor 'manifest.json') -Raw | ConvertFrom-Json
$work = Join-Path $root 'target\portable-build'
[IO.Directory]::CreateDirectory($work) | Out-Null
$session = Join-Path $work ([Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($session) | Out-Null
$archive = Join-Path $session 'toolchain.tar.gz'
$toolchain = Join-Path $session 'toolchain'
$environment = @{}
$settings = @{
    CARGO_HOME = (Join-Path $session 'cargo-home')
    CARGO_TARGET_DIR = (Join-Path $session 'build-output')
    CARGO_NET_OFFLINE = 'true'
    RUSTC = (Join-Path $toolchain 'bin\rustc.exe')
    RUSTFLAGS = '-C target-feature=+crt-static'
    RUSTC_WRAPPER = $null
    RUSTC_WORKSPACE_WRAPPER = $null
    CARGO_ENCODED_RUSTFLAGS = $null
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $null
}
$settings.PATH = (Join-Path $toolchain 'bin') + ';' + (Join-Path $env:WINDIR 'System32') + ';' + $env:WINDIR

function Set-ProcessSetting($Name, $Value) {
    $variable = "Env:\$Name"
    if ($null -eq $Value) {
        Remove-Item -LiteralPath $variable -ErrorAction SilentlyContinue
    } else {
        Set-Item -LiteralPath $variable -Value $Value
    }
}

try {
    $stream = [IO.File]::Open($archive, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try {
        foreach ($part in $manifest.parts) {
            $name = [IO.Path]::GetFileName($part.name)
            if ($name -ne $part.name) { throw 'Invalid toolchain archive part name.' }
            $file = Join-Path $vendor $name
            if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $part.sha256) {
                throw "Incorrect SHA-256 for toolchain archive part $name."
            }
            $reader = [IO.File]::OpenRead($file)
            try { $reader.CopyTo($stream) } finally { $reader.Dispose() }
        }
    } finally { $stream.Dispose() }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $manifest.archive_sha256) {
        throw 'Incorrect SHA-256 for assembled toolchain archive.'
    }
    [IO.Directory]::CreateDirectory($toolchain) | Out-Null
    $tar = Join-Path $env:WINDIR 'System32\tar.exe'
    & $tar -xzf $archive -C $toolchain
    if ($LASTEXITCODE -ne 0) { throw "Toolchain extraction failed: $LASTEXITCODE" }

    foreach ($key in $settings.Keys) {
        $environment[$key] = [Environment]::GetEnvironmentVariable($key, 'Process')
        Set-ProcessSetting $key $settings[$key]
    }
    $cargo = Join-Path $toolchain 'bin\cargo.exe'
    Push-Location -LiteralPath $root
    try {
        if ($Test) {
            # Exercise the production profile and reuse its dependency build
            # for the portable executable.
            & $cargo test --frozen --release --target $manifest.target
            if ($LASTEXITCODE -ne 0) { throw "Engine tests failed: $LASTEXITCODE" }
        }
        & $cargo build --frozen --release --target $manifest.target
        if ($LASTEXITCODE -ne 0) { throw "Compilation failed: $LASTEXITCODE" }
    } finally { Pop-Location }

    [IO.Directory]::CreateDirectory($output) | Out-Null
    $compiled = Join-Path $settings.CARGO_TARGET_DIR ($manifest.target + '\release\topology-mapper.exe')
    Copy-Item -LiteralPath $compiled -Destination $output -Force
    Copy-Item -LiteralPath (Join-Path $root 'Launch.ps1') -Destination $output -Force
    $licenses = Join-Path $output 'licenses'
    [IO.Directory]::CreateDirectory($licenses) | Out-Null
    Copy-Item -LiteralPath (Join-Path $toolchain 'share\doc\rust') -Destination $licenses -Recurse -Force
    Copy-Item -LiteralPath (Join-Path $vendor 'README.md') -Destination (Join-Path $licenses 'build-toolchain.md') -Force
    $crateLicenses = Join-Path $licenses 'crates'
    foreach ($crate in Get-ChildItem -LiteralPath (Join-Path $root 'vendor\crates') -Directory) {
        $notices = @(Get-ChildItem -LiteralPath $crate.FullName -File | Where-Object Name -Match '^(LICENSE|UNLICENSE|COPYING|NOTICE|COPYRIGHT)')
        if ($notices.Count -eq 0) { throw "No vendored license files in $($crate.Name)." }
        $destination = Join-Path $crateLicenses $crate.Name
        [IO.Directory]::CreateDirectory($destination) | Out-Null
        foreach ($notice in $notices) { Copy-Item -LiteralPath $notice.FullName -Destination $destination -Force }
    }
    Write-Output "Portable build created at $output"
} finally {
    foreach ($key in $environment.Keys) {
        Set-ProcessSetting $key $environment[$key]
    }
    if ([IO.Directory]::Exists($session)) { [IO.Directory]::Delete($session, $true) }
}
