#Requires -Version 5.1
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 6) {
    [System.Net.ServicePointManager]::SecurityProtocol =
        [System.Net.ServicePointManager]::SecurityProtocol -bor [System.Net.SecurityProtocolType]::Tls12
}

$Repository = 'masterhej/cybercenter'
$AssetName = 'cybercenter-x86_64-pc-windows-msvc.zip'
$DownloadBase = "https://github.com/$Repository/releases/latest/download"
$ZipUrl = "$DownloadBase/$AssetName"
$SumsUrl = "$DownloadBase/SHA256SUMS"

$InstallDir = [System.Environment]::GetEnvironmentVariable('CYBERCENTER_INSTALL_DIR')
if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    if ([string]::IsNullOrWhiteSpace([System.Environment]::GetEnvironmentVariable('LOCALAPPDATA'))) {
        throw 'cybercenter installer: LOCALAPPDATA is not set; set CYBERCENTER_INSTALL_DIR instead'
    }
    $InstallDir = Join-Path ([System.Environment]::GetEnvironmentVariable('LOCALAPPDATA')) 'Programs\cybercenter'
}
$InstallDir = [System.Environment]::ExpandEnvironmentVariables($InstallDir).Trim()
if ($InstallDir -notmatch '^([A-Za-z]:[\\/]|\\\\[^\\/]+[\\/][^\\/]+)') {
    throw "cybercenter installer: CYBERCENTER_INSTALL_DIR must be a fully qualified Windows path (got '$InstallDir')"
}
$InstallDir = [System.IO.Path]::GetFullPath($InstallDir)
if ($InstallDir.Contains(';')) {
    throw 'cybercenter installer: install directory must not contain semicolons'
}

$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) ('cybercenter-install-' + [System.Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $TempDir | Out-Null

try {
    $ZipPath = Join-Path $TempDir $AssetName
    $SumsPath = Join-Path $TempDir 'SHA256SUMS'
    Invoke-WebRequest -Uri $ZipUrl -OutFile $ZipPath -UseBasicParsing
    Invoke-WebRequest -Uri $SumsUrl -OutFile $SumsPath -UseBasicParsing

    $ExpectedHash = $null
    foreach ($Line in Get-Content -LiteralPath $SumsPath) {
        $Parts = $Line.Trim() -split '\s+', 2
        if ($Parts.Count -lt 2) {
            continue
        }
        $Name = $Parts[1].Trim().TrimStart('*')
        if ($Name -eq $AssetName) {
            $ExpectedHash = $Parts[0]
            break
        }
    }
    if ([string]::IsNullOrWhiteSpace($ExpectedHash)) {
        throw "cybercenter installer: SHA256SUMS does not contain $AssetName"
    }

    $ActualHash = (Get-FileHash -LiteralPath $ZipPath -Algorithm SHA256).Hash
    if ($ActualHash -ne $ExpectedHash) {
        throw "cybercenter installer: SHA-256 mismatch for $AssetName (expected $ExpectedHash, got $ActualHash)"
    }

    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    Expand-Archive -LiteralPath $ZipPath -DestinationPath $InstallDir -Force
    $ExePath = Join-Path $InstallDir 'cybercenter.exe'
    if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
        throw "cybercenter installer: archive did not contain cybercenter.exe"
    }

    $InstallKey = ($InstallDir.Trim() -replace '[\\/]+$', '')
    $UserPath = [System.Environment]::GetEnvironmentVariable('Path', 'User')
    $AlreadyPresent = $false
    if (-not [string]::IsNullOrWhiteSpace($UserPath)) {
        foreach ($Entry in ($UserPath -split ';')) {
            if ([string]::IsNullOrWhiteSpace($Entry)) {
                continue
            }
            $Expanded = ([System.Environment]::ExpandEnvironmentVariables($Entry).Trim() -replace '[\\/]+$', '')
            if ($Expanded -ieq $InstallKey) {
                $AlreadyPresent = $true
                break
            }
        }
    }

    if (-not $AlreadyPresent) {
        if ([string]::IsNullOrEmpty($UserPath)) {
            $NewUserPath = $InstallDir
        }
        elseif ($UserPath.EndsWith(';')) {
            $NewUserPath = $UserPath + $InstallDir
        }
        else {
            $NewUserPath = $UserPath + ';' + $InstallDir
        }
        [System.Environment]::SetEnvironmentVariable('Path', $NewUserPath, 'User')
    }

    $ProcessPathPresent = $false
    foreach ($Entry in ($env:Path -split ';')) {
        if (($Entry.Trim() -replace '[\\/]+$', '') -ieq $InstallKey) {
            $ProcessPathPresent = $true
            break
        }
    }
    if (-not $ProcessPathPresent) {
        $env:Path = $InstallDir + ';' + $env:Path
    }
}
finally {
    if (Test-Path -LiteralPath $TempDir) {
        Remove-Item -LiteralPath $TempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

Write-Host "cybercenter installed to $InstallDir"
if ($AlreadyPresent) {
    Write-Host 'user PATH already contains the install directory'
}
else {
    Write-Host 'added the install directory to the user PATH; restart terminals to use it everywhere'
}
