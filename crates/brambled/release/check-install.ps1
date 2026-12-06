# Checks the Windows installer, `install.ps1` at the public repository's root (`public/install.ps1`
# in the development tree), against releases laid out as local files, as GitHub would serve them
# (decision 0066). Windows PowerShell 5.1 (its web cmdlets read file: URLs). Nothing is installed
# outside <work dir>; no PATH, profile or setting is changed.
#
#   powershell -ExecutionPolicy Bypass -File check-install.ps1 <install.ps1> <archive dir> <tag 1> <tag 2> <work dir>
#
# <archive dir> holds brambled-<tag>-x86_64-pc-windows-msvc.zip and its .sha256 for both tags.
param(
    [Parameter(Mandatory = $true)][string]$Script,
    [Parameter(Mandatory = $true)][string]$Archives,
    [Parameter(Mandatory = $true)][string]$One,
    [Parameter(Mandatory = $true)][string]$Two,
    [Parameter(Mandatory = $true)][string]$Work
)
$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-msvc'
$Script = (Resolve-Path $Script).Path
$Archives = (Resolve-Path $Archives).Path
if (Test-Path $Work) { Remove-Item -Recurse -Force $Work }
New-Item -ItemType Directory -Path $Work | Out-Null
$Work = (Resolve-Path $Work).Path
$srv = Join-Path $Work 'srv'
$home_ = Join-Path $Work 'home'
$failures = 0
function Pass($what) { Write-Host "PASS: $what" }
function Fail($what, $out) { Write-Host "FAIL: $what"; Write-Host $out; $script:failures++ }
function Url($path) { 'file:///' + ($path -replace '\\', '/') }

foreach ($tag in @($One, $Two)) {
    $d = Join-Path $srv "releases\download\$tag"
    New-Item -ItemType Directory -Force -Path $d | Out-Null
    Copy-Item (Join-Path $Archives "brambled-$tag-$target.zip*") $d
}
# A damaged download: the first release's archive under another tag, with a checksum of zeros.
$bad = 'v0.0.0-damaged'
$d = New-Item -ItemType Directory -Force -Path (Join-Path $srv "releases\download\$bad")
Copy-Item (Join-Path $Archives "brambled-$One-$target.zip") (Join-Path $d "brambled-$bad-$target.zip")
Set-Content -Encoding Ascii -Path (Join-Path $d "brambled-$bad-$target.zip.sha256") -Value (('0' * 64) + "  brambled-$bad-$target.zip")
# An archive of another shape, whole.
$shape = 'v0.0.0-shape'
$d = New-Item -ItemType Directory -Force -Path (Join-Path $srv "releases\download\$shape")
$inner = New-Item -ItemType Directory -Force -Path (Join-Path $Work "shape\brambled-$shape-$target")
Set-Content -Path (Join-Path $inner 'README.md') -Value 'not a release'
$zip = Join-Path $d "brambled-$shape-$target.zip"
Compress-Archive -Path $inner -DestinationPath $zip
$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
Set-Content -Encoding Ascii -Path "$zip.sha256" -Value "$hash  brambled-$shape-$target.zip"

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')

# Runs the installer in a new Windows PowerShell, as `irm ... | iex` runs it: its text through iex.
function Invoke-Installer($name, $vars) {
    $env:BRAMBLE_HOME = $home_
    $env:BRAMBLE_RELEASES = Url (Join-Path $srv 'releases')
    $env:BRAMBLE_API = Url (Join-Path $srv 'no-api')
    $env:BRAMBLE_VERSION = ''
    foreach ($k in $vars.Keys) { Set-Item "env:$k" $vars[$k] }
    $text = Join-Path $Work "$name.ps1"
    Copy-Item $Script $text
    $out = & powershell -NoProfile -Command "Get-Content -Raw '$text' | Invoke-Expression" 2>&1 | Out-String
    Remove-Item env:BRAMBLE_HOME, env:BRAMBLE_RELEASES, env:BRAMBLE_API, env:BRAMBLE_VERSION -ErrorAction SilentlyContinue
    Set-Content -Path (Join-Path $Work "$name.out") -Value $out
    $out
}
function Installed() { (& (Join-Path $home_ 'bin\brambled.exe') --version | Out-String).Trim() }

$out = Invoke-Installer '1' @{ BRAMBLE_VERSION = $One }
if ((Installed).StartsWith("brambled $One ") -and (Test-Path (Join-Path $home_ 'bin\components\SHA256SUMS')) -and $out.Contains('$env:Path = "')) {
    Pass "1. $One installed into a new home; the PATH line printed"
} else { Fail '1. named release' $out }
New-Item -ItemType Directory -Force -Path (Join-Path $home_ 'try') | Out-Null
Set-Content -Path (Join-Path $home_ 'try\marker') -Value 'kept'

$out = Invoke-Installer '2' @{ BRAMBLE_VERSION = $Two }
if ((Installed).StartsWith("brambled $Two ") -and $out.Contains("replaced: brambled $One ") -and ((Get-Content (Join-Path $home_ 'try\marker')) -eq 'kept')) {
    Pass "2. run again: $Two replaced $One; try\ left alone"
} else { Fail '2. update' $out }

$out = Invoke-Installer '3' @{ BRAMBLE_VERSION = $bad }
if ($out.Contains("refused: the download's SHA-256 is") -and (Installed).StartsWith("brambled $Two ")) {
    Pass "3. wrong checksum refused: $($out.Trim())"
} else { Fail '3. wrong checksum' $out }

$out = Invoke-Installer '4' @{ BRAMBLE_VERSION = $shape }
if ($out.Contains('does not hold') -and (Installed).StartsWith("brambled $Two ")) {
    Pass "4. an archive of another shape refused: $($out.Trim())"
} else { Fail '4. shape' $out }

$out = Invoke-Installer '5' @{}
if ($out.Contains('BRAMBLE_VERSION')) {
    Pass "5. no newest release readable: $($out.Trim())"
} else { Fail '5. API' $out }

$out = Invoke-Installer '6' @{ PROCESSOR_ARCHITECTURE = 'ARM64'; PROCESSOR_ARCHITEW6432 = 'ARM64'; BRAMBLE_VERSION = $Two }
if ($out.Contains('no brambled release for Windows on ARM64')) {
    Pass "6. another architecture refused: $($out.Trim())"
} else { Fail '6. architecture' $out }
$env:PROCESSOR_ARCHITECTURE = 'AMD64'
Remove-Item env:PROCESSOR_ARCHITEW6432 -ErrorAction SilentlyContinue

# Half the script, through iex: a parse error, nothing run.
$half = Join-Path $Work 'half.ps1'
$all = Get-Content -Raw $Script
Set-Content -Path $half -Value $all.Substring(0, [int]($all.Length / 2))
$home7 = Join-Path $Work 'home7'
$env:BRAMBLE_HOME = $home7
# The parse error is the child's stderr, which Windows PowerShell turns into an error here.
$ErrorActionPreference = 'Continue'
$null = & powershell -NoProfile -Command "Get-Content -Raw '$half' | Invoke-Expression" 2>&1
$ErrorActionPreference = 'Stop'
Remove-Item env:BRAMBLE_HOME
if (-not (Test-Path $home7)) { Pass '7. half the script did nothing' } else { Fail '7. half the script ran' '' }

$left = (Get-ChildItem -Force $home_ | ForEach-Object Name) -join ' '
if ($left -eq 'bin try') { Pass "8. the home holds: $left" } else { Fail "8. the home holds: $left" '' }
if ([Environment]::GetEnvironmentVariable('Path', 'User') -eq $userPath) { Pass '9. the user Path is unchanged' } else { Fail '9. the user Path changed' '' }

if ($failures -eq 0) { Write-Host 'check-install: all passed' } else { Write-Host "check-install: $failures failed"; exit 1 }
