# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# `sovrel setup` on Windows (docs/design/bare-metal.md, slice 13), for real: install.ps1 unpacks
# the release and hands over to setup, which installs PostgreSQL 18 with EnterpriseDB's
# installer, Caddy or cloudflared, the settings, the secrets and the services. Then:
#
#   - the dry run before it changed nothing;
#   - `sovrel doctor` passes, the first backup is there, PostgreSQL listens on 127.0.0.1 only;
#   - no password is in the settings files or in what setup printed;
#   - sovrel_app can neither be the owner nor create a table;
#   - the edge works: Caddy answers on port 80, or cloudflared runs with its token;
#   - a second run repairs (a changed database password, loose permissions, a stopped service),
#     asks nothing and leaves every secret as it was;
#   - `sovrel service remove` takes the services and firewall rules away and keeps the data, and
#     setup then brings the same install back.
#
#   powershell -File scripts/test-windows-setup.ps1 -Dist <folder> -Https caddy|tunnel [-Cache <folder>]
#
# The folder holds sovrel-<version>-windows-x64.zip. PostgreSQL's installer is kept in -Cache.
# For CI's throwaway Windows runners: it needs Administrator, installs PostgreSQL and services,
# and refuses to run where Sovrel is already installed. No real tunnel is made: the connector
# gets a made-up token and a dead address to connect to.

param(
    [Parameter(Mandatory = $true)][string] $Dist,
    [Parameter(Mandatory = $true)][ValidateSet('caddy', 'tunnel')][string] $Https,
    [string] $Cache = (Join-Path ([IO.Path]::GetTempPath()) 'sovrel-test-cache')
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$WebPort = 8768
$Data = Join-Path $env:ProgramData 'Sovrel'
$Prefix = Join-Path $env:ProgramFiles 'Sovrel'
$Creds = Join-Path $Data 'credentials'
$EveSecret = 'setuptest-eve-secret'
$Installer = 'postgresql-18.7-4-windows-x64.exe'
$Names = @('Sovrel', 'SovrelBackup') + $(if ($Https -eq 'caddy') { 'SovrelCaddy' } else { 'SovrelTunnel' })

function Step([string] $m) { Write-Host "`n=== $m" }
function Fail([string] $m) { throw "FAIL: $m" }
# Runs a program, shows its output and returns it; the exit code is in $LASTEXITCODE.
function Get-Output([scriptblock] $run) {
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { $text = & $run 2>&1 | ForEach-Object { "$_" } | Out-String } finally { $ErrorActionPreference = $eap }
    Write-Host $text
    return $text
}
function Invoke-Setup([string] $what, [string[]] $more) {
    $out = Get-Output { & $exe setup --yes @more }
    if ($LASTEXITCODE -ne 0) { Fail "$what (exit $LASTEXITCODE)" }
    return $out
}
function Invoke-Sql([string] $role, [string] $password, [string] $db, [string] $sql) {
    $env:PGPASSWORD = $password
    try { return (Get-Output { & $psql -X -w -t -A -v ON_ERROR_STOP=1 -h 127.0.0.1 -p $pgPort -U $role -d $db -c $sql }).Trim() }
    finally { $env:PGPASSWORD = $savedPassword }
}
function Wait-For([string] $what, [int] $seconds, [scriptblock] $test) {
    for ($i = 0; $i -lt $seconds; $i++) {
        if (& $test) { return }
        Start-Sleep -Seconds 1
    }
    Fail "$what (waited ${seconds}s)"
}
# What listens on ports 80 and 443, which Caddy needs: "<port> <process> <services>".
function Get-WebListener {
    Get-NetTCPConnection -State Listen -LocalPort 80, 443 -ErrorAction SilentlyContinue |
        Sort-Object LocalPort, OwningProcess -Unique | ForEach-Object {
            $id = $_.OwningProcess
            $services = (Get-CimInstance Win32_Service -Filter "ProcessId=$id" | ForEach-Object Name) -join ','
            "$($_.LocalPort) $((Get-Process -Id $id -ErrorAction SilentlyContinue).ProcessName) ($id) $services"
        }
}
function Get-Secrets {
    Get-ChildItem $Creds -Recurse -File | Sort-Object FullName |
        ForEach-Object { "$($_.FullName) $((Get-FileHash -Algorithm SHA256 $_.FullName).Hash)" }
}
function Show-State {
    Get-CimInstance Win32_Service -Filter "Name LIKE 'Sovrel%' OR Name LIKE 'postgresql%'" |
        Format-Table Name, State, StartMode, ExitCode, StartName -AutoSize | Out-String | Write-Host
    $logs = @(Get-ChildItem (Join-Path $Data 'logs'), (Join-Path $Data 'tunnel') -Filter '*.log' -ErrorAction SilentlyContinue)
    $logs += @(Get-Item (Join-Path $Data 'caddy\data\caddy.log'), (Join-Path $env:TEMP 'install-postgresql.log'), (Join-Path $env:TEMP 'installbuilder_installer.log') -ErrorAction SilentlyContinue)
    foreach ($f in $logs) { Write-Host "[$($f.FullName)]"; Get-Content $f.FullName -Tail 40 | Write-Host }
    Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = 'Service Control Manager'; StartTime = (Get-Date).AddMinutes(-15) } -ErrorAction SilentlyContinue |
        Where-Object { $_.Level -le 3 } | Select-Object -First 15 | ForEach-Object { Write-Host "$($_.TimeCreated) $($_.Message)" }
}

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { Fail 'run it as Administrator (it is meant for throwaway CI runners)' }
if ((Get-Service Sovrel -ErrorAction SilentlyContinue) -or (Test-Path $Prefix) -or (Test-Path $Data)) {
    Fail 'Sovrel is already installed on this machine; this test only runs on a clean one'
}

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$zip = Get-ChildItem -Path $Dist -Filter 'sovrel-v*-windows-x64.zip' | Select-Object -First 1
if (-not $zip) { Fail "no sovrel-v*-windows-x64.zip in $Dist" }
$work = Join-Path ([IO.Path]::GetTempPath()) ('sovrel-setuptest-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $work | Out-Null
$web = $null
# GitHub's runners set this for every process; setup must not mind it.
$savedPassword = $env:PGPASSWORD

try {
    Step 'a local copy of the release'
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
    # The installer from the cache, or downloaded here so the next run has it. Setup checks its
    # hash either way; that it is EnterpriseDB's is checked here.
    New-Item -ItemType Directory -Force $Cache | Out-Null
    $cached = Join-Path $Cache $Installer
    if (-not (Test-Path $cached)) {
        Invoke-WebRequest -UseBasicParsing "https://get.enterprisedb.com/postgresql/$Installer" -OutFile $cached
    }
    $sig = Get-AuthenticodeSignature $cached
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'EnterpriseDB') {
        Fail "${Installer}: signature $($sig.Status), $($sig.SignerCertificate.Subject)"
    }
    Write-Host "${Installer}: signed by $($sig.SignerCertificate.Subject)"
    $env:SOVREL_DOWNLOADS = $Cache

    $env:EVE_CLIENT_ID = 'setuptest'
    $env:EVE_CLIENT_SECRET = $EveSecret
    $env:PUBLIC_URL = 'https://sovrel.example.com'
    $install = Join-Path $site 'install.ps1'
    $exe = Join-Path $Prefix 'current\sovrel.exe'

    Step 'a dry run changes nothing'
    Get-Output { & powershell -NoProfile -ExecutionPolicy Bypass -File $install -NoSetup } | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail "install.ps1 -NoSetup (exit $LASTEXITCODE)" }
    if ($Https -eq 'caddy') {
        # GitHub's Windows Server 2022 image has something on port 80, and setup rightly refuses
        # then. That is checked where it happens, and the ports are freed for the rest.
        $held = @(Get-WebListener)
        if ($held) {
            $held | ForEach-Object { Write-Host "in use: port $_" }
            if ((Get-Output { & $exe setup --dry-run --https caddy }) -notmatch 'port (80|443) is taken') {
                Fail 'setup did not refuse a port in use'
            }
            # IIS, and otherwise whatever else listens through Windows' own HTTP driver.
            Get-Service W3SVC -ErrorAction SilentlyContinue | Stop-Service -Force
            Start-Sleep -Seconds 2
            if (Get-WebListener) { Get-Output { & net stop http /y } | Out-Null; Start-Sleep -Seconds 2 }
            $held = @(Get-WebListener)
            if ($held) { Fail "this machine still uses port $($held -join '; ')" }
        }
    }
    $out = Get-Output { & $exe setup --dry-run --https $Https }
    if ($LASTEXITCODE -ne 0) { Fail "the dry run (exit $LASTEXITCODE)" }
    if ($out -notmatch 'nothing was changed') { Fail 'the dry run did not say so' }
    if ((Test-Path $Data) -or (Get-Service 'Sovrel*') -or (Get-Service 'postgresql-x64-18' -ErrorAction SilentlyContinue)) {
        Fail 'the dry run changed something'
    }

    # Over SSH, Windows says the domain is WORKGROUP, and EnterpriseDB's installer stops at that.
    if ($Https -eq 'caddy') { $env:USERDOMAIN = 'WORKGROUP' }

    Step "install.ps1 hands over to setup ($Https)"
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $out = Get-Output {
        & powershell -NoProfile -ExecutionPolicy Bypass -File $install --yes --https $Https --backup-hour 5
    }
    if ($LASTEXITCODE -ne 0) { Fail "setup (exit $LASTEXITCODE)" }
    Write-Host "setup took $([int]$clock.Elapsed.TotalSeconds)s"
    if ($out -notmatch 'https://sovrel\.example\.com/sso/setup\?token=\w{43}') { Fail 'no setup link' }
    if ($out -notmatch 'AGE-SECRET-KEY-PQ-1') { Fail 'the backup secret key was not shown' }

    Step 'what it left'
    $reg = Get-ItemProperty 'HKLM:\SOFTWARE\PostgreSQL\Installations\postgresql-x64-18'
    $psql = Join-Path $reg.'Base Directory' 'bin\psql.exe'
    $url = (Get-Content (Join-Path $Creds 'sovrel\database-url') -Raw).Trim()
    if ($url -notmatch '^postgres://sovrel_app:([A-Za-z0-9]{32})@127\.0\.0\.1:(\d+)/sovrel$') { Fail 'the database address' }
    $appPass = $Matches[1]; $pgPort = [int]$Matches[2]
    $line = (Get-Content (Join-Path $Creds 'backup\pgpass') -Raw).Trim()
    if ($line -notmatch "^127\.0\.0\.1:${pgPort}:\*:sovrel_owner:([A-Za-z0-9]{32})$") { Fail 'the pgpass line' }
    $ownerPass = $Matches[1]
    $superPass = (Get-Content (Join-Path $Creds 'postgres\superuser-password') -Raw).Trim()
    if (@($appPass, $ownerPass, $superPass | Sort-Object -Unique).Count -ne 3) { Fail 'two roles share a password' }
    $vault = (Get-Content (Join-Path $Creds 'sovrel\vault-master-keys') -Raw).Trim()
    if (-not $out.Contains($vault)) { Fail 'the vault key shown is not the one in use' }
    $settings = (Get-Content (Join-Path $Data 'sovrel.env') -Raw) + (Get-Content (Join-Path $Data 'backup.env') -Raw)
    foreach ($secret in $appPass, $ownerPass, $superPass, $EveSecret) {
        if ($out.Contains($secret)) { Fail 'setup printed a password' }
        if ($settings.Contains($secret)) { Fail 'a password is in a settings file' }
    }
    if ($settings.Contains($vault)) { Fail 'the vault key is in a settings file' }
    if ($settings -notmatch '(?m)^BACKUP_HOUR=5\r?$') { Fail 'the backup hour' }
    if (Get-ChildItem (Join-Path $Data 'downloads')) { Fail 'files were left in downloads\' }
    foreach ($n in $Names) {
        $s = Get-CimInstance Win32_Service -Filter "Name='$n'"
        if (-not $s) { Fail "no $n service" }
        if ($s.StartMode -ne 'Auto' -or $s.StartName -notmatch 'LocalService') { Fail "$n`: $($s.StartMode), $($s.StartName)" }
        Write-Host "$n`: $($s.State), $($s.PathName)"
    }
    if (-not (Get-ChildItem (Join-Path $Data 'backups') -Filter 'sovrel-*.dump.age')) { Fail 'no first backup' }
    $listening = @(Get-NetTCPConnection -State Listen -LocalPort $pgPort | ForEach-Object LocalAddress | Sort-Object -Unique)
    if ("$listening" -ne '127.0.0.1') { Fail "PostgreSQL listens on $listening" }

    Step 'the database roles'
    if ((Invoke-Sql 'sovrel_app' $appPass 'sovrel' 'SELECT current_user') -ne 'sovrel_app') { Fail 'sovrel_app cannot sign in' }
    Invoke-Sql 'sovrel_app' $appPass 'sovrel' 'CREATE TABLE setuptest (x int)' | Out-Null
    if ($LASTEXITCODE -eq 0) { Fail 'sovrel_app can create a table' }
    Invoke-Sql 'sovrel_app' $appPass 'sovrel' 'SET ROLE sovrel_owner' | Out-Null
    if ($LASTEXITCODE -eq 0) { Fail 'sovrel_app can become the owner' }
    Invoke-Sql 'sovrel_owner' $appPass 'sovrel' 'SELECT 1' | Out-Null
    if ($LASTEXITCODE -eq 0) { Fail "the app's password opens the owner's role" }

    Step 'an account command reaches the database'
    # Nobody has signed in yet, so it can only say so; it says that after asking the database.
    if ((Get-Output { & $exe superadmin grant 'Nobody Here' }) -notmatch 'No account has the main character') {
        Fail 'sovrel superadmin did not reach the database'
    }

    if ($Https -eq 'caddy') {
        Step 'Caddy answers, and the firewall lets it'
        # No certificate can be had for this name here, so only the redirect is checked.
        $curl = Join-Path $env:SystemRoot 'System32\curl.exe'
        Wait-For 'Caddy on port 80' 30 {
            (Get-Output { & $curl -sS -o NUL -w '%{http_code} %{redirect_url}' -H 'Host: sovrel.example.com' http://127.0.0.1/ }) -match '^308 https://sovrel\.example\.com/'
        }
        foreach ($rule in 'Sovrel Caddy (TCP)', 'Sovrel Caddy (UDP)') {
            if (-not (Get-NetFirewallRule -DisplayName $rule -ErrorAction SilentlyContinue)) { Fail "no firewall rule $rule" }
        }
        if (Get-NetTCPConnection -State Listen -LocalPort 2019 -ErrorAction SilentlyContinue) { Fail "Caddy's admin port is open" }
    } else {
        Step 'cloudflared runs with its token'
        # Setup only registered it: there was no token. This one is made up, and the address it
        # would connect to is dead.
        if ((Get-Service SovrelTunnel).Status -ne 'Stopped') { Fail 'the connector runs without a token' }
        New-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\SovrelTunnel' -Name Environment `
            -PropertyType MultiString -Value @('TUNNEL_EDGE=127.0.0.1:9') -Force | Out-Null
        $id = [guid]::NewGuid().ToString()
        $json = '{"a":"' + ('0' * 32) + '","t":"' + $id + '","s":"' + [Convert]::ToBase64String([byte[]](1..32)) + '"}'
        $token = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($json))
        $second = Invoke-Setup 'setup with a connector token' @('--tunnel-token', $token)
        if ($second.Contains($token)) { Fail 'setup printed the connector token' }
        Wait-For "cloudflared's metrics" 20 {
            try { (Invoke-WebRequest -UseBasicParsing http://127.0.0.1:20241/metrics).StatusCode -eq 200 } catch { $false }
        }
        if (-not (Test-Path (Join-Path $Data 'tunnel\cloudflared.log'))) { Fail 'no cloudflared log' }
        # The rest of the test is about setup, not about a connector with nowhere to go.
        Stop-Service SovrelTunnel
        Remove-Item (Join-Path $Creds 'tunnel\tunnel-token')
    }

    Step 'a second run repairs, asks nothing and keeps the secrets'
    $before = Get-Secrets
    Invoke-Sql 'postgres' $superPass 'postgres' "ALTER ROLE sovrel_app PASSWORD 'wrong'" | Out-Null
    icacls (Join-Path $Creds 'sovrel') /grant '*S-1-5-32-545:(OI)(CI)R' | Out-Null
    Stop-Service SovrelBackup
    Get-Output { & $exe doctor } | Out-Null
    if ($LASTEXITCODE -eq 0) { Fail 'the doctor missed the damage' }
    Remove-Item Env:\EVE_CLIENT_ID, Env:\EVE_CLIENT_SECRET, Env:\PUBLIC_URL
    $again = Invoke-Setup 'the second run' @()
    if ($again -notmatch 'Plan: repair') { Fail 'the second run was not a repair' }
    if ($again -match 'AGE-SECRET-KEY' -or $again.Contains($vault)) { Fail 'a repair showed the keys again' }
    if (Compare-Object $before (Get-Secrets)) { Fail 'a repair changed a secret' }
    Get-Output { & $exe doctor } | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail 'the doctor after the repair' }
    if ((Get-Content (Join-Path $Data 'backup.env') -Raw) -notmatch '(?m)^BACKUP_HOUR=5\r?$') { Fail 'the repair reset the backup hour' }

    Step 'removed, the data stays, and setup brings it back'
    Get-Output { & $exe service remove } | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail "service remove (exit $LASTEXITCODE)" }
    Wait-For 'the services to go' 30 { -not (Get-Service 'Sovrel*') }
    if (Get-NetFirewallRule -DisplayName 'Sovrel*' -ErrorAction SilentlyContinue) { Fail 'a firewall rule is left' }
    if (Compare-Object $before (Get-Secrets)) { Fail 'remove touched the secrets' }
    if (-not (Get-ChildItem (Join-Path $Data 'backups') -Filter 'sovrel-*.dump.age')) { Fail 'remove deleted the backups' }
    Invoke-Setup 'setup after the removal' @() | Out-Null
    if (Compare-Object $before (Get-Secrets)) { Fail 'setup after the removal changed a secret' }

    Step 'one changed setting takes the rest along'
    $envFile = Join-Path $Data 'sovrel.env'
    if ($Https -eq 'caddy') {
        $moved = Invoke-Setup 'a new address' @('--public-url', 'https://moved.example.com')
        if ($moved -notmatch 'https://moved\.example\.com/sso/callback') { Fail 'it did not say to change the EVE callback' }
        Wait-For 'Caddy at the new address' 30 {
            (Get-Output { & $curl -sS -o NUL -w '%{http_code} %{redirect_url}' -H 'Host: moved.example.com' http://127.0.0.1/ }) -match '^308 https://moved\.example\.com/'
        }
    }
    # As after the superadmin's sign-in: the setup link is used, so setup leaves it out.
    Invoke-Sql 'sovrel_app' $appPass 'sovrel' "INSERT INTO system_config (key, value) VALUES ('setup.link_spent', '{}')" | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail 'could not mark the setup link as used' }
    $changed = Invoke-Setup 'another way in, on another port' @('--https', 'proxy', '--port', '8090')
    if ($changed -match '/sso/setup\?token=') { Fail 'a used setup link was shown again' }
    if ((Invoke-WebRequest -UseBasicParsing http://127.0.0.1:8090/api/v1/health).StatusCode -ne 200) { Fail 'not on the new port' }
    if (Get-Service SovrelCaddy, SovrelTunnel -ErrorAction SilentlyContinue) { Fail 'the old way in still has its service' }
    if (Get-NetFirewallRule -DisplayName 'Sovrel*' -ErrorAction SilentlyContinue) { Fail 'the firewall still lets Caddy in' }
    if ((Get-Content $envFile -Raw) -match '(?m)^TUNNEL_') { Fail "the tunnel's settings are still there" }
    if ($Https -eq 'tunnel') {
        Invoke-Setup 'back to the tunnel' @('--https', 'tunnel') | Out-Null
        if (-not (Get-Service SovrelTunnel -ErrorAction SilentlyContinue)) { Fail 'no tunnel connector' }
        if ((Get-Content $envFile -Raw) -notmatch '(?m)^TUNNEL_METRICS_URL=') { Fail "the tunnel's settings are missing" }
    }
    if (Compare-Object $before (Get-Secrets)) { Fail 'a changed setting changed a secret' }
    Write-Host "`nAll Windows setup checks passed ($Https)."
} catch {
    # Said here, before the clean-up, so nothing there can hide it.
    Write-Host "`n$_`n$($_.ScriptStackTrace)"
    Show-State
    throw
} finally {
    if ($web -and -not $web.HasExited) { Stop-Process -Id $web.Id -Force -ErrorAction SilentlyContinue }
}
