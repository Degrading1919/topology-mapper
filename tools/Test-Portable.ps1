[CmdletBinding()]
param([switch] $BlockNetwork)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$temp = Join-Path ([IO.Path]::GetTempPath()) ('Topology Mapper test ' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($temp) | Out-Null
$portable = Join-Path $temp 'original output'
$relocated = Join-Path $temp 'relocated output'
$configs = Join-Path $temp 'device configurations'
$result = Join-Path $temp 'reconstruction.json'
$rule = 'Topology Mapper offline validation ' + [Guid]::NewGuid().ToString('N')
$blocked = $false
$savedPath = $env:PATH
try {
    [IO.Directory]::CreateDirectory($configs) | Out-Null
    @('hostname a', 'interface Gi1', ' ip address 192.0.2.0/31') | Set-Content (Join-Path $configs 'a.cfg') -Encoding ascii
    @('set system host-name b', 'set interfaces ge-0/0/1 unit 0 family inet address 192.0.2.1/31') | Set-Content (Join-Path $configs 'b.cfg') -Encoding ascii
    $env:PATH = (Join-Path $env:WINDIR 'System32') + ';' + $env:WINDIR
    if ($BlockNetwork) {
        if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Firewall validation is intended for a disposable CI runner.' }
        if (Get-NetFirewallProfile -PolicyStore ActiveStore | Where-Object Enabled -ne 'True') {
            Set-NetFirewallProfile -Profile Domain,Private,Public -Enabled True
        }
        if (Get-NetFirewallProfile -PolicyStore ActiveStore | Where-Object Enabled -ne 'True') {
            throw 'One or more firewall profiles are disabled in the active policy.'
        }
        New-NetFirewallRule -DisplayName $rule -Direction Outbound -Action Block -Profile Any | Out-Null
        $blocked = $true
        $activeRule = Get-NetFirewallRule -PolicyStore ActiveStore -DisplayName $rule
        if ($activeRule.Enabled -ne 'True' -or $activeRule.Action -ne 'Block') {
            throw 'Outbound firewall rule is not active.'
        }
        Write-Output 'Outbound network blocked for compilation, tests, and launch.'
    }
    if ($BlockNetwork) {
        & (Join-Path $root 'Build.ps1') -Test
        $portable = Join-Path $root 'dist\TopologyMapper'
    } else {
        & (Join-Path $root 'Build.ps1') -Test -OutputDirectory $portable
    }
    Copy-Item -LiteralPath $portable -Destination $relocated -Recurse
    $powershell = Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
    & $powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $relocated 'Launch.ps1') $configs -o $result
    if ($LASTEXITCODE -ne 0) { throw "Relocated launch failed: $LASTEXITCODE" }
    $snapshot = Get-Content -Raw -Encoding utf8 -LiteralPath $result | ConvertFrom-Json
    $routes = @($snapshot.relationships | Where-Object kind -eq 'routed_adjacency')
    if ($snapshot.schema_version -ne 1 -or $routes.Count -ne 1 -or $routes[0].status -ne 'candidate') {
        throw 'Portable launch returned an unexpected reconstruction.'
    }
    if (-not (Test-Path -LiteralPath (Join-Path $relocated 'licenses\rust\COPYRIGHT.html') -PathType Leaf)) {
        throw 'Toolchain notices missing from portable directory.'
    }
    Write-Output 'Portable validation passed. Built, tested and launched from a relocated directory.'
} finally {
    if ($blocked) { Remove-NetFirewallRule -DisplayName $rule }
    $env:PATH = $savedPath
    [IO.Directory]::Delete($temp, $true)
}
