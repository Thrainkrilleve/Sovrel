# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Sovrel's Windows services (docs/design/bare-metal.md, slice 12), for real: install.ps1 puts the
# release in C:\Program Files\Sovrel, `sovrel service install` registers both services and sets
# the ACLs on C:\ProgramData\Sovrel, then:
#
#   - Sovrel starts as NT AUTHORITY\LocalService, passes --health, writes its log file and the Event Log;
#   - killed, the service manager starts it again;
#   - stopped, it stops cleanly and lets the port go;
#   - SovrelBackup starts as NT AUTHORITY\LocalService and takes an encrypted backup;
#   - a normal user can read none of the settings, credentials, backups or logs;
#   - `sovrel service remove` takes both services away and keeps the data.
#
#   powershell -File scripts/test-windows-services.ps1 -Dist <folder> [-Cache <folder>]
#
# The folder holds sovrel-<version>-windows-x64.zip. PostgreSQL 18 comes from EnterpriseDB's
# binaries (hash pinned) in -Cache. For CI's throwaway Windows runners: it needs Administrator,
# changes the machine (services, a local user, C:\Program Files\Sovrel, C:\ProgramData\Sovrel)
# and refuses to run where Sovrel is already installed.

param(
    [Parameter(Mandatory = $true)][string] $Dist,
    [string] $Cache = (Join-Path ([IO.Path]::GetTempPath()) 'sovrel-test-cache')
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$PgZipUrl = 'https://get.enterprisedb.com/postgresql/postgresql-18.7-1-windows-x64-binaries.zip'
$PgZipSha256 = 'ead0bbc27fb678fa24dcf86b738981323042abd073c744103bf7f3aed23f9a33'
# This port, or a free one: Windows reserves ranges of ports at random (Hyper-V), and binding one
# of those fails with "Permission denied".
function Get-UsablePort([int] $preferred) {
    foreach ($p in @($preferred, 0)) {
        $l = New-Object System.Net.Sockets.TcpListener ([System.Net.IPAddress]::Loopback), $p
        try { $l.Start(); return $l.LocalEndpoint.Port } catch { Write-Host "port $p can't be used: $_" } finally { $l.Stop() }
    }
    throw 'no free port'
}
$PgPort = Get-UsablePort 55433
$WebPort = 8767
# Placeholder credentials for the throwaway database. Not a real account.
$OwnerPass = 'svctestowner'
$AppPass = 'svctestapp'
$Data = Join-Path $env:ProgramData 'Sovrel'
$Prefix = Join-Path $env:ProgramFiles 'Sovrel'
# PostgreSQL's programs where the backup service can run them (the runner's own folders
# are not granted to LocalService or to the backup's service SID).
$PgHome = 'C:\SovrelTestPg'

function Step([string] $m) { Write-Host "`n=== $m" }
function Fail([string] $m) { throw "FAIL: $m" }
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
function Wait-For([string] $what, [int] $seconds, [scriptblock] $test) {
    for ($i = 0; $i -lt $seconds; $i++) {
        if (& $test) { return }
        Start-Sleep -Seconds 1
    }
    Fail "$what (waited ${seconds}s)"
}
function Get-Svc([string] $name) { Get-CimInstance Win32_Service -Filter "Name='$name'" }
# Start-Service wraps the Win32Exception in InvalidOperationException and then again in its own
# exception, so the first InnerException has a message and no NativeErrorCode. Walk the chain.
function Format-ErrorRecord($err) {
    $lines = New-Object System.Collections.Generic.List[string]
    $lines.Add([string]$err)
    $ex = $err.Exception
    $n = 0
    while ($null -ne $ex -and $n -lt 10) {
        $n++
        $line = "$n. $($ex.GetType().FullName): $($ex.Message)"
        $win32 = $ex -as [ComponentModel.Win32Exception]
        if ($win32) { $line += " [Win32 $($win32.NativeErrorCode)]" }
        $lines.Add($line)
        $ex = $ex.InnerException
    }
    return ($lines -join "`n")
}
function Assert-ServiceAccounts([string] $path) {
    $out = icacls $path | Out-String
    if ($LASTEXITCODE -ne 0) { Fail "icacls $path failed ($LASTEXITCODE): $out" }
    foreach ($name in 'NT SERVICE\Sovrel', 'NT SERVICE\SovrelBackup') {
        $sid = ((New-Object Security.Principal.NTAccount($name)).Translate(
                [Security.Principal.SecurityIdentifier])).Value
        if ($out -notlike "*$name*" -and $out -notlike "*$sid*") {
            Fail "$path doesn't grant $name ($sid) read and execute:`n$out"
        }
    }
}
function Test-LocalServiceStartName([string] $startName) {
    return $startName -match '^(?i)NT AUTHORITY\\LocalService$'
}
function Test-LocalServiceProcessUser([string] $owner) {
    return $owner -match '^(?i)NT AUTHORITY\\LOCAL SERVICE$'
}
function Assert-InstalledServices {
    foreach ($name in 'Sovrel', 'SovrelBackup') {
        $s = Get-Svc $name
        if (-not $s) { Fail "no $name service" }
        if (-not (Test-LocalServiceStartName $s.StartName)) { Fail "$name runs as $($s.StartName)" }
        $currentDir = Join-Path $Prefix 'current'
        if ($s.PathName -notlike "*$currentDir*") { Fail "$name runs $($s.PathName), not from $currentDir" }
        if ($s.PathName -like "*$releaseDir*") { Fail "$name is pinned to $releaseDir instead of current\" }
        if ($s.StartMode -ne 'Auto') { Fail "$name starts $($s.StartMode)" }
        if ($s.State -ne 'Stopped') { Fail "$name is $($s.State) right after install" }
        $sid = (sc.exe qsidtype $name | Out-String)
        if ($sid -notmatch 'UNRESTRICTED') { Fail "$name SERVICE_SID_TYPE is not UNRESTRICTED: $sid" }
        Write-Host "$name`: $($s.PathName) as $($s.StartName)"
    }
}
function Get-Events([string] $source) {
    @(Get-WinEvent -FilterHashtable @{ LogName = 'Application'; ProviderName = $source } -ErrorAction SilentlyContinue)
}
# What Windows knows about a service that didn't start or stay up: its own log files and events,
# the service manager's entries in the System log, and its state and exit codes.
function Show-Service([string] $name, [string] $key) {
    Write-Host "--- $name`: state, exit codes"
    Get-Svc $name | Format-List State, ExitCode, ServiceSpecificExitCode, ProcessId, PathName, StartName | Out-String | Write-Host
    Write-Host "--- $name`: log files"
    Get-ChildItem (Join-Path $Data 'logs') -Filter "$key-*" -ErrorAction SilentlyContinue |
        ForEach-Object { Write-Host "[$($_.Name)]"; Get-Content $_.FullName -Tail 60 | Write-Host }
    Write-Host "--- $name`: Application log"
    Get-Events $name | Select-Object -First 10 | ForEach-Object { Write-Host "$($_.TimeCreated) $($_.LevelDisplayName): $($_.Message)" }
    $since = (Get-Date).AddMinutes(-15)
    foreach ($logName in 'System', 'Application') {
        Write-Host "--- $logName log, last 15 minutes, newest first (crashes show as Application Error)"
        @(Get-WinEvent -FilterHashtable @{ LogName = $logName; StartTime = $since } -ErrorAction SilentlyContinue) |
            Where-Object { $_.Level -le 3 -or $_.ProviderName -match 'Service Control|Sovrel|Application Error|Windows Error' } |
            Select-Object -First 25 |
            ForEach-Object { Write-Host "$($_.TimeCreated) [$($_.ProviderName) $($_.Id) $($_.LevelDisplayName)] $($_.Message)" }
    }
    Write-Host "--- binary and LocalService profile"
    if ($exe) { icacls $exe }
    $prof = Join-Path $env:SystemRoot 'ServiceProfiles\LocalService'
    Write-Host "profile $prof exists=$(Test-Path $prof)"
    Write-Host "--- sc.exe"
    foreach ($q in 'queryex', 'qc', 'qsidtype', 'qfailure') { Get-ExitCode { sc.exe $q $name | Out-Host } | Out-Null }
    Write-Host "--- $Data"
    Get-ChildItem $Data -Recurse -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "$($_.FullName) $($_.Length)" }
}

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { Fail 'run it as Administrator (it is meant for throwaway CI runners)' }
if ((Get-Service Sovrel -ErrorAction SilentlyContinue) -or (Test-Path $Prefix) -or (Test-Path $Data)) {
    Fail "Sovrel is already installed on this machine; this test only runs on a clean one"
}

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$zip = Get-ChildItem -Path $Dist -Filter 'sovrel-v*-windows-x64.zip' | Select-Object -First 1
if (-not $zip) { Fail "no sovrel-v*-windows-x64.zip in $Dist" }
$rel = $zip.BaseName.Substring(7, $zip.BaseName.Length - 7 - '-windows-x64'.Length)
$work = Join-Path ([IO.Path]::GetTempPath()) ('sovrel-svctest-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $work | Out-Null
$web = $null
$pgData = Join-Path $work 'pgdata'
$user = 'sovrelsvctest'

try {
    Step "install the release into $Prefix"
    $site = Join-Path $work 'web'
    New-Item -ItemType Directory $site | Out-Null
    Copy-Item $zip.FullName, (Join-Path $repo 'packaging\windows\install.ps1') $site
    $lines = foreach ($f in Get-ChildItem $site) {
        '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 $f.FullName).Hash.ToLowerInvariant(), $f.Name
    }
    [IO.File]::WriteAllText((Join-Path $site 'SHA256SUMS'), (($lines -join "`n") + "`n"))
    $python = Get-Command python -ErrorAction SilentlyContinue
    if (-not $python) { $python = Get-Command python3 }
    $web = Start-Process -FilePath $python.Source -PassThru -WindowStyle Hidden `
        -ArgumentList @('-m', 'http.server', "$WebPort", '--bind', '127.0.0.1', '--directory', "`"$site`"")
    Start-Sleep -Seconds 2
    $env:SOVREL_RELEASE_URL = "http://127.0.0.1:$WebPort"
    $env:SOVREL_NO_PATH = '1'
    Invoke-Native 'install.ps1' {
        & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $site 'install.ps1') -NoSetup
    }
    Remove-Item Env:\SOVREL_RELEASE_URL, Env:\SOVREL_NO_PATH
    $exe = Join-Path $Prefix 'current\sovrel.exe'
    $releaseDir = Join-Path $Prefix "releases\$rel"

    Step "sovrel service install (twice: it's safe to repeat)"
    Invoke-Native 'service install' { & $exe service install }
    Invoke-Native 'service install, again' { & $exe service install }
    Assert-InstalledServices
    # An existing service that still logs on as another account is moved to LocalService.
    foreach ($name in 'Sovrel', 'SovrelBackup') {
        Invoke-Native "sc.exe config $name LocalSystem" { sc.exe config $name obj= LocalSystem | Out-Null }
        $s = Get-Svc $name
        if ($s.StartName -notmatch '(?i)LocalSystem') { Fail "$name was not moved to LocalSystem: $($s.StartName)" }
    }
    Invoke-Native 'service install, after LocalSystem' { & $exe service install }
    Assert-InstalledServices
    Assert-ServiceAccounts $exe
    Assert-ServiceAccounts (Join-Path $Prefix 'current\sovrel-backup.exe')
    $acl = (Get-Acl (Join-Path $Data 'credentials\sovrel')).Access | ForEach-Object { "$($_.IdentityReference)" }
    if ($acl -notcontains 'NT SERVICE\Sovrel') { Fail "credentials\sovrel doesn't name NT SERVICE\Sovrel: $acl" }
    if ($acl -match 'Users|Everyone|Authenticated') { Fail "credentials\sovrel lets others in: $acl" }

    Step "PostgreSQL 18 on port $PgPort"
    New-Item -ItemType Directory -Force $Cache | Out-Null
    $pgZip = Join-Path $Cache 'postgresql-18.7-1-windows-x64-binaries.zip'
    if (-not (Test-Path $pgZip) -or (Get-FileHash -Algorithm SHA256 $pgZip).Hash.ToLowerInvariant() -ne $PgZipSha256) {
        Invoke-WebRequest -UseBasicParsing $PgZipUrl -OutFile $pgZip
    }
    if ((Get-FileHash -Algorithm SHA256 $pgZip).Hash.ToLowerInvariant() -ne $PgZipSha256) { Fail 'the PostgreSQL zip hash' }
    Expand-Archive -Path $pgZip -DestinationPath $PgHome
    $pgBin = Join-Path $PgHome 'pgsql\bin'
    # The runner ships its own PostgreSQL (14 on 2022, 17 on 2025). Keep this throwaway 18
    # off that install's PATH and environment.
    foreach ($v in @('PGDATA', 'PGPORT', 'PGHOST', 'PGUSER', 'PGDATABASE', 'PGSERVICE', 'PGBIN', 'PGROOT', 'PGPASSFILE')) {
        Remove-Item "Env:$v" -ErrorAction SilentlyContinue
    }
    $env:PATH = "$pgBin;$env:PATH"
    # The backup's unrestricted service SID is on the process token; grant that SID so the
    # other LocalService processes still cannot run these tools.
    Invoke-Native 'icacls PostgreSQL for the backup service' {
        icacls $PgHome /grant 'NT SERVICE\SovrelBackup:(OI)(CI)RX' | Out-Null
    }
    $pw = Join-Path $work 'pw.txt'
    [IO.File]::WriteAllText($pw, $OwnerPass)
    Invoke-Native 'initdb' { & (Join-Path $pgBin 'initdb.exe') -D $pgData -U sovrel_owner --pwfile=$pw -A scram-sha-256 -E UTF8 --no-locale }
    $pgLog = Join-Path $work 'pg.log'
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & (Join-Path $pgBin 'pg_ctl.exe') -D $pgData -l $pgLog -w -o "-p $PgPort -h 127.0.0.1" start
        $pgStart = $LASTEXITCODE
    } finally { $ErrorActionPreference = $eap }
    if ($pgStart -ne 0) {
        if (Test-Path $pgLog) { Get-Content $pgLog | Write-Host }
        Fail "pg_ctl start (exit $pgStart)"
    }
    $env:PGPASSWORD = $OwnerPass
    $psql = Join-Path $pgBin 'psql.exe'
    Invoke-Native 'create database' { & $psql -h 127.0.0.1 -p $PgPort -U sovrel_owner -d postgres -v ON_ERROR_STOP=1 -c 'CREATE DATABASE sovrel' }
    Invoke-Native 'create sovrel_app' {
        & $psql -h 127.0.0.1 -p $PgPort -U sovrel_owner -d sovrel -v ON_ERROR_STOP=1 `
            -c "CREATE ROLE sovrel_app LOGIN PASSWORD '$AppPass'" -c 'GRANT CONNECT ON DATABASE sovrel TO sovrel_app'
    }
    Remove-Item Env:\PGPASSWORD
    $env:DATABASE_MIGRATE_URL = "postgres://sovrel_owner:$OwnerPass@127.0.0.1:$PgPort/sovrel"
    Invoke-Native 'sovrel migrate' { & $exe migrate }
    Remove-Item Env:\DATABASE_MIGRATE_URL

    Step "settings and credentials, as setup will write them"
    $key = -join ((1..32) | ForEach-Object { '{0:x2}' -f (Get-Random -Maximum 256) })
    $creds = Join-Path $Data 'credentials'
    [IO.File]::WriteAllText((Join-Path $creds 'sovrel\database-url'), "postgres://sovrel_app:$AppPass@127.0.0.1:$PgPort/sovrel`n")
    [IO.File]::WriteAllText((Join-Path $creds 'sovrel\vault-master-keys'), "1:$key`n")
    [IO.File]::WriteAllText((Join-Path $creds 'sovrel\eve-client-secret'), "svctest`n")
    Add-Content -Path (Join-Path $Data 'sovrel.env') -Encoding ascii -Value @(
        'PUBLIC_URL=http://localhost:8080', 'LISTEN=127.0.0.1:8080', 'EVE_CLIENT_ID=svctest')
    # UTF-8 without a BOM, LF line ending: libpq's password-file format. The service drops a
    # machine-wide PGPASSWORD (GitHub's runners set one) so pg_dump actually reads this file.
    $utf8 = New-Object System.Text.UTF8Encoding $false
    [IO.File]::WriteAllText((Join-Path $creds 'backup\pgpass'), "127.0.0.1:${PgPort}:*:sovrel_owner:$OwnerPass`n", $utf8)
    $ageKey = Join-Path $work 'age.key'
    Invoke-Native 'age-keygen' { & (Join-Path $Prefix 'current\age-keygen.exe') -o $ageKey }
    $recipient = (& (Join-Path $Prefix 'current\age-keygen.exe') -y $ageKey | Out-String).Trim()
    Add-Content -Path (Join-Path $Data 'backup.env') -Encoding ascii -Value @(
        'PGHOST=127.0.0.1', "PGPORT=$PgPort", 'PGUSER=sovrel_owner', 'PGDATABASE=sovrel',
        "PGPASSFILE=$creds\backup\pgpass", "BACKUP_AGE_RECIPIENT=$recipient", 'BACKUP_KEEP_DAYS=14',
        "SOVREL_PATH=$pgBin")

    Step "Sovrel starts, passes --health, logs to its file and the Event Log"
    try {
        Start-Service Sovrel
        Wait-For 'sovrel --health' 90 { (Get-ExitCode { & $exe --health }) -eq 0 }
    } catch {
        Write-Host "Sovrel didn't come up:`n$(Format-ErrorRecord $_)"
        Show-Service 'Sovrel' 'sovrel'
        throw
    }
    $s = Get-Svc 'Sovrel'
    if ($s.State -ne 'Running') { Fail "Sovrel is $($s.State)" }
    $owner = (Get-Process -Id $s.ProcessId -IncludeUserName).UserName
    if (-not (Test-LocalServiceProcessUser $owner)) { Fail "the process runs as $owner" }
    $day = (Get-Date).ToUniversalTime().ToString('yyyy-MM-dd')
    $log = Join-Path $Data "logs\sovrel-$day.log"
    Wait-For "$log mentions listening" 10 { (Test-Path $log) -and ((Get-Content $log -Raw) -match 'listening') }
    if ((Get-Content $log -Raw).Contains([string][char]27)) { Fail 'the log file has terminal colours' }
    $started = Get-Events 'Sovrel' | Where-Object { $_.Message -eq "Sovrel $($rel.Substring(1)) started" }
    if (-not $started) { Fail "no 'started' event: $((Get-Events 'Sovrel' | Select-Object -First 3).Message)" }
    Write-Host "health ok; running as $owner; $log; event: $($started[0].Message)"

    Step "killed, the service manager starts it again"
    $first = $s.ProcessId
    Stop-Process -Id $first -Force
    try {
        Wait-For 'a new Sovrel process' 60 { $p = (Get-Svc 'Sovrel').ProcessId; $p -and $p -ne $first }
        Wait-For 'sovrel --health after the restart' 90 { (Get-ExitCode { & $exe --health }) -eq 0 }
    } catch {
        Show-Service 'Sovrel' 'sovrel'
        throw
    }
    Write-Host "restarted: $first -> $((Get-Svc 'Sovrel').ProcessId)"

    Step "stopped, it stops cleanly"
    $t = [Diagnostics.Stopwatch]::StartNew()
    Stop-Service Sovrel
    $t.Stop()
    if ((Get-Svc 'Sovrel').State -ne 'Stopped') { Fail 'Sovrel did not stop' }
    if ($t.Elapsed.TotalSeconds -gt 30) { Fail "stopping took $([int]$t.Elapsed.TotalSeconds)s" }
    if ((Get-ExitCode { & $exe --health }) -eq 0) { Fail 'still answering after the stop' }
    if (-not (Get-Events 'Sovrel' | Where-Object { $_.Message -eq 'Sovrel stopped' })) { Fail "no 'stopped' event" }
    # Killing it isn't the service's own failure, and the stop was clean: no error events.
    $errors = Get-Events 'Sovrel' | Where-Object { $_.Level -eq 2 }
    if ($errors) { Fail "error events: $($errors.Message)" }
    Write-Host "stopped in $([math]::Round($t.Elapsed.TotalSeconds, 1))s"

    Step "SovrelBackup takes an encrypted backup"
    $backups = Join-Path $Data 'backups'
    try {
        Start-Service SovrelBackup
        Wait-For 'an encrypted backup' 120 { @(Get-ChildItem $backups -Filter '*.dump.age' -ErrorAction SilentlyContinue).Count -gt 0 }
    } catch {
        Write-Host "no backup:`n$(Format-ErrorRecord $_)"
        Show-Service 'SovrelBackup' 'backup'
        throw
    }
    $b = Get-Svc 'SovrelBackup'
    if ($b.State -ne 'Running') { Fail "SovrelBackup is $($b.State)" }
    $owner = (Get-Process -Id $b.ProcessId -IncludeUserName).UserName
    if (-not (Test-LocalServiceProcessUser $owner)) { Fail "the backup runs as $owner" }
    $dump = Get-ChildItem $backups -Filter '*.dump.age' | Select-Object -First 1
    $plain = Join-Path $work 'check.dump'
    Invoke-Native 'age -d' { & (Join-Path $Prefix 'current\age.exe') -d -i $ageKey -o $plain $dump.FullName }
    Invoke-Native 'pg_restore --list' { & (Join-Path $pgBin 'pg_restore.exe') --list $plain | Out-Null }
    Stop-Service SovrelBackup
    if ((Get-Svc 'SovrelBackup').State -ne 'Stopped') { Fail 'SovrelBackup did not stop' }
    Write-Host "$($dump.Name): $($dump.Length) bytes, decrypts and lists; run as $owner"

    Step "a normal user can read none of it"
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SovrelLogon {
    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern bool LogonUser(string user, string domain, string password, int type, int provider, out IntPtr token);
}
'@
    $chars = 'abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789'
    $secret = -join ((1..20) | ForEach-Object { $chars[(Get-Random -Maximum $chars.Length)] }) + '#9a'
    Invoke-Native 'net user /add' { net user $user $secret /add /y | Out-Null }
    $token = [IntPtr]::Zero
    # A network logon: no profile, no desktop, a normal user's token.
    if (-not [SovrelLogon]::LogonUser($user, '.', $secret, 3, 0, [ref]$token)) {
        Fail "LogonUser: $([ComponentModel.Win32Exception]::new().Message)"
    }
    $secret = $null
    $paths = @(
        (Join-Path $Data 'sovrel.env'), (Join-Path $Data 'backup.env'),
        (Join-Path $creds 'sovrel\database-url'), (Join-Path $creds 'sovrel\vault-master-keys'),
        (Join-Path $creds 'backup\pgpass'), $dump.FullName, $log
    )
    $results = [Security.Principal.WindowsIdentity]::RunImpersonated(
        [Microsoft.Win32.SafeHandles.SafeAccessTokenHandle]::new($token), [Func[object]] {
            $r = @{}
            foreach ($p in $paths + @((Join-Path $Prefix 'current\VERSION'))) {
                try { [IO.File]::ReadAllBytes($p) | Out-Null; $r[$p] = 'read' }
                catch [UnauthorizedAccessException] { $r[$p] = 'denied' }
                catch { $r[$p] = "other: $($_.Exception.Message)" }
            }
            foreach ($d in @($backups, (Join-Path $Data 'logs'), $creds)) {
                try { [IO.Directory]::GetFiles($d) | Out-Null; $r[$d] = 'listed' }
                catch [UnauthorizedAccessException] { $r[$d] = 'denied' }
                catch { $r[$d] = "other: $($_.Exception.Message)" }
            }
            $r
        })
    # The user does exist and can read what everyone may: the release itself.
    if ($results[(Join-Path $Prefix 'current\VERSION')] -ne 'read') { Fail "the test user can't read the release: $($results | Out-String)" }
    foreach ($p in $paths + @($backups, (Join-Path $Data 'logs'), $creds)) {
        if ($results[$p] -ne 'denied') { Fail "a normal user got '$($results[$p])' for $p" }
        Write-Host "denied: $p"
    }

    Step "asking what 'service remove' does doesn't do it"
    foreach ($ask in '--help', '-h') {
        $said = & $exe service remove $ask | Out-String
        if ($LASTEXITCODE -ne 0 -or $said -notmatch 'usage: sovrel service') { Fail "service remove $ask (exit $LASTEXITCODE): $said" }
    }
    foreach ($name in 'Sovrel', 'SovrelBackup') {
        if (-not (Get-Svc $name)) { Fail "asking for help removed $name" }
    }

    Step "sovrel service remove"
    Invoke-Native 'service remove' { & $exe service remove }
    foreach ($name in 'Sovrel', 'SovrelBackup') {
        if (Get-Svc $name) { Fail "$name is still registered" }
    }
    if (-not (Test-Path $dump.FullName)) { Fail 'remove deleted the backups' }
    if (-not (Test-Path (Join-Path $creds 'sovrel\database-url'))) { Fail 'remove deleted the credentials' }
    Write-Host "`nAll Windows service checks passed for $rel."
} catch {
    # Said here, before the clean-up, so nothing there can hide it.
    Write-Host "`n$_`n$($_.ScriptStackTrace)"
    throw
} finally {
    $ErrorActionPreference = 'Continue'
    foreach ($name in 'Sovrel', 'SovrelBackup') {
        if (Get-Service $name -ErrorAction SilentlyContinue) { Stop-Service $name -Force -ErrorAction SilentlyContinue }
    }
    if (Test-Path (Join-Path $pgData 'postmaster.pid')) {
        Get-ExitCode { & (Join-Path $PgHome 'pgsql\bin\pg_ctl.exe') -D $pgData -m fast stop } | Out-Null
    }
    if ($web -and -not $web.HasExited) { Stop-Process -Id $web.Id -Force -ErrorAction SilentlyContinue }
    if (Get-LocalUser $user -ErrorAction SilentlyContinue) { Get-ExitCode { net user $user /delete } | Out-Null }
}
