#Requires -Version 5.1
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Set-Location -LiteralPath $Root

function Invoke-Checked {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Command,
        [string[]]$Arguments = @()
    )
    & $Command @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "command failed with exit code ${LASTEXITCODE}: $Command $($Arguments -join ' ')"
    }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'release-windows: cargo is required'
}

$Target = 'x86_64-pc-windows-msvc'
Invoke-Checked cargo @('test', '--all-targets', '--target', $Target)
Invoke-Checked cargo @('build', '--locked', '--release', '--target', $Target)

$Binary = Join-Path $Root "target\$Target\release\cybercenter.exe"
if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) {
    throw "release-windows: missing build output $Binary"
}

$LimitBytes = 25 * 1024 * 1024
$SizeBytes = (Get-Item -LiteralPath $Binary).Length
if ($SizeBytes -ge $LimitBytes) {
    throw "release-windows: binary is $SizeBytes bytes (limit: less than $LimitBytes)"
}

& $Binary '--help' | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "release-windows: cybercenter --help failed with exit code $LASTEXITCODE"
}

$Dist = Join-Path $Root 'dist'
$Stage = Join-Path $Dist '.stage-windows'
$ZipPath = Join-Path $Dist "cybercenter-$Target.zip"
$ExePath = Join-Path $Dist "cybercenter-$Target.exe"
$SumsPath = Join-Path $Dist 'SHA256SUMS'

if (Test-Path -LiteralPath $Dist) {
    Remove-Item -LiteralPath $Dist -Recurse -Force
}
New-Item -ItemType Directory -Path $Dist | Out-Null
New-Item -ItemType Directory -Path $Stage | Out-Null

try {
    Copy-Item -LiteralPath $Binary -Destination (Join-Path $Stage 'cybercenter.exe')
    foreach ($Name in @('LICENSE', 'NOTICE', 'README.md', 'config.example.toml')) {
        $Source = Join-Path $Root $Name
        if (-not (Test-Path -LiteralPath $Source -PathType Leaf)) {
            throw "release-windows: missing required release file $Name"
        }
        Copy-Item -LiteralPath $Source -Destination (Join-Path $Stage $Name)
    }
    Compress-Archive -Path "$Stage\*" -DestinationPath $ZipPath -Force
}
finally {
    if (Test-Path -LiteralPath $Stage) {
        Remove-Item -LiteralPath $Stage -Recurse -Force
    }
}

Copy-Item -LiteralPath $Binary -Destination $ExePath

$Lines = foreach ($Artifact in @($ZipPath, $ExePath)) {
    $Hash = (Get-FileHash -LiteralPath $Artifact -Algorithm SHA256).Hash.ToLowerInvariant()
    '{0}  {1}' -f $Hash, [System.IO.Path]::GetFileName($Artifact)
}
Set-Content -LiteralPath $SumsPath -Value $Lines -Encoding ascii

Write-Host "built $ZipPath"
Write-Host "built $ExePath"
Write-Host "built $SumsPath"
