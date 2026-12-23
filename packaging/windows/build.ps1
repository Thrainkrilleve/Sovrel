# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# The bare-metal Windows release (docs/design/bare-metal.md, slice 11): one zip, built natively on
# Windows (x86_64-pc-windows-msvc), the counterpart of docker/linux/Dockerfile.
#
#   pwsh packaging/windows/build.ps1 -Version v0.7.0 [-Out dist] [-Features core-api/test-unsigned]
#
# The release workflow runs it on a Windows runner; CI runs the same build. The zip holds one
# folder, sovrel-<version>-windows-x64, with:
#
#   sovrel.exe                the server (crates/core-api), with the web UI and migrations built in
#   sovrel-backup.exe         backups (crates/backup)
#   age.exe, age-keygen.exe   age v1.4.0, the official build, its hash and Sigsum proof checked here
#   LICENSE, NOTICE, licenses\age-LICENSE, manual-step.txt, VERSION
#
# Needs Rust (the toolchain in rust-toolchain.toml or 1.100), Node (for web/dist, unless it is
# already built), Go (for sigsum-verify) and network access. The packaging is fixed (entry order,
# and every entry's time is SOURCE_DATE_EPOCH, else the commit's), so two zips of one commit differ
# only where the compiler's output does.

param(
    [Parameter(Mandatory = $true)][string] $Version,
    [string] $Out = "dist",
    # Test builds only, e.g. core-api/test-unsigned to take updates from a test server. Releases
    # leave it empty.
    [string] $Features = "",
    # The IT page's build line (crates/core-api/src/it.rs): the release workflow sets both.
    [string] $Commit = "",
    [string] $Build = "local"
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$AgeVersion = 'v1.4.0'
$AgeSha256 = '127128b0b996b289f83515cf623665c720260cbfbb3546fbf5954e5f50b7b45f'
# age's Sigsum keys (filippo.io/age, SIGSUM.md), as docker/linux/Dockerfile pins them.
$AgeSigsumKeys = @(
    'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIM1WpnEswJLPzvXJDiswowy48U+G+G1kmgwUE2eaRHZG',
    'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAz2WM5CyPLqiNjk7CLl4roDXwKhQ0QExXLebukZEZFS'
)
$SigsumVersion = 'v0.13.1'
$CargoAuditableVersion = '0.7.8'

# Native programs: judged by their exit code. (Windows PowerShell 5.1 turns their stderr, where
# cargo writes its progress, into errors when output is redirected.)
function Invoke-Native([string] $what, [scriptblock] $run) {
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { & $run } finally { $ErrorActionPreference = $eap }
    if ($LASTEXITCODE -ne 0) { throw "$what failed (exit $LASTEXITCODE)" }
}
function Get-NativeOutput([scriptblock] $run) {
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { return (& $run 2>$null | Out-String).Trim() } finally { $ErrorActionPreference = $eap }
}

if ($Version -notmatch '^v[0-9][A-Za-z0-9.+-]*$') { throw "-Version must look like v0.7.0" }
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Set-Location $repo
$name = "sovrel-$Version-windows-x64"
$work = Join-Path ([System.IO.Path]::GetTempPath()) ("sovrel-winbuild-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $work | Out-Null
$stage = Join-Path $work $name
$rustflags = $env:RUSTFLAGS

try {
    # 1. Web UI, embedded into the server.
    if (-not (Test-Path 'web\dist\index.html')) {
        Write-Host '== web UI'
        Push-Location web
        Invoke-Native 'npm ci' { npm ci --no-audit --no-fund }
        Invoke-Native 'npm run build' { npm run build }
        Pop-Location
    }

    # 2. The two programs. cargo-auditable writes the crate list into each .exe (a `.dep-v0`
    #    section), so scanners can match the shipped crates against advisories.
    Write-Host '== sovrel.exe and sovrel-backup.exe'
    $have = Get-NativeOutput { cargo auditable --version }
    if ($LASTEXITCODE -ne 0 -or $have -notmatch [regex]::Escape($CargoAuditableVersion)) {
        Invoke-Native 'cargo install cargo-auditable' {
            cargo install --locked cargo-auditable --version $CargoAuditableVersion
        }
    }
    # The C runtime linked in: a fresh Windows Server has no VCRUNTIME140.dll, and without it
    # neither program starts, `sovrel setup` included.
    $env:RUSTFLAGS = "$rustflags -C target-feature=+crt-static".Trim()
    # GitHub's Windows images have no NASM. aws-lc-sys then links its prebuilt objects.
    if (-not $env:AWS_LC_SYS_PREBUILT_NASM) { $env:AWS_LC_SYS_PREBUILT_NASM = '1' }
    $env:SOVREL_COMMIT = $Commit
    $env:SOVREL_BUILD = $Build
    $cargoArgs = @('auditable', 'build', '--release', '--locked', '-p', 'core-api', '-p', 'sovrel-backup')
    if ($Features) { $cargoArgs += @('--features', $Features) }
    Invoke-Native 'cargo build' { cargo @cargoArgs }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo 'target' }
    New-Item -ItemType Directory -Force (Join-Path $stage 'licenses') | Out-Null
    Copy-Item (Join-Path $target 'release\core-api.exe') (Join-Path $stage 'sovrel.exe')
    Copy-Item (Join-Path $target 'release\sovrel-backup.exe') (Join-Path $stage 'sovrel-backup.exe')

    foreach ($built in 'sovrel.exe', 'sovrel-backup.exe') {
        $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Join-Path $stage $built)))
        if ($text -match '(?i)vcruntime\d+\w*\.dll') { throw "$built needs $($Matches[0]), which a fresh Windows doesn't have" }
    }

    # 3. age, the official Windows build: the hash pinned above, and its Sigsum proof.
    Write-Host "== age $AgeVersion"
    $ageZip = "age-$AgeVersion-windows-amd64.zip"
    $base = "https://github.com/FiloSottile/age/releases/download/$AgeVersion"
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest -UseBasicParsing "$base/$ageZip" -OutFile (Join-Path $work $ageZip)
    Invoke-WebRequest -UseBasicParsing "$base/$ageZip.proof" -OutFile (Join-Path $work "$ageZip.proof")
    $got = (Get-FileHash -Algorithm SHA256 (Join-Path $work $ageZip)).Hash.ToLowerInvariant()
    if ($got -ne $AgeSha256) { throw "$ageZip has hash $got, not the pinned $AgeSha256" }
    $env:GOBIN = Join-Path $work 'gobin'
    Invoke-Native 'go install sigsum-verify' { go install "sigsum.org/sigsum-go/cmd/sigsum-verify@$SigsumVersion" }
    # sigsum-verify's built-in policies (-P) can't be found on Windows (it joins the embedded
    # path with a backslash), so the same policy is given as a file from the module source.
    $modcache = Get-NativeOutput { go env GOMODCACHE }
    $policy = Join-Path $modcache "sigsum.org\sigsum-go@$SigsumVersion\pkg\policy\builtin\sigsum-generic-2025-1.builtin-policy"
    if (-not (Test-Path $policy)) { throw "sigsum policy not found at $policy" }
    $AgeSigsumKeys | Set-Content -Encoding ascii (Join-Path $work 'age-sigsum-key.pub')
    $verify = Join-Path $env:GOBIN 'sigsum-verify.exe'
    $p = Start-Process -FilePath $verify -NoNewWindow -Wait -PassThru `
        -ArgumentList @('-k', (Join-Path $work 'age-sigsum-key.pub'), '-p', "`"$policy`"", "`"$(Join-Path $work "$ageZip.proof")`"") `
        -RedirectStandardInput (Join-Path $work $ageZip)
    if ($p.ExitCode -ne 0) { throw "$ageZip`: its Sigsum proof doesn't verify" }
    Expand-Archive -Path (Join-Path $work $ageZip) -DestinationPath (Join-Path $work 'age')
    Copy-Item (Join-Path $work 'age\age\age.exe') $stage
    Copy-Item (Join-Path $work 'age\age\age-keygen.exe') $stage
    Copy-Item (Join-Path $work 'age\age\LICENSE') (Join-Path $stage 'licenses\age-LICENSE')

    # 4. The rest, and a check that the binary is the version the zip is named for.
    Copy-Item LICENSE, NOTICE $stage
    Copy-Item 'docker\installer\manual-step.txt' (Join-Path $stage 'manual-step.txt')
    [System.IO.File]::WriteAllText((Join-Path $stage 'VERSION'), "$Version`n")
    $exe = Join-Path $stage 'sovrel.exe'
    $said = Get-NativeOutput { & $exe --version }
    if ($said -ne "sovrel $($Version.Substring(1))") {
        throw "-Version is $Version, but the binary says: $said"
    }
    $ageExe = Join-Path $stage 'age.exe'
    Invoke-Native 'age --version' { & $ageExe --version }

    # 5. The zip: entries in ordinal order, one fixed time, forward slashes.
    $epoch = $env:SOURCE_DATE_EPOCH
    if (-not $epoch) { $epoch = Get-NativeOutput { git log -1 --format=%ct } }
    $when = [DateTimeOffset]::FromUnixTimeSeconds([int64]$epoch)
    if ($when.Year -lt 1980) { $when = [DateTimeOffset]::new(1980, 1, 1, 0, 0, 0, [TimeSpan]::Zero) }
    New-Item -ItemType Directory -Force $Out | Out-Null
    $zipPath = Join-Path (Resolve-Path $Out).Path "$name.zip"
    if (Test-Path $zipPath) { Remove-Item $zipPath }
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $files = Get-ChildItem -Recurse -File $stage | ForEach-Object {
        [pscustomobject]@{ Path = $_.FullName; Entry = ($name + '/' + $_.FullName.Substring($stage.Length + 1).Replace('\', '/')) }
    }
    $files = [System.Collections.Generic.List[object]]::new([object[]]@($files))
    $files.Sort([System.Comparison[object]] { param($x, $y) [string]::CompareOrdinal($x.Entry, $y.Entry) })
    $stream = [System.IO.File]::Open($zipPath, [System.IO.FileMode]::CreateNew)
    $zip = New-Object System.IO.Compression.ZipArchive($stream, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($f in $files) {
            $e = $zip.CreateEntry($f.Entry, [System.IO.Compression.CompressionLevel]::Optimal)
            $e.LastWriteTime = $when
            $w = $e.Open()
            try {
                $r = [System.IO.File]::OpenRead($f.Path)
                try { $r.CopyTo($w) } finally { $r.Dispose() }
            } finally { $w.Dispose() }
        }
    } finally {
        $zip.Dispose()
        $stream.Dispose()
    }
    $hash = (Get-FileHash -Algorithm SHA256 $zipPath).Hash.ToLowerInvariant()
    Write-Host "== $zipPath"
    Write-Host "   $hash, $([math]::Round((Get-Item $zipPath).Length / 1MB, 1)) MB, $($files.Count) files"
} finally {
    $env:RUSTFLAGS = $rustflags
    Set-Location $repo
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
