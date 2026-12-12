# Build the Ceps GUI for every shipping target and collect the installers into
# one folder.
#
#     pwsh -File build_targets.ps1
#     pwsh -File build_targets.ps1 -Only linux-arm64
#     pwsh -File build_targets.ps1 -Only windows-x86
#     pwsh -File build_targets.ps1 -Flavor voiceless
#     pwsh -File build_targets.ps1 -Flavor both -Dist /mnt/d/drop
#     pwsh -File build_targets.ps1 -Arm64Host ""   # arm64 here: native on arm64, else qemu (slow)
#
# -Flavor full bundles the four voices (~440 MB per installer); voiceless
# ships none, and the app finds them in a folder the user picks, a Cepstral
# Swift install or $CEPS_VOICE_ROOT. Voiceless installers are named
# Ceps-voiceless_*, so both flavors can share a dist folder.
#
# Unlike the CLI, the GUI cannot be cross-built: Tauri links each platform's
# own webview (WebView2, webkitgtk, WKWebView). So each target builds where
# that webview lives:
#
#   windows-amd64    a Windows host, cargo tauri build     NSIS setup .exe + .msi + portable .exe
#   windows-x86      a Windows host, cargo tauri build     NSIS setup .exe + .msi + portable .exe
#   linux-amd64      this host's Docker, linux/Dockerfile  .deb + .AppImage
#   linux-arm64      the Pi 5's Docker over ssh://         .deb + .AppImage
#   macos-universal  the Mac over ssh, build_macos.sh      signed, notarized .dmg
#
# The portable .exe is the bare app, Ceps_<version>_x64-portable.exe or
# _x86-portable.exe: no installer and no bundled voices, so it finds voices
# as the voiceless app does, or in a voices folder beside it. It needs the
# WebView2 runtime, which Windows 10 and 11 ship.
#
# The Windows targets are skipped anywhere but Windows (WiX, for the .msi,
# runs only there); CI builds them on a Windows runner (ttsbuild's
# engine.yml), as it builds each of the others on a runner of its own,
# voiceless only: the voices are not in the repo.
#
# The Linux builds send only ceps-rs (and, for full, the voices) as context,
# so the folder holding ceps-rs must be named ceps-rs, and bring the bundles
# back with --output, so nothing has to be synced to the Pi. The Mac sees this
# folder over NFS and writes its .dmg straight into gui/dist; it asks for the
# login keychain password (codesign needs it unlocked).

param(
    [string]$Only = "",
    [ValidateSet("full", "voiceless", "both")]
    [string]$Flavor = "full",
    [string]$Dist = "",
    [switch]$NoDist,
    [string]$Arm64Host = "wags@192.168.1.250",
    [string]$MacHost = "wags@192.168.1.86",
    [string]$MacGui = "/Users/wags/mnt/wags-desktop-documents/ceps/ceps-rs/gui"
)

$ErrorActionPreference = "Stop"
$gui = $PSScriptRoot
$root = Split-Path (Split-Path $gui -Parent) -Parent
# the release version CI hands the build (ttsbuild/calver/SPEC.md)
. (Join-Path (Split-Path $gui -Parent) "ttsbuild/calver/gui.ps1")
$guiDist = Join-Path $gui "dist"
if (-not $Dist) { $Dist = $guiDist }
if (-not (Test-Path $Dist)) { New-Item -ItemType Directory -Path $Dist | Out-Null }
$distFull = (Resolve-Path $Dist).Path
$onArm64 = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq "Arm64"

$flavors = if ($Flavor -eq "both") { @("full", "voiceless") } else { @($Flavor) }

$targets = @(
    @{ n = "windows-amd64";   note = "Windows 10/11 x64 (WebView2)" },
    @{ n = "windows-x86";     note = "Windows 10 32-bit, or x64 Windows (WebView2)" },
    @{ n = "linux-amd64";     note = "64-bit Linux PC, glibc 2.35+" },
    @{ n = "linux-arm64";     note = "Raspberry Pi 4/5, 64-bit OS, glibc 2.35+" },
    @{ n = "macos-universal"; note = "Apple silicon + Intel, macOS 11+" }
)

# Tauri names every bundle Ceps_<version>_...; a voiceless one becomes
# Ceps-voiceless_<version>_... on the way into dist.
function Collect($files) {
    foreach ($f in $files) {
        $name = $f.Name
        if ($script:fl -eq "voiceless" -and $name -like "Ceps_*") {
            $name = "Ceps-voiceless_" + $name.Substring(5)
        }
        $shown = $name
        if ($NoDist) {
            $shown = $f.FullName
        } else {
            Copy-Item $f.FullName (Join-Path $distFull $name) -Force
        }
        $script:built += [pscustomobject]@{
            Target = $script:cur; Flavor = $script:fl; Name = $shown; MB = [math]::Round($f.Length / 1MB)
        }
    }
}

function Build-Linux($arch, $dockerHost) {
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) "ceps-gui-$arch-$([guid]::NewGuid().ToString('N'))"
    $argv = @()
    if ($dockerHost) { $argv += @("-H", "ssh://$dockerHost") }
    $argv += @("build", "--platform", "linux/$arch", "--build-arg", "FLAVOR=$script:fl")
    # CI's sccache-action exports these; the Dockerfile then compiles through sccache
    if ($env:ACTIONS_RUNTIME_TOKEN -and $env:ACTIONS_RESULTS_URL) {
        $argv += @("--secret", "id=gha_token,env=ACTIONS_RUNTIME_TOKEN", "--secret", "id=gha_url,env=ACTIONS_RESULTS_URL")
    }
    $argv += Get-DockerVersionArgs
    $argv += @("-f", (Join-Path $gui "linux/Dockerfile"),
               "--output", "type=local,dest=$tmp", $root)
    & docker @argv
    if ($LASTEXITCODE -ne 0) { throw "docker build for linux/$arch ($script:fl) failed" }
    Collect (Get-ChildItem $tmp -File)
    # with -NoDist the bundles stay where Collect listed them
    if (-not $NoDist) { Remove-Item $tmp -Recurse -Force }
}

$built = @()
foreach ($x in $targets) {
    if ($Only -and $x.n -ne $Only) { continue }
    foreach ($fl in $flavors) {
        $cur = $x.n
        Write-Host ""
        Write-Host "=== $($x.n), $fl " -NoNewline
        Write-Host "($($x.note))" -ForegroundColor DarkGray

        switch ($x.n) {
            { $_ -in "windows-amd64", "windows-x86" } {
                if (-not $IsWindows) {
                    if ($Only) { throw "$($x.n) builds only on Windows; CI's Windows runner builds it" }
                    Write-Host "  skipped: builds only on Windows; CI's Windows runner builds it" -ForegroundColor Yellow
                    continue
                }
                # Tauri's arch names, which its installers carry: Ceps_<version>_x86-setup.exe
                $triple, $arch = if ($x.n -eq "windows-x86") { "i686-pc-windows-msvc", "x86" } else { "x86_64-pc-windows-msvc", "x64" }
                if ((& rustup target list --installed) -notcontains $triple) {
                    & rustup target add $triple
                    if ($LASTEXITCODE -ne 0) { throw "rustup target add $triple failed" }
                }
                # The SAPI 5 engine DLLs, in sapi\ beside ceps-gui.exe (tauri.windows.conf.json):
                # an x64 install serves 64- and 32-bit programs, an x86 one 32-bit programs.
                # Both find the bundled voices in voices\ beside the exe by themselves.
                $sapiArch = if ($x.n -eq "windows-x86") { @("x86") } else { @("x64", "x86") }
                & (Join-Path (Split-Path $gui -Parent) "ttsbuild/ttsvoice/sapi/build.ps1") -Out (Join-Path $gui "target/ttsvoice-sapi") `
                    -Helper "ceps-gui.exe" -Arch $sapiArch -TargetDir (Join-Path $gui "target/ttsvoice-sapi-build")
                $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $gui "target" }
                $release = Join-Path $targetDir "$triple/release"
                $bundle = Join-Path $release "bundle"
                # stale installers of the other flavor must not be collected
                if (Test-Path $bundle) { Remove-Item $bundle -Recurse -Force }
                $argv = @("tauri", "build", "--target", $triple, "--bundles", "nsis,msi") + (Get-TauriVersionArgs)
                if ($fl -eq "voiceless") { $argv += @("--config", "tauri.voiceless.json") }
                Push-Location $gui
                try {
                    & cargo @argv
                    if ($LASTEXITCODE -ne 0) { throw "$($x.n) ($fl) failed" }
                } finally {
                    Pop-Location
                }
                $version = (Get-Content (Join-Path $gui "tauri.conf.json") -Raw | ConvertFrom-Json).version
                $portable = Join-Path $bundle "Ceps_$($version)_$($arch)-portable.exe"
                Copy-Item (Join-Path $release "ceps-gui.exe") $portable
                Reset-BundleType $portable
                $files = @(Get-ChildItem (Join-Path $bundle "nsis") -Filter "*.exe") +
                         @(Get-ChildItem (Join-Path $bundle "msi") -Filter "*.msi") +
                         @(Get-Item $portable)
                Collect $files
            }
            "linux-amd64" {
                Build-Linux "amd64" ""
            }
            "linux-arm64" {
                if (-not $Arm64Host -and -not $onArm64) {
                    Write-Host "  no -Arm64Host: building under qemu on this host's Docker, expect hours" -ForegroundColor Yellow
                }
                Build-Linux "arm64" $Arm64Host
            }
            "macos-universal" {
                $envs = if ($fl -eq "voiceless") { "VOICELESS=1 " } else { "" }
                & ssh -t $MacHost "security unlock-keychain ~/Library/Keychains/login.keychain-db && cd $MacGui && $($envs)./build_macos.sh"
                if ($LASTEXITCODE -ne 0) { throw "macos-universal ($fl) failed" }
                # build_macos.sh names it itself and writes it into gui/dist over NFS
                $prefix = if ($fl -eq "voiceless") { "Ceps-voiceless_" } else { "Ceps_" }
                $dmg = Get-ChildItem $guiDist -Filter "$($prefix)*_universal.dmg" |
                    Sort-Object LastWriteTime | Select-Object -Last 1
                if ($guiDist -ne $distFull -and -not $NoDist) {
                    Copy-Item $dmg.FullName (Join-Path $distFull $dmg.Name) -Force
                }
                $built += [pscustomobject]@{
                    Target = $cur; Flavor = $fl; Name = $dmg.Name; MB = [math]::Round($dmg.Length / 1MB)
                }
            }
        }
    }
}

Write-Host ""
$built | Format-Table Target, Flavor, Name, MB -AutoSize
if (-not $NoDist) { Write-Host "collected into $distFull" -ForegroundColor Green }
