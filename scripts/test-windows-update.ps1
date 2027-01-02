# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Operating Sovrel on Windows (docs/design/bare-metal.md, slice 14), for real: `sovrel update`,
# `rollback`, `restore`, automatic updates, `components` and `upgrade postgres`. The counterpart
# of scripts/test-linux-update.sh, with the same four releases on a local web server:
#
#   v9.9.1  the tree, built with core-api/test-unsigned (the test server's SHA256SUMS is unsigned)
#   v9.9.2  the same plus one extra migration
#   v9.9.3  v9.9.2 whose `sovrel serve` fails on purpose
#   v9.9.4  v9.9.1 under another name: an update with no migrations
#
# v9.9.1 is set up on an older PostgreSQL 18, then: the broken update must roll back with the data
# intact; the migrating update must work and bring PostgreSQL to the version the release names;
# `rollback` must restore the backup taken before it; a non-migrating update and its rollback must
# lose nothing; `restore` must round-trip; an older Caddy is updated; the scheduled task must wait
# outside its window and update inside it; an upgrade to PostgreSQL 19 killed half-way must be
# undone by --abort, and a whole one must go 18 -> 19 -> 18 with nothing lost.
#
#   powershell -File scripts/test-windows-update.ps1 -Old <folder> -New <folder> [-Cache <folder>]
#
# The folders hold the zips that become v9.9.1 and v9.9.2, built by packaging/windows/build.ps1
# with -Features core-api/test-unsigned; the second from a tree with $Migration added (see ci.yml).
# For CI's throwaway Windows runners: it needs Administrator and rustc, installs PostgreSQL and
# services, and refuses to run where Sovrel is already installed.

param(
    [Parameter(Mandatory = $true)][string] $Old,
    [Parameter(Mandatory = $true)][string] $New,
    [string] $Cache = (Join-Path ([IO.Path]::GetTempPath()) 'sovrel-test-cache')
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$WebPort = 8769
$Data = Join-Path $env:ProgramData 'Sovrel'
$Prefix = Join-Path $env:ProgramFiles 'Sovrel'
$State = Join-Path $Data 'state'
$Exe = Join-Path $Prefix 'current\sovrel.exe'
$OldPg = 'postgresql-18.6-5-windows-x64.exe'
$Installers = @($OldPg, 'postgresql-18.7-4-windows-x64.exe', 'postgresql-19.0-4-windows-x64.exe')
$Url = "http://127.0.0.1:$WebPort"

function Step([string] $m) { Write-Host "`n=== $m ($([int]$clock.Elapsed.TotalSeconds)s)" }
function Fail([string] $m) { throw "FAIL: $m" }
# Runs a program, shows its output and returns it; the exit code is in $LASTEXITCODE.
function Get-Output([scriptblock] $run) {
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { $text = & $run 2>&1 | ForEach-Object { "$_" } | Out-String } finally { $ErrorActionPreference = $eap }
    Write-Host $text
    return $text
}
function Invoke-Sovrel([string[]] $words) {
    Write-Host "> sovrel $words"
    $out = Get-Output { & $Exe @words }
    if ($LASTEXITCODE -ne 0) { Fail "sovrel $words (exit $LASTEXITCODE)" }
    return $out
}
function Deny-Sovrel([string] $why, [string[]] $words) {
    Write-Host "> sovrel $words (must fail)"
    $out = Get-Output { & $Exe @words }
    if ($LASTEXITCODE -eq 0) { Fail $why }
    return $out
}
function Wait-For([string] $what, [int] $seconds, [scriptblock] $test) {
    for ($i = 0; $i -lt $seconds; $i++) {
        if (& $test) { return }
        Start-Sleep -Seconds 1
    }
    Fail "$what (waited ${seconds}s)"
}
# SQL as the owner, or as the app with its own password.
function Invoke-Sql([string] $sql, [string] $role = 'sovrel_owner') {
    $line = if ($role -eq 'sovrel_owner') { (Get-Content (Join-Path $Data 'credentials\backup\pgpass') -Raw).Trim() -split ':' }
    $pass = if ($line) { $line[4] } else {
        ((Get-Content (Join-Path $Data 'credentials\sovrel\database-url') -Raw) -split '[:@]')[2]
    }
    $major = if ((Get-Content (Join-Path $Data 'sovrel.env') -Raw) -match '(?m)^SOVREL_SETUP_PG_MAJOR=(\d+)') { $Matches[1] }
    $psql = Join-Path $env:ProgramFiles "PostgreSQL\$major\bin\psql.exe"
    $saved = $env:PGPASSWORD
    $env:PGPASSWORD = $pass
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { return (($sql | & $psql -X -w -q -t -A -v ON_ERROR_STOP=1 -h 127.0.0.1 -p $PgPort -U $role -d sovrel 2>&1) | Out-String).Trim() }
    finally { $env:PGPASSWORD = $saved; $ErrorActionPreference = $eap }
}
function Get-Current { Split-Path -Leaf (@((Get-Item (Join-Path $Prefix 'current')).Target)[0]) }
function Assert-Current([string] $want) { if ((Get-Current) -ne $want) { Fail "on $(Get-Current), not $want" } }
function Get-Record([string] $key) { (Get-Content (Join-Path $State 'last-update.json') -Raw | ConvertFrom-Json).$key }
function Set-Marker([string] $name) {
    Invoke-Sql "INSERT INTO system_config (key, value) VALUES ('test.marker.$name', '`"$name`"')" | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail "couldn't write the marker $name" }
}
function Test-Marker([string] $name) {
    (Invoke-Sql "SELECT value #>> '{}' FROM system_config WHERE key = 'test.marker.$name'") -eq $name
}
function Test-NewTable { (Invoke-Sql "SELECT count(*) FROM pg_tables WHERE tablename = 'update_test'") -eq '1' }
function Get-PgVersion { Invoke-Sql "SELECT split_part(current_setting('server_version'), ' ', 1)" }
function Assert-Roles([string] $after) {
    if ((Invoke-Sql 'SELECT current_user' 'sovrel_app') -ne 'sovrel_app') { Fail "after $after, the app role can't sign in" }
    Invoke-Sql 'CREATE TABLE app_may_not (id INT)' 'sovrel_app' | Out-Null
    if ($LASTEXITCODE -eq 0) { Fail "after $after, the app role can create tables" }
    $on = @(Get-NetTCPConnection -State Listen -LocalPort $PgPort | ForEach-Object LocalAddress | Sort-Object -Unique)
    if ("$on" -ne '127.0.0.1') { Fail "after $after, PostgreSQL listens on $on" }
}
# Copies of the database that a finished run must not leave.
function Assert-NoCopies([string] $after) {
    $left = @(Get-ChildItem $State -Force | Where-Object { $_.Name -match '\.(dump|age|sql|new|xml)$' })
    if ($left) { Fail "after $after, left in state\: $($left.Name -join ', ')" }
}
function Show-State {
    Get-CimInstance Win32_Service -Filter "Name LIKE 'Sovrel%' OR Name LIKE 'postgresql%'" |
        Format-Table Name, State, StartMode, ExitCode, PathName -AutoSize | Out-String -Width 250 | Write-Host
    Get-ChildItem $State, (Join-Path $Prefix 'releases') -Force -ErrorAction SilentlyContinue | Out-String | Write-Host
    $logs = @(Get-ChildItem (Join-Path $Data 'logs') -Filter '*.log' -ErrorAction SilentlyContinue)
    $logs += @(Get-Item (Join-Path $State 'updates.log'), (Join-Path $env:TEMP 'install-postgresql.log') -ErrorAction SilentlyContinue)
    foreach ($f in $logs) { Write-Host "[$($f.FullName)]"; Get-Content $f.FullName -Tail 40 | Write-Host }
}

$clock = [Diagnostics.Stopwatch]::StartNew()
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { Fail 'run it as Administrator (it is meant for throwaway CI runners)' }
if ((Get-Service Sovrel -ErrorAction SilentlyContinue) -or (Test-Path $Prefix) -or (Test-Path $Data)) {
    Fail 'Sovrel is already installed on this machine; this test only runs on a clean one'
}

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ('sovrel-updatetest-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $work | Out-Null
$web = $null

try {
    Step 'four releases on a local web server'
    $tar = Join-Path $env:SystemRoot 'System32\tar.exe'
    $site = Join-Path $work 'web'
    # A release that starts everything but the server: `serve` fails, the rest is passed on.
    $wrapper = Join-Path $work 'broken.rs'
    @'
use std::process::{Command, exit};
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|a| a == "serve") {
        eprintln!("broken on purpose");
        exit(1);
    }
    let real = std::env::current_exe().unwrap().with_file_name("sovrel.real.exe");
    exit(Command::new(real).args(args).status().unwrap().code().unwrap_or(1));
}
'@ | Set-Content -Encoding ascii $wrapper
    Get-Output { & rustc -C target-feature=+crt-static -o (Join-Path $work 'broken.exe') $wrapper } | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail 'rustc' }

    # The same files under another version, as GitHub serves them: download/<tag>/<file>.
    function Publish-Release([string] $from, [string] $version, [switch] $broken) {
        $zip = @(Get-ChildItem $from -Filter 'sovrel-v*-windows-x64.zip')[0]
        if (-not $zip) { Fail "no sovrel-v*-windows-x64.zip in $from" }
        $x = Join-Path $work 'x'
        New-Item -ItemType Directory $x | Out-Null
        & $tar -xf $zip.FullName -C $x
        $name = "sovrel-$version-windows-x64"
        Rename-Item @(Get-ChildItem $x)[0].FullName $name
        $dir = Join-Path $x $name
        [IO.File]::WriteAllText((Join-Path $dir 'VERSION'), "$version`n")
        if ($broken) {
            Rename-Item (Join-Path $dir 'sovrel.exe') 'sovrel.real.exe'
            Copy-Item (Join-Path $work 'broken.exe') (Join-Path $dir 'sovrel.exe')
        }
        $to = Join-Path $site "download\$version"
        New-Item -ItemType Directory $to | Out-Null
        & $tar -a -c -f (Join-Path $to "$name.zip") -C $x $name
        if ($LASTEXITCODE -ne 0) { Fail "couldn't pack $name" }
        Remove-Item -Recurse -Force $x
        $hash = (Get-FileHash -Algorithm SHA256 (Join-Path $to "$name.zip")).Hash.ToLowerInvariant()
        [IO.File]::WriteAllText((Join-Path $to 'SHA256SUMS'), "$hash  $name.zip`n")
    }
    Publish-Release $Old 'v9.9.1'
    Publish-Release $New 'v9.9.2'
    Publish-Release $New 'v9.9.3' -broken
    Publish-Release $Old 'v9.9.4'
    function Set-Latest([string] $version) {
        $latest = Join-Path $site 'latest'
        if (Test-Path $latest) { Remove-Item -Recurse -Force $latest }
        New-Item -ItemType Directory $latest | Out-Null
        Copy-Item -Recurse (Join-Path $site "download\$version") (Join-Path $latest 'download')
    }
    Set-Latest 'v9.9.2'
    $web = Start-Process -FilePath (Get-Command python).Source -PassThru -WindowStyle Hidden `
        -ArgumentList @('-m', 'http.server', "$WebPort", '--bind', '127.0.0.1', '--directory', "`"$site`"")

    # Sovrel checks these files' hashes; that they are EnterpriseDB's is checked here.
    New-Item -ItemType Directory -Force $Cache | Out-Null
    foreach ($f in $Installers) {
        $path = Join-Path $Cache $f
        if (-not (Test-Path $path)) { Invoke-WebRequest -UseBasicParsing "https://get.enterprisedb.com/postgresql/$f" -OutFile $path }
        $sig = Get-AuthenticodeSignature $path
        if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'EnterpriseDB') { Fail "${f}: signature $($sig.Status)" }
    }
    $env:SOVREL_DOWNLOADS = $Cache
    $env:SOVREL_RELEASES_URL = $Url
    $env:SOVREL_NO_PATH = '1'
    # Caddy needs port 80, which Windows' own HTTP driver may hold on a runner.
    if (Get-NetTCPConnection -State Listen -LocalPort 80 -ErrorAction SilentlyContinue) {
        Get-Output { & net stop http /y } | Out-Null
    }

    Step 'v9.9.1 on an older PostgreSQL 18'
    # As if an earlier release's setup had installed it: that one's postgres password is on file.
    $super = [guid]::NewGuid().ToString('N')
    New-Item -ItemType Directory (Join-Path $Data 'credentials\postgres') | Out-Null
    [IO.File]::WriteAllText((Join-Path $Data 'credentials\postgres\superuser-password'), $super)
    $p = Start-Process -FilePath (Join-Path $Cache $OldPg) -Wait -PassThru -ArgumentList @('--mode', 'unattended',
        '--unattendedmodeui', 'none', '--superpassword', $super, '--enable-components', 'server,commandlinetools',
        '--disable-components', 'pgAdmin,stackbuilder')
    if ($p.ExitCode -ne 0) { Fail "$OldPg (exit $($p.ExitCode))" }
    $env:EVE_CLIENT_ID = 'updatetest'
    $env:EVE_CLIENT_SECRET = [guid]::NewGuid().ToString('N')
    $env:SOVREL_RELEASE_URL = "$Url/download/v9.9.1"
    $out = Get-Output {
        & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repo 'packaging\windows\install.ps1') `
            --yes --https caddy --public-url https://sovrel.example.com
    }
    if ($LASTEXITCODE -ne 0) { Fail "setup (exit $LASTEXITCODE)" }
    if ($out -notmatch 'AGE-SECRET-KEY-PQ-[A-Z0-9]+') { Fail 'setup showed no backup secret key' }
    $keyFile = Join-Path $work 'backup.key'
    [IO.File]::WriteAllText($keyFile, "$($Matches[0])`r`n")
    $PgPort = [int]((Get-Content (Join-Path $Data 'credentials\backup\pgpass') -Raw) -split ':')[1]
    Assert-Current 'v9.9.1'
    if ((Get-PgVersion) -ne '18.6') { Fail "not on PostgreSQL 18.6: $(Get-PgVersion)" }
    if ((Invoke-Sovrel @('components')) -notmatch 'PostgreSQL +18\.6-5 +tested with 18\.7-4 +\(sovrel components update\)') { Fail 'components misses the old PostgreSQL' }

    Step 'the server and its commands speak of Windows'
    # A wrong setup link names where to find the right one, in this install's words.
    $body = Get-Output { & "$env:SystemRoot\System32\curl.exe" -s 'http://127.0.0.1:8080/sso/setup?token=wrong' }
    if ($body -notmatch 'administrator PowerShell') { Fail "the service doesn't know it runs on Windows: $body" }
    $out = Invoke-Sovrel @('admin', 'status')
    if ($out -notmatch 'sovrel admin init' -or $out -match 'sudo|core-api admin') { Fail "admin status doesn't name the Windows command" }
    $had = @(Get-ChildItem (Join-Path $Data 'backups') -Filter '*.dump.age').Count
    Invoke-Sovrel @('backup') | Out-Null
    if (@(Get-ChildItem (Join-Path $Data 'backups') -Filter '*.dump.age').Count -ne $had + 1) { Fail 'sovrel backup wrote no backup' }

    Set-Marker 'before'
    $before = Invoke-Sql 'SELECT count(*) FROM _sqlx_migrations'

    Step 'a release whose start fails rolls back in the same run, data intact'
    Deny-Sovrel 'the broken update succeeded' @('update', 'v9.9.3', '--yes') | Out-Null
    Assert-Current 'v9.9.1'
    Invoke-Sovrel @('status') | Out-Null
    if ((Get-Record 'result') -ne 'rolled back') { Fail "record: $(Get-Record 'result')" }
    if (-not (Test-Marker 'before')) { Fail 'the marker is gone' }
    if (Test-NewTable) { Fail "the broken release's migration is still there" }
    if ((Invoke-Sql 'SELECT count(*) FROM _sqlx_migrations') -ne $before) { Fail 'migrations changed' }
    Assert-NoCopies 'a failed update'
    Invoke-Sovrel @('doctor') | Out-Null

    Step 'a migrating update, which also brings PostgreSQL up to date'
    Invoke-Sovrel @('update', 'v9.9.2', '--check') | Out-Null
    Assert-Current 'v9.9.1'
    Invoke-Sovrel @('update', 'v9.9.2', '--yes') | Out-Null
    Assert-Current 'v9.9.2'
    if (-not (Test-NewTable)) { Fail "the new migration didn't run" }
    if ((Get-Record 'result') -ne 'updated') { Fail "record: $(Get-Record 'result')" }
    if ((Invoke-Sql "SELECT value->'last'->>'to' FROM system_config WHERE key = 'update.last'") -ne 'v9.9.2') { Fail "the IT page's record" }
    if ((Get-PgVersion) -ne '18.7') { Fail "PostgreSQL is still $(Get-PgVersion)" }
    if ((Invoke-Sovrel @('components')) -match 'components update') { Fail 'components still finds something to update' }
    if (-not (Test-Marker 'before')) { Fail 'the PostgreSQL update lost data' }
    Assert-Roles 'the PostgreSQL update'
    Assert-NoCopies 'an update'
    Invoke-Sovrel @('doctor') | Out-Null
    Set-Marker 'after'

    Step 'rollback after a migrating update restores the backup taken before it'
    $out = Get-Output { $null | & $Exe rollback --yes }
    if ($LASTEXITCODE -eq 0) { Fail 'rollback ran without the backup key' }
    if ($out -notmatch '--key-file') { Fail "rollback didn't ask for the key" }
    Invoke-Sovrel @('rollback', '--yes', '--key-file', $keyFile) | Out-Null
    Assert-Current 'v9.9.1'
    if (Test-NewTable) { Fail "the rolled-back migration's table is still there" }
    if (-not (Test-Marker 'before')) { Fail 'data from before the update is gone' }
    if (Test-Marker 'after') { Fail 'data written after the update survived the restore' }
    if ((Get-Record 'result') -ne 'undone') { Fail "record: $(Get-Record 'result')" }
    Deny-Sovrel 'rolled back twice' @('rollback', '--yes', '--key-file', $keyFile) | Out-Null
    Assert-Roles 'a rollback'
    Assert-NoCopies 'a rollback'
    Invoke-Sovrel @('doctor') | Out-Null

    Step 'an update without migrations, and its rollback, lose nothing'
    Invoke-Sovrel @('update', 'v9.9.4', '--yes') | Out-Null
    Assert-Current 'v9.9.4'
    Set-Marker 'kept'
    Invoke-Sovrel @('rollback', '--yes') | Out-Null
    Assert-Current 'v9.9.1'
    if (-not (Test-Marker 'kept')) { Fail 'a rollback without migrations lost data' }

    Step 'restore round trip'
    # The newest backup is the update's; one with the marker in it comes from a restore of it.
    Invoke-Sovrel @('restore') | Out-Null
    $name = @(Get-ChildItem (Join-Path $Data 'backups') -Filter '*.dump.age' | Sort-Object LastWriteTime -Descending)[0].Name
    Invoke-Sovrel @('restore', $name, '--yes', '--key-file', $keyFile) | Out-Null
    if (Test-Marker 'kept') { Fail 'the restore kept data written after the backup' }
    if (-not (Test-Marker 'before')) { Fail 'the restore lost data in the backup' }
    # The database as it was just before: backed up by that restore.
    $name = @(Get-ChildItem (Join-Path $Data 'backups') -Filter '*.dump.age' | Sort-Object LastWriteTime -Descending)[0].Name
    Invoke-Sovrel @('restore', $name, '--yes', '--key-file', $keyFile) | Out-Null
    if (-not (Test-Marker 'kept')) { Fail 'the second restore lost data in the backup' }
    Assert-Roles 'a restore'
    Assert-NoCopies 'a restore'
    # The service reads and prunes backups made by hand, so it needs their permissions.
    if ((icacls (Join-Path $Data "backups\$name") | Out-String) -notmatch 'SovrelBackup') { Fail "the backup service can't manage $name" }

    # Twice. The second time Caddy hangs, as one did in CI: it is frozen here, so it can't
    # answer the request to stop.
    Add-Type -Namespace Sovrel -Name Freeze -MemberDefinition '[DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr process);'
    $components = Join-Path $Prefix 'components'
    foreach ($hangs in $false, $true) {
        Step "an older Caddy is updated$(if ($hangs) { ', though it hangs' })"
        Stop-Service SovrelCaddy
        $caddy = @(Get-ChildItem $components -Filter 'caddy-*')[0]
        Rename-Item $caddy.FullName 'caddy-2.10.0'
        $svc = Get-CimInstance Win32_Service -Filter "Name='SovrelCaddy'"
        $changed = Invoke-CimMethod $svc Change -Arguments @{ PathName = $svc.PathName.Replace($caddy.Name, 'caddy-2.10.0') }
        if ($changed.ReturnValue -ne 0) { Fail "couldn't point SovrelCaddy at the old version ($($changed.ReturnValue))" }
        Start-Service SovrelCaddy
        $config = Join-Path $Data 'caddy\Caddyfile'
        Add-Content $config '# kept by an update'
        if ($hangs) {
            $id = (Get-CimInstance Win32_Service -Filter "Name='SovrelCaddy'").ProcessId
            if ([Sovrel.Freeze]::NtSuspendProcess((Get-Process -Id $id).Handle) -ne 0) { Fail "couldn't freeze Caddy" }
        }
        $said = Invoke-Sovrel @('components', 'update', '--yes')
        if ($hangs -and $said -notmatch "didn't stop in time, so it was ended") { Fail "the frozen Caddy wasn't ended" }
        if ("$((Get-ChildItem $components).Name)" -ne $caddy.Name) { Fail "components: $((Get-ChildItem $components).Name)" }
        $svc = Get-CimInstance Win32_Service -Filter "Name='SovrelCaddy'"
        if ($svc.State -ne 'Running' -or $svc.PathName -notmatch [regex]::Escape($caddy.Name)) { Fail "SovrelCaddy: $($svc.State), $($svc.PathName)" }
        if ((Get-Content $config -Raw) -notmatch 'kept by an update') { Fail 'the update rewrote the Caddyfile' }
        Invoke-Sovrel @('doctor') | Out-Null
    }

    Step 'automatic updates wait for their window, then update'
    $now = [DateTime]::UtcNow
    # Two hours, so the test can't cross out of it.
    $here = '{0:d2}:00-{1:d2}:00' -f $now.Hour, (($now.Hour + 2) % 24)
    $away = '{0:d2}:00-{0:d2}:30' -f (($now.Hour + 12) % 24)
    Invoke-Sovrel @('update', 'policy', 'patch', '--window', $away) | Out-Null
    Get-Output { & schtasks /Query /TN '\Sovrel\Update' /V /FO LIST } | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail 'no scheduled task' }
    if ((Invoke-Sovrel @('update', 'auto')) -notmatch 'Outside the update window') { Fail 'the window' }
    Assert-Current 'v9.9.1'
    Invoke-Sovrel @('update', 'policy', 'patch', '--window', $here) | Out-Null
    # v9.9.4 was rolled back by hand above, so it is left alone when it is the newest.
    Set-Latest 'v9.9.4'
    if ((Invoke-Sovrel @('update', 'auto')) -notmatch 'rolled back by hand') { Fail "auto doesn't say why it skips v9.9.4" }
    Assert-Current 'v9.9.1'
    Set-Latest 'v9.9.2'
    # What the IT page's switch writes (crates/core-api/src/installer_update.rs).
    Invoke-Sql "UPDATE system_config SET value = value || jsonb_build_object('paused', true) WHERE key = 'update.last'" | Out-Null
    if ((Invoke-Sovrel @('update', 'auto')) -notmatch "turned off on Sovrel's IT page") { Fail 'update auto ignored the switch' }
    Assert-Current 'v9.9.1'
    # Setting the policy on the server turns them on again.
    Invoke-Sovrel @('update', 'policy', 'patch', '--window', $here) | Out-Null
    if ((Invoke-Sql "SELECT value->>'paused' FROM system_config WHERE key = 'update.last'") -ne 'false') { Fail 'update policy left the switch off' }
    # The task itself, as SYSTEM. Machine-wide, so that it finds the test server.
    [Environment]::SetEnvironmentVariable('SOVREL_RELEASES_URL', $Url, 'Machine')
    Get-Output { & schtasks /Run /TN '\Sovrel\Update' } | Out-Null
    Wait-For 'the scheduled update' 300 { (Get-Record 'to') -eq 'v9.9.2' -and (Get-Record 'by') -eq 'auto' }
    Wait-For 'the task to end' 60 { (Get-ScheduledTask -TaskPath '\Sovrel\' -TaskName Update).State -eq 'Ready' }
    if ((Get-Record 'result') -ne 'updated') { Fail "record: $(Get-Record 'result')" }
    Assert-Current 'v9.9.2'
    if ((Invoke-Sovrel @('logs', '--update')) -notmatch 'v9\.9\.2 and healthy') { Fail "the scheduled run's log" }
    Invoke-Sovrel @('update', 'policy', 'off') | Out-Null
    Get-Output { & schtasks /Query /TN '\Sovrel\Update' } | Out-Null
    if ($LASTEXITCODE -eq 0) { Fail 'the scheduled task is still there' }

    Step 'an upgrade to PostgreSQL 19 that is killed can be undone'
    Set-Marker 'pg'
    Invoke-Sovrel @('upgrade', 'postgres', '--check') | Out-Null
    $log = Join-Path $work 'upgrade.log'
    $run = Start-Process -FilePath $Exe -ArgumentList 'upgrade postgres 19 --yes' -PassThru -WindowStyle Hidden -RedirectStandardOutput $log
    $installer = { Get-Process 'postgresql-19*' -ErrorAction SilentlyContinue }
    Wait-For "PostgreSQL 19's installer" 120 { & $installer }
    for ($i = 0; (& $installer) -and $i -lt 3000; $i++) { Start-Sleep -Milliseconds 100 }
    Stop-Process -Id $run.Id -Force
    Get-Content $log | Write-Host
    if ((Deny-Sovrel 'an update ran during an unfinished move' @('update', '--check')) -notmatch '--resume') { Fail 'no hint about the unfinished move' }
    Invoke-Sovrel @('upgrade', 'postgres', '--abort') | Out-Null
    if ((Get-PgVersion) -ne '18.7') { Fail "not back on 18.7: $(Get-PgVersion)" }
    if (-not (Test-Marker 'pg')) { Fail 'the undone upgrade lost data' }
    if (Get-Service 'postgresql-x64-19' -ErrorAction SilentlyContinue) { Fail 'PostgreSQL 19 is still there' }
    Assert-NoCopies 'an undone upgrade'
    Invoke-Sovrel @('doctor') | Out-Null

    Step 'PostgreSQL 18 to 19 and back, nothing lost'
    Invoke-Sovrel @('upgrade', 'postgres', '19', '--yes') | Out-Null
    if ((Get-PgVersion) -notmatch '^19\.') { Fail "not on PostgreSQL 19: $(Get-PgVersion)" }
    if (-not (Test-Marker 'pg')) { Fail 'the upgrade lost data' }
    Assert-Roles 'the upgrade'
    if ((Invoke-Sovrel @('status')) -notmatch 'PostgreSQL 18 kept') { Fail "status doesn't show the kept server" }
    $old18 = Get-CimInstance Win32_Service -Filter "Name='postgresql-x64-18'"
    if ($old18.State -ne 'Stopped' -or $old18.StartMode -ne 'Manual') { Fail "PostgreSQL 18: $($old18.State), $($old18.StartMode)" }
    Invoke-Sovrel @('doctor') | Out-Null
    Deny-Sovrel 'upgraded again with 18 still kept' @('upgrade', 'postgres', '19', '--yes') | Out-Null
    Set-Marker 'on19'
    Invoke-Sovrel @('upgrade', 'postgres', '--rollback', '--yes') | Out-Null
    if ((Get-PgVersion) -ne '18.7') { Fail "not back on PostgreSQL 18: $(Get-PgVersion)" }
    if (-not (Test-Marker 'on19')) { Fail 'the rollback lost data written on 19' }
    if (-not (Test-Marker 'pg')) { Fail 'the rollback lost older data' }
    if ((Invoke-Sql "SELECT count(*) FROM pg_database WHERE datname LIKE 'sovrel\_%'") -ne '0') { Fail 'a replaced copy is left' }
    Assert-Roles 'the rollback'
    Invoke-Sovrel @('upgrade', 'postgres', '--forget-old', '--yes') | Out-Null
    if ((Get-Service 'postgresql-x64-19' -ErrorAction SilentlyContinue) -or (Test-Path "$env:ProgramFiles\PostgreSQL\19")) { Fail 'PostgreSQL 19 is still there' }
    Assert-NoCopies 'forgetting the old version'

    Step 'old releases are removed, and the rest is in order'
    # The backup service, on its own, with PostgreSQL's programs where they are now.
    Get-ChildItem (Join-Path $Data 'backups') -Filter '*.dump.age' | Remove-Item
    Restart-Service SovrelBackup
    Wait-For "the backup service's own backup" 120 { Get-ChildItem (Join-Path $Data 'backups') -Filter 'sovrel-*.dump.age' }
    $releases = "$((Get-ChildItem (Join-Path $Prefix 'releases') -Force).Name)"
    if ($releases -ne 'v9.9.1 v9.9.2') { Fail "releases left: $releases" }
    Invoke-Sovrel @('doctor') | Out-Null
    $json = Invoke-Sovrel @('status', '--json') | ConvertFrom-Json
    if (-not $json) { Fail 'status --json' }
    if ((Invoke-Sovrel @('logs', '-n', '5')).Trim().Length -eq 0) { Fail 'sovrel logs shows nothing' }
    Write-Host "`nAll Windows update checks passed in $([int]$clock.Elapsed.TotalSeconds)s."
} catch {
    # Said here, before the clean-up, so nothing there can hide it.
    Write-Host "`n$_`n$($_.ScriptStackTrace)"
    Show-State
    throw
} finally {
    if ($web -and -not $web.HasExited) { Stop-Process -Id $web.Id -Force -ErrorAction SilentlyContinue }
    [Environment]::SetEnvironmentVariable('SOVREL_RELEASES_URL', $null, 'Machine')
}
