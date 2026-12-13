$Owner = if ($env:BADGEUPGRADER_OWNER) { $env:BADGEUPGRADER_OWNER } else { "itzzhazzy" }
$Repo  = "BadgeUpgrader"
$Tag   = $env:BADGEUPGRADER_TAG
$Dir   = Join-Path $env:LOCALAPPDATA "BadgeUpgrader"
$Bin   = "badgeupgrader-windows-x86_64.exe"
$Exe   = Join-Path $Dir "badgeupgrader.exe"

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$ProgressPreference = "SilentlyContinue"

if (-not $Tag) {
    $rel = Invoke-RestMethod -UseBasicParsing -Uri "https://api.github.com/repos/$Owner/$Repo/releases/latest" -Headers @{ "User-Agent" = "BadgeUpgrader-installer" }
    $Tag = $rel.tag_name
}
if ($Tag -notmatch '^[A-Za-z0-9._-]+$') { throw "Invalid release tag '$Tag'" }

$Base = "https://github.com/$Owner/$Repo/releases/download/$Tag"
$tmpSums = Join-Path ([IO.Path]::GetTempPath()) ("badgeupgrader-sums-" + [Guid]::NewGuid().ToString("N"))
$tmpExe  = "$Exe.download"

try {
    Invoke-WebRequest -UseBasicParsing -Uri "$Base/SHA256SUMS" -OutFile $tmpSums
    $expected = $null
    foreach ($line in Get-Content -Path $tmpSums) {
        if ($line -match '^([0-9a-fA-F]{64})\s+\*?(.+?)\s*$' -and $Matches[2] -eq $Bin) {
            $expected = $Matches[1].ToLower()
            break
        }
    }
    if (-not $expected) { throw "Checksum for $Bin not found in SHA256SUMS" }

    if (Test-Path $Exe) {
        $current = (Get-FileHash -Algorithm SHA256 -Path $Exe).Hash.ToLower()
        if ($current -eq $expected) {
            Write-Host "BadgeUpgrader $Tag is already installed and up to date." -ForegroundColor Green
            Start-Process -FilePath $Exe -WorkingDirectory $Dir
            return
        }
    }

    New-Item -ItemType Directory -Force -Path $Dir | Out-Null
    Write-Host "Downloading BadgeUpgrader $Tag..." -ForegroundColor Yellow
    Invoke-WebRequest -UseBasicParsing -Uri "$Base/$Bin" -OutFile $tmpExe
    $actual = (Get-FileHash -Algorithm SHA256 -Path $tmpExe).Hash.ToLower()
    if ($actual -ne $expected) { throw "Checksum mismatch (expected $expected, got $actual)" }

    Move-Item -Force -Path $tmpExe -Destination $Exe
    Write-Host "Installed to $Exe (session.json preserved)" -ForegroundColor Green
    Start-Process -FilePath $Exe -WorkingDirectory $Dir
} finally {
    Remove-Item -Force -ErrorAction SilentlyContinue $tmpSums, $tmpExe
}
