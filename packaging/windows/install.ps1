# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Installs Sovrel on Windows without Docker (docs/design/bare-metal.md). Published with each
# release, so in an administrator PowerShell the one line is:
#
#   irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 | iex
#
# It checks this machine, downloads the release for it, checks SHA256SUMS (and its Sigstore
# signature when cosign is installed), checks the zip against it, unpacks it into
# C:\Program Files\Sovrel\releases\<version>, points C:\Program Files\Sovrel\current at it and
# puts that folder on the system PATH. Then it hands over to `sovrel setup` when the release has
# it on Windows.
#
# It never replaces an install: once ...\Sovrel\current exists, updates are `sovrel update`'s job.
#
# Options, when run as a file (or the variable in brackets, which also works with `| iex`):
#   -Version vX.Y.Z    a given release instead of the latest   (SOVREL_VERSION)
#   -DryRun            check and download, change nothing      (SOVREL_DRY_RUN=1)
#   -NoSetup           stop after unpacking
#   anything else      goes to `sovrel setup`
# SOVREL_REQUIRE_SIGNATURE=1 refuses to go on without cosign. SOVREL_RELEASE_URL replaces the
# download address (a test server); the signature can't match there, so it's for tests only.
# For tests too: SOVREL_PREFIX installs somewhere else, SOVREL_NO_PATH=1 leaves PATH alone.

# All of it runs in its own scope, so under `| iex` nothing it sets stays in the user's session.
& {
param(
    [string] $Version = $env:SOVREL_VERSION,
    [switch] $DryRun,
    [switch] $NoSetup,
    [Parameter(ValueFromRemainingArguments = $true)][string[]] $SetupArgs
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Repo = 'Thrainkrilleve/Sovrel'
$Prefix = if ($env:SOVREL_PREFIX) { $env:SOVREL_PREFIX } else { Join-Path $env:ProgramFiles 'Sovrel' }
$Identity = '^https://github\.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$'
$Issuer = 'https://token.actions.githubusercontent.com'
# The oldest builds Sovrel can run on: Windows 10 22H2 and Windows Server 2022. Only Windows
# Server 2022 and 2025 are tested; setup warns on anything else (docs: Requirements).
$MinBuild = 19045

function Say([string] $m) { Write-Host "sovrel-install: $m" }
function Fail([string] $m) {
    Write-Host "sovrel-install: $m" -ForegroundColor Red
    # Under `| iex` a plain exit would close the administrator's window.
    throw "sovrel-install: $m"
}

if ($env:SOVREL_DRY_RUN -eq '1') { $DryRun = $true }
if (-not $SetupArgs) { $SetupArgs = @() }
if ($Version -eq 'latest') { $Version = '' }
if ($Version -and $Version -match '^[0-9]') { $Version = "v$Version" }
if ($Version -and $Version -notmatch '^v[0-9][A-Za-z0-9.+-]*$') { Fail '-Version must look like v0.7.0' }

# --- This machine ---------------------------------------------------------------------------

if ([Environment]::OSVersion.Platform -ne 'Win32NT') {
    Fail 'this installer is for Windows. On Linux use install.sh; elsewhere, Docker (docs: Installation).'
}
$arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
if ($arch -ne 'AMD64') { Fail "no Windows release for $arch; x64 is built. Docker may still work (docs: Installation)." }
if (-not [Environment]::Is64BitProcess) { Fail 'run it from 64-bit PowerShell.' }
$build = [Environment]::OSVersion.Version.Build
if ($build -lt $MinBuild) {
    Fail "Windows build $build is too old; the release needs Windows Server 2022 or 2025 (Windows 11 and Windows 10 22H2 may work, but are not tested)."
}
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
# A test install into its own folder that leaves PATH alone needs no administrator.
$scratch = $env:SOVREL_PREFIX -and $env:SOVREL_NO_PATH -eq '1'
if (-not $DryRun -and -not $admin -and -not $scratch) {
    Fail 'run it in an administrator PowerShell (or -DryRun to only check).'
}
# Windows PowerShell 5.1 may not offer TLS 1.2 by default.
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

# Native programs are judged by their exit code: Windows PowerShell 5.1 turns their stderr into
# errors when it is redirected.
function Invoke-Quiet([scriptblock] $run) {
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { & $run *> $null } finally { $ErrorActionPreference = $eap }
    return $LASTEXITCODE
}

function Get-File([string] $url, [string] $path) {
    try { Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $path } catch { return $false }
    return $true
}

# --- Download and check ---------------------------------------------------------------------

if ($env:SOVREL_RELEASE_URL) {
    $base = $env:SOVREL_RELEASE_URL.TrimEnd('/')
    Say "downloading from $base (SOVREL_RELEASE_URL: a test server, not GitHub)"
} elseif ($Version) {
    $base = "https://github.com/$Repo/releases/download/$Version"
} else {
    $base = "https://github.com/$Repo/releases/latest/download"
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ('sovrel-install-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $tmp | Out-Null
try {
    if (-not (Get-File "$base/SHA256SUMS" "$tmp\SHA256SUMS")) { Fail "couldn't download SHA256SUMS from $base" }
    $line = Get-Content "$tmp\SHA256SUMS" | Where-Object { $_ -cmatch '^[0-9a-f]{64}  sovrel-v[0-9][A-Za-z0-9.+-]*-windows-x64\.zip$' } |
        Select-Object -First 1
    if (-not $line) { Fail 'this release has no windows-x64 zip in SHA256SUMS' }
    $want = $line.Substring(0, 64)
    $file = $line.Substring(66)
    $stem = $file.Substring(0, $file.Length - 4)
    $rel = $stem.Substring(7, $stem.Length - 7 - '-windows-x64'.Length)
    if ($Version -and $rel -ne $Version) { Fail "asked for $Version, but SHA256SUMS is for $rel" }

    $cosign = Get-Command cosign -ErrorAction SilentlyContinue
    if ($cosign) {
        if (-not (Get-File "$base/SHA256SUMS.sigstore.json" "$tmp\SHA256SUMS.sigstore.json")) {
            Fail "couldn't download the signature (SHA256SUMS.sigstore.json)"
        }
        $rc = Invoke-Quiet {
            & $cosign.Source verify-blob --bundle "$tmp\SHA256SUMS.sigstore.json" `
                --certificate-identity-regexp $Identity --certificate-oidc-issuer $Issuer "$tmp\SHA256SUMS"
        }
        if ($rc -ne 0) { Fail "SHA256SUMS is not signed by Sovrel's release workflow. Nothing was installed." }
        Say "SHA256SUMS: signature checked (Sovrel's release workflow)"
    } elseif ($env:SOVREL_REQUIRE_SIGNATURE -eq '1') {
        Fail "SOVREL_REQUIRE_SIGNATURE=1, and cosign isn't installed (version 3 or newer: docs.sigstore.dev)"
    } else {
        Say "SHA256SUMS: downloaded from $base; cosign isn't installed, so its signature wasn't checked (install cosign 3 to check it, or see the docs: Installation)"
    }

    Say "downloading $file"
    if (-not (Get-File "$base/$file" "$tmp\$file")) { Fail "couldn't download $file" }
    $got = (Get-FileHash -Algorithm SHA256 "$tmp\$file").Hash.ToLowerInvariant()
    if ($got -ne $want) { Fail "$file doesn't match SHA256SUMS. Nothing was installed." }
    Say "${file}: matches SHA256SUMS"

    # Every entry inside the one top folder, nothing absolute, no .. and no drive letters.
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $z = [IO.Compression.ZipFile]::OpenRead("$tmp\$file")
    try {
        foreach ($e in $z.Entries) {
            $n = $e.FullName
            if (-not $n.StartsWith("$stem/", [StringComparison]::Ordinal) -or $n.Contains('\') -or $n.Contains(':') -or
                ($n -split '/') -contains '..') {
                Fail "$file has an entry outside $stem/ ($n). Nothing was installed."
            }
        }
    } finally { $z.Dispose() }

    $dest = Join-Path $Prefix "releases\$rel"
    $current = Join-Path $Prefix 'current'
    if ($DryRun) {
        Say "dry run: would unpack into $dest, point $current at it and put it on the system PATH"
        return
    }

    # --- Unpack ---------------------------------------------------------------------------------

    if (Test-Path $current) {
        $now = (Get-Item $current).Target
        if ($now -is [array]) { $now = $now[0] }
        if ($now -and ((Resolve-Path $now).Path.TrimEnd('\') -eq $dest.TrimEnd('\'))) {
            Say "$rel is already installed"
        } else {
            Fail "Sovrel is already installed here ($current -> $now). To move to $rel, use: sovrel update"
        }
    } else {
        New-Item -ItemType Directory -Force (Join-Path $Prefix 'releases') | Out-Null
        if (-not (Test-Path $dest)) {
            Expand-Archive -Path "$tmp\$file" -DestinationPath "$tmp\x"
            if (Test-Path "$dest.partial") { Remove-Item -Recurse -Force "$dest.partial" }
            Move-Item "$tmp\x\$stem" "$dest.partial"
            Rename-Item "$dest.partial" (Split-Path -Leaf $dest)
        }
        # A same-drive Move-Item keeps the temp folder's private ACL (SYSTEM, Administrators,
        # the installing user). Reset so the release inherits this folder: Users can read and
        # run it, and only Administrators can write. Also repairs a leftover folder from an
        # earlier install that kept those private rights.
        if ((Invoke-Quiet { icacls $dest /reset /T /C /Q }) -ne 0) {
            Fail "couldn't restore the permissions on $dest"
        }
        # A junction: no symlink privilege needed, and services see it like a folder.
        New-Item -ItemType Junction -Path $current -Target $dest | Out-Null
        Say "unpacked $rel into $dest"
    }

    $path = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    if ($env:SOVREL_NO_PATH -ne '1' -and -not (($path -split ';') -contains $current)) {
        [Environment]::SetEnvironmentVariable('Path', ($path.TrimEnd(';') + ';' + $current), 'Machine')
        Say "$current is on the system PATH (new terminals see it)"
    }
    if (-not (($env:Path -split ';') -contains $current)) { $env:Path = $env:Path.TrimEnd(';') + ';' + $current }
    $exe = Join-Path $current 'sovrel.exe'
    $said = try { & $exe --version } catch { '' }
    if ($LASTEXITCODE -ne 0 -or -not $said) { Fail "$exe doesn't run on this machine" }
    Say "$said is at $exe"

    # --- Setup ----------------------------------------------------------------------------------

    if ($NoSetup) { return }
    # A release without setup on Windows refuses the command (exit 2) instead of doing anything.
    if ((Invoke-Quiet { & $exe setup --help }) -eq 0) {
        & $exe setup @SetupArgs
        if ($LASTEXITCODE -ne 0) { Fail "setup stopped (see above). Sovrel's files are in place; run it again with: sovrel setup" }
        return
    }
    Say "this release has no 'sovrel setup' on Windows yet; it arrives with a later release (bare-metal install, preview). The files are in place; see the docs: Installation."
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
} @args
