#!/bin/sh
# Build cep6 for macOS as ONE universal binary (Apple silicon + Intel), sign
# it with the Developer ID and notarize it. The steps are shared by every
# engine and live in ttsbuild/build_macos.common.sh, which explains
# them; this file holds what is cep6's own: its signing identity, notary
# key and checks.
# Runs on a Mac; build_targets.ps1 drives it over ssh from Linux.
#
#     sh build_macos.sh                build, sign, check both slices, notarize
#     sh build_macos.sh --no-check     skip the slice check
#     sh build_macos.sh --no-notarize  sign only
#     sh build_macos.sh --no-sign      leave the linker's ad-hoc signature

set -eu

# ---- per-app -----------------------------------------------------------------

APP=cep6
IDENT=com.wags.cep6
CRATE_DIR=.
CARGO_SEL="--bin cep6"
TARGET_CACHE=ceps-target
MACOS_MIN=11.0

# By SHA-1, not name: the expiring G1 and the new G2 Developer ID Application
# certificates share a name, and codesign refuses an ambiguous one.
SIGN_ID=303D624AEF460613E64D9F807DBB15B7939369B9
NOTARY_KEY_ID=PQ62K6LJPG
NOTARY_ISSUER=cf1db9e5-65cc-4af6-a1a5-a6516e4b1d88
NOTARY_KEY="$HOME/Desktop/AuthKey_PQ62K6LJPG.p8"

app_env() { :; }

# $1 the signed universal binary, $2 the slices this Mac can run.
# Every voice through every slice; the SHA256s must agree. build_targets.ps1
# -Check holds both slices to the Windows reference as well.
app_check() {
    work=$(mktemp -d)
    TMPS="$TMPS $work"
    printf '%s' "The National Weather Service in Norman has issued a severe thunderstorm warning for Cleveland County until 5:45 PM CDT." > "$work/p0.txt"
    printf '%s' "On 10/07/2026 the total was \$1,234.56; call 1-800-555-0199 or write to wx@example.gov." > "$work/p1.txt"
    fail=0
    for v in William Allison David Jean-Pierre; do
        for i in 0 1; do
            for s in $2; do
                arch -$s "$1" "$ROOT/../$v" file "$work/p$i.txt" "$work/$s-$v-$i.wav" >/dev/null
            done
            if [ "$2" != "x86_64" ] && \
               [ "$(shasum -a 256 < "$work/arm64-$v-$i.wav")" != "$(shasum -a 256 < "$work/x86_64-$v-$i.wav")" ]; then
                echo "$v/p$i: arm64 and x86_64 slices differ" >&2
                fail=1
            fi
        done
    done
    [ $fail = 0 ] || return 1
    echo "slices agree on all phrases"
}

# ---- end per-app -------------------------------------------------------------

ROOT=$(cd "$(dirname "$0")" && pwd -P)
. "$ROOT/ttsbuild/build_macos.common.sh"
