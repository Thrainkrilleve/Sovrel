# Builds this add-on into a .sovrel-addon file to upload on Admin > Add-ons.
#
#   ./build.ps1                      signed with ../<slug>.key, made the first time
#   ./build.ps1 -Key path/to/my.key  signed with that key
param([string]$Key)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Invoke-Step([string]$Command, [string[]]$Arguments) {
  & $Command @Arguments
  if ($LASTEXITCODE -ne 0) { throw "$Command failed" }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Install Rust first: https://rustup.rs' }
Invoke-Step rustup @('target', 'add', 'wasm32-wasip2')
if (-not (Get-Command sovrel-addon -ErrorAction SilentlyContinue)) {
  Invoke-Step cargo @('install', '--locked', '--git', 'https://github.com/Thrainkrilleve/Sovrel', 'sovrel-addon')
}

if (-not $Key) {
  $slug = (Select-String -Path addon.toml -Pattern '^slug = "(.*)"').Matches[0].Groups[1].Value
  $Key = "../$slug.key"
}
# Keep the key: an update must be signed with the same one.
if (-not (Test-Path $Key)) { Invoke-Step sovrel-addon @('keygen', $Key) }
Invoke-Step sovrel-addon @('pack', '--key', $Key)
