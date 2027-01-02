# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# The bare-metal Windows release (docs/design/bare-metal.md, slice 11), tried on this machine:
# packaging/windows/install.ps1 downloads the zip from a local web server standing in for the
# GitHub release, checks it against SHA256SUMS and unpacks it into a scratch folder. Then
# `sovrel migrate` runs against a throwaway PostgreSQL 18, `sovrel serve` starts, and
# `sovrel --health` must pass. install.ps1 must also refuse a zip that doesn't match SHA256SUMS,
# a zip with an entry outside its folder, and a second install over a different one.
#
#   powershell -File scripts/test-windows-zip.ps1 -Dist <folder> [-PgBin <PostgreSQL bin folder>]
#
# The folder holds sovrel-<version>-windows-x64.zip, built by packaging/windows/build.ps1.
# Without -PgBin, PostgreSQL 18 is downloaded (EnterpriseDB's binaries, hash pinned below) into
# -Cache. Needs Python 3 for the web server. Nothing outside the scratch folder is changed, and
# no administrator is needed.

param(
    [Parameter(Mandatory = $true)][string] $Dist,
    [string] $PgBin = "",
    [string] $Cache = (Join-Path ([IO.Path]::GetTempPath()) 'sovrel-test-cache')
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$PgZipUrl = 'https://get.enterprisedb.com/postgresql/postgresql-18.7-1-windows-x64-binaries.zip'
$PgZipSha256 = 'ead0bbc27fb678fa24dcf86b738981323042abd073c744103bf7f3aed23f9a33'
$WebPort = 8765
# This port, or a free one: Windows reserves ranges of ports at random (Hyper-V), and binding one
# of those fails with "Permission denied".
function Get-UsablePort([int] $preferred) {
    foreach ($p in @($preferred, 0)) {
        $l = New-Object System.Net.Sockets.TcpListener ([System.Net.IPAddress]::Loopback), $p
        try { $l.Start(); return $l.LocalEndpoint.Port } catch { Write-Host "port $p can't be used: $_" } finally { $l.Stop() }
    }
    throw 'no free port'
}
$PgPort = Get-UsablePort 55432
# Placeholder credentials for the throwaway database. Not a real account.
$OwnerPass = 'wintestowner'
$AppPass = 'wintestapp'

function Step([string] $m) { Write-Host "`n=== $m" }
function Fail([string] $m) { throw "FAIL: $m" }
# Native programs are judged by their exit code (Windows PowerShell 5.1 turns their stderr into
# errors when it is redirected).
function Invoke-Native([string] $what, [scriptblock] $run) {
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { & $run } finally { $ErrorActionPreference = $eap }
    if ($LASTEXITCODE -ne 0) { Fail "$what (exit $LASTEXITCODE)" }
}
function Get-ExitCode([scriptblock] $run) {
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { & $run *> $null } finally { $ErrorActionPreference = $eap }
    return $LASTEXITCODE
}

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$zip = Get-ChildItem -Path $Dist -Filter 'sovrel-v*-windows-x64.zip' | Select-Object -First 1
if (-not $zip) { Fail "no sovrel-v*-windows-x64.zip in $Dist" }
$stem = $zip.BaseName
$rel = $stem.Substring(7, $stem.Length - 7 - '-windows-x64'.Length)
$work = Join-Path ([IO.Path]::GetTempPath()) ('sovrel-wintest-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $work | Out-Null
$web = $null
$pgData = Join-Path $work 'pgdata'
$serve = $null

try {
    Step "release folders: good, a bad hash, an entry outside the folder"
    foreach ($d in 'good', 'badhash', 'escape') { New-Item -ItemType Directory (Join-Path $work "web\$d") | Out-Null }
    $installer = Join-Path $repo 'packaging\windows\install.ps1'
    function Write-Sums([string] $dir, [string] $zipPath) {
        $lines = foreach ($f in @($zipPath, (Join-Path $dir 'install.ps1'))) {
            '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 $f).Hash.ToLowerInvariant(), (Split-Path -Leaf $f)
        }
        [IO.File]::WriteAllText((Join-Path $dir 'SHA256SUMS'), (($lines -join "`n") + "`n"))
    }
    $good = Join-Path $work 'web\good'
    Copy-Item $zip.FullName, $installer $good
    Write-Sums $good (Join-Path $good $zip.Name)
    $bad = Join-Path $work 'web\badhash'
    Copy-Item (Join-Path $good 'SHA256SUMS'), $installer $bad
    [IO.File]::WriteAllBytes((Join-Path $bad $zip.Name), [byte[]](1..64))
    # A zip whose one entry climbs out of the top folder.
    $esc = Join-Path $work 'web\escape'
    Copy-Item $installer $esc
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $z = [IO.Compression.ZipFile]::Open((Join-Path $esc $zip.Name), 'Create')
    try {
        $e = $z.CreateEntry("$stem/../evil.txt")
        $w = New-Object IO.StreamWriter($e.Open())
        $w.Write('x'); $w.Dispose()
    } finally { $z.Dispose() }
    Write-Sums $esc (Join-Path $esc $zip.Name)

    $python = (Get-Command python -ErrorAction SilentlyContinue)
    if (-not $python) { $python = Get-Command python3 }
    $web = Start-Process -FilePath $python.Source -PassThru -WindowStyle Hidden `
        -ArgumentList @('-m', 'http.server', "$WebPort", '--bind', '127.0.0.1', '--directory', "`"$(Join-Path $work 'web')`"")
    Start-Sleep -Seconds 2
    $base = "http://127.0.0.1:$WebPort"

    $prefix = Join-Path $work 'Sovrel'
    $env:SOVREL_PREFIX = $prefix
    $env:SOVREL_NO_PATH = '1'
    function Install([string] $from, [string[]] $more = @()) {
        $env:SOVREL_RELEASE_URL = "$base/$from"
        $eap = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
            $out = & powershell -NoProfile -ExecutionPolicy Bypass -File $installer -NoSetup @more 2>&1 | Out-String
        } finally { $ErrorActionPreference = $eap }
        return [pscustomobject]@{ Code = $LASTEXITCODE; Out = $out }
    }

    Step "install.ps1 refuses a zip that doesn't match SHA256SUMS"
    $r = Install 'badhash'
    if ($r.Code -eq 0 -or $r.Out -notmatch "doesn't match SHA256SUMS") { Fail "a bad hash was not refused:`n$($r.Out)" }
    if (Test-Path $prefix) { Fail "the refused install left $prefix" }

    Step "install.ps1 refuses a zip with an entry outside its folder"
    $r = Install 'escape'
    if ($r.Code -eq 0 -or $r.Out -notmatch 'entry outside') { Fail "an escaping entry was not refused:`n$($r.Out)" }
    if (Test-Path $prefix) { Fail "the refused install left $prefix" }

    Step "-DryRun changes nothing"
    $r = Install 'good' @('-DryRun')
    if ($r.Code -ne 0) { Fail "-DryRun failed:`n$($r.Out)" }
    if (Test-Path $prefix) { Fail "-DryRun created $prefix" }

    Step "install"
    $r = Install 'good'
    Write-Host $r.Out
    if ($r.Code -ne 0) { Fail 'install.ps1 failed' }
    $current = Join-Path $prefix 'current'
    $target = (Get-Item $current).Target
    if ($target -is [array]) { $target = $target[0] }
    if ($target.TrimEnd('\') -ne (Join-Path $prefix "releases\$rel")) { Fail "$current points at $target" }
    $exe = Join-Path $current 'sovrel.exe'
    $said = (& $exe --version | Out-String).Trim()
    if ($said -ne "sovrel $($rel.Substring(1))") { Fail "sovrel --version said $said" }
    Invoke-Native 'age --version' { & (Join-Path $current 'age.exe') --version }
    Invoke-Native 'age-keygen --version' { & (Join-Path $current 'age-keygen.exe') --version }
    # 0xC0000135 (STATUS_DLL_NOT_FOUND) or 0xC0000139: the program doesn't load here.
    $rc = Get-ExitCode { & (Join-Path $current 'sovrel-backup.exe') health }
    if ($rc -eq -1073741515 -or $rc -eq -1073741511) { Fail "sovrel-backup.exe does not load (exit $rc)" }
    if ((Get-ExitCode { & $exe no-such-command }) -eq 0) { Fail 'an unknown command started' }

    Step "a second run is harmless; a different install is sovrel update's job"
    $r = Install 'good'
    if ($r.Code -ne 0 -or $r.Out -notmatch 'already installed') { Fail "the second run:`n$($r.Out)" }
    $other = Join-Path $prefix 'releases\v0.0.1'
    New-Item -ItemType Directory $other | Out-Null
    cmd /c rmdir "$current" | Out-Null
    New-Item -ItemType Junction -Path $current -Target $other | Out-Null
    $r = Install 'good'
    if ($r.Code -eq 0 -or $r.Out -notmatch 'sovrel update') { Fail "install.ps1 replaced a different install:`n$($r.Out)" }
    cmd /c rmdir "$current" | Out-Null
    New-Item -ItemType Junction -Path $current -Target (Join-Path $prefix "releases\$rel") | Out-Null

    Step "PostgreSQL 18"
    if (-not $PgBin) {
        New-Item -ItemType Directory -Force $Cache | Out-Null
        $pgZip = Join-Path $Cache 'postgresql-18.7-1-windows-x64-binaries.zip'
        if (-not (Test-Path $pgZip) -or (Get-FileHash -Algorithm SHA256 $pgZip).Hash.ToLowerInvariant() -ne $PgZipSha256) {
            Invoke-WebRequest -UseBasicParsing $PgZipUrl -OutFile $pgZip
        }
        $got = (Get-FileHash -Algorithm SHA256 $pgZip).Hash.ToLowerInvariant()
        if ($got -ne $PgZipSha256) { Fail "the PostgreSQL zip has hash $got, not the pinned $PgZipSha256" }
        $pgDir = Join-Path $Cache 'pg18'
        if (-not (Test-Path (Join-Path $pgDir 'pgsql\bin\postgres.exe'))) {
            if (Test-Path $pgDir) { Remove-Item -Recurse -Force $pgDir }
            Expand-Archive -Path $pgZip -DestinationPath $pgDir
        }
        $PgBin = Join-Path $pgDir 'pgsql\bin'
    }
    # The runner ships its own PostgreSQL (14 on 2022, 17 on 2025). Keep this throwaway 18
    # off that install's PATH and environment.
    foreach ($v in @('PGDATA', 'PGPORT', 'PGHOST', 'PGUSER', 'PGDATABASE', 'PGSERVICE', 'PGBIN', 'PGROOT', 'PGPASSFILE')) {
        Remove-Item "Env:$v" -ErrorAction SilentlyContinue
    }
    $env:PATH = "$PgBin;$env:PATH"
    $pw = Join-Path $work 'pw.txt'
    [IO.File]::WriteAllText($pw, $OwnerPass)
    Invoke-Native 'initdb' {
        & (Join-Path $PgBin 'initdb.exe') -D $pgData -U sovrel_owner --pwfile=$pw -A scram-sha-256 -E UTF8 --no-locale
    }
    $pgLog = Join-Path $work 'pg.log'
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & (Join-Path $PgBin 'pg_ctl.exe') -D $pgData -l $pgLog -w -o "-p $PgPort -h 127.0.0.1" start
        $pgStart = $LASTEXITCODE
    } finally { $ErrorActionPreference = $eap }
    if ($pgStart -ne 0) {
        if (Test-Path $pgLog) { Get-Content $pgLog | Write-Host }
        Fail "pg_ctl start (exit $pgStart)"
    }
    $env:PGPASSWORD = $OwnerPass
    $psql = Join-Path $PgBin 'psql.exe'
    Invoke-Native 'create database' { & $psql -h 127.0.0.1 -p $PgPort -U sovrel_owner -d postgres -v ON_ERROR_STOP=1 -c 'CREATE DATABASE sovrel' }
    Invoke-Native 'create sovrel_app' {
        & $psql -h 127.0.0.1 -p $PgPort -U sovrel_owner -d sovrel -v ON_ERROR_STOP=1 `
            -c "CREATE ROLE sovrel_app LOGIN PASSWORD '$AppPass'" -c 'GRANT CONNECT ON DATABASE sovrel TO sovrel_app'
    }
    Remove-Item Env:\PGPASSWORD

    Step "migrate, serve, health"
    $env:DATABASE_MIGRATE_URL = "postgres://sovrel_owner:$OwnerPass@127.0.0.1:$PgPort/sovrel"
    Invoke-Native 'sovrel migrate' { & $exe migrate }
    Remove-Item Env:\DATABASE_MIGRATE_URL
    $key = -join ((1..32) | ForEach-Object { '{0:x2}' -f (Get-Random -Maximum 256) })
    $env:DATABASE_URL = "postgres://sovrel_app:$AppPass@127.0.0.1:$PgPort/sovrel"
    $env:VAULT_MASTER_KEYS = "1:$key"
    $env:EVE_CLIENT_ID = 'wintest'
    $env:EVE_CLIENT_SECRET = 'wintest'
    $env:PUBLIC_URL = 'http://localhost:8080'
    $env:BIND_ADDR = '127.0.0.1:8080'
    $log = Join-Path $work 'serve.log'
    $serve = Start-Process -FilePath $exe -ArgumentList 'serve' -PassThru -WindowStyle Hidden `
        -RedirectStandardOutput $log -RedirectStandardError "$log.err"
    $ok = $false
    for ($i = 0; $i -lt 60; $i++) {
        if ((Get-ExitCode { & $exe --health }) -eq 0) { $ok = $true; break }
        if ($serve.HasExited) { break }
        Start-Sleep -Seconds 1
    }
    if (-not $ok) {
        Get-Content $log, "$log.err" -Tail 40 -ErrorAction SilentlyContinue | Write-Host
        Fail 'sovrel --health never passed'
    }
    Write-Host 'health: ok'
    Write-Host "`nAll Windows zip checks passed for $rel."
} finally {
    if ($serve -and -not $serve.HasExited) { Stop-Process -Id $serve.Id -Force -ErrorAction SilentlyContinue }
    if (Test-Path (Join-Path $pgData 'postmaster.pid')) {
        & (Join-Path $PgBin 'pg_ctl.exe') -D $pgData -m fast stop *> $null
    }
    if ($web -and -not $web.HasExited) { Stop-Process -Id $web.Id -Force -ErrorAction SilentlyContinue }
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
