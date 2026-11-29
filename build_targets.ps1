# Build cep6 for every shipping target and collect the results into dist/.
# The steps are shared by every engine and live in
# ttsbuild/build_targets.common.ps1 (a submodule), which explains each option.
#
#     pwsh -File build_targets.ps1
#     pwsh -File build_targets.ps1 -Only linux-arm64
#     pwsh -File build_targets.ps1 -NoMac
#     pwsh -File build_targets.ps1 -Dist /mnt/d/drop
#     pwsh -File build_targets.ps1 -Check
#     pwsh -File build_targets.ps1 -NoBuild -Check   check dist/ as it is
#
# -Only takes macos-universal, windows-amd64, windows-x86, linux-amd64,
# linux-x86, linux-arm64, linux-armv7 or linux-armv6.

param(
    [string]$Only = "",
    [string]$Dist = "dist",
    [string]$MacHost = "wags@192.168.1.86",
    [string]$MacPath = "",
    [switch]$NoMac,
    [switch]$Check,
    [switch]$NoBuild,
    [switch]$NoDist
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
# .NET calls ([System.IO.File] etc.) resolve relative paths against the
# process's directory, which Set-Location leaves where the shell started
[Environment]::CurrentDirectory = $PSScriptRoot
$Root = $PSScriptRoot

# ---- per-app -----------------------------------------------------------------

$Bin = "cep6"
$CrateDir = "."
$Select = @("--bin", "cep6")
if (-not $MacPath) { $MacPath = "/Users/wags/mnt/wags-desktop-documents/ceps/ceps-rs" }
$Flags = @{ all = @(); windows = @(); linux = @() }

function Invoke-AppPre { }

function Get-AppArtifact($x, [string]$p) { return $p }

# Every run renders each phrase (or only those listed in p). {in} and {out}
# are the phrase and output files; any other {key} is $CheckPaths[key], a
# local path that is converted for Wine and the Mac. Phrases are written as
# raw ASCII bytes. All four voices, the markup path and the prosody controls.
$CheckPhrases = @(
    "The National Weather Service in Norman has issued a severe thunderstorm warning for Cleveland County until 5:45 PM CDT.",
    "On 10/07/2026 the total was `$1,234.56; call 1-800-555-0199 or write to wx@example.gov.",
    "Is this the right road? Yes -- turn left at the third light, then go 2.5 miles north.",
    '<speak>This is <emphasis level="strong">very</emphasis> important. <break time="500ms"/> <prosody rate="slow">Slowly now.</prosody> Call <say-as interpret-as="telephone">18005550199</say-as>.</speak>'
)
$CheckPaths = @{
    william = Join-Path $PSScriptRoot "../William"
    allison = Join-Path $PSScriptRoot "../Allison"
    david   = Join-Path $PSScriptRoot "../David"
    jp      = Join-Path $PSScriptRoot "../Jean-Pierre"
}
$CheckRuns = @(
    @{ k = "william"; p = 0..2; a = @("{william}", "file", "{in}", "{out}") },
    @{ k = "allison"; p = 0..2; a = @("{allison}", "file", "{in}", "{out}") },
    @{ k = "david";   p = 0..2; a = @("{david}", "file", "{in}", "{out}") },
    @{ k = "jp";      p = 0..2; a = @("{jp}", "file", "{in}", "{out}") },
    @{ k = "david-markup";  p = @(3); a = @("{david}", "file", "{in}", "{out}", "--markup") },
    @{ k = "david-prosody"; p = @(0); a = @("{david}", "file", "{in}", "{out}", "--rate", "5", "--pitch-shift", "1.25") }
)

# ---- end per-app -------------------------------------------------------------

. (Join-Path $PSScriptRoot "ttsbuild/build_targets.common.ps1")
