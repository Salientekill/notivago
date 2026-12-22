#!/bin/sh
# Signs the Android app of a draft release and publishes it. The key never
# leaves the owner's computer.
#
#   KEY=notivago.jks PASSWORD_FILE=password.txt sh .github/finish-release.sh v0.2.0
#
# Needs gh, and java and Android's build tools: JAVA_HOME, BUILD_TOOLS.
set -eu
tag=$1
repo=Salientekill/notivago
# Updates only install over the app when the key is the same.
owner=1969a97e4da950030febf7b7965d121e5b800d829f6f476cee6f0c8c012854fb
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
path() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else echo "$1"; fi; }
signer() { "$JAVA_HOME/bin/java" -jar "$(path "$BUILD_TOOLS/lib/apksigner.jar")" "$@"; }

commit=$(git rev-parse "$tag^{commit}")
run=$(gh run list -R "$repo" --workflow release.yml --branch "$tag" --commit "$commit" --status success --limit 1 --json databaseId --jq '.[0].databaseId')
[ -n "$run" ] || { echo "the release build of $tag has not finished" >&2; exit 1; }
[ "$(gh release view "$tag" -R "$repo" --json isDraft --jq .isDraft)" = true ] || { echo "$tag is not a draft" >&2; exit 1; }

gh run download "$run" -R "$repo" -n phone -D "$(path "$work/raw")"
mkdir "$work/out"
apk="$work/out/Notivago_${tag#v}_android.apk"
"$BUILD_TOOLS/zipalign" -P 16 4 "$(path "$work/raw/app-universal-release-unsigned.apk")" "$(path "$work/aligned.apk")"
signer sign --ks "$(path "$KEY")" --ks-pass "file:$(path "$PASSWORD_FILE")" --v4-signing-enabled false --out "$(path "$apk")" "$(path "$work/aligned.apk")"
signer verify --print-certs "$(path "$apk")" | grep -q "$owner" || { echo "signed with another key" >&2; exit 1; }

gh release download "$tag" -R "$repo" -D "$(path "$work/out")"
(cd "$work/out" && rm -f SHA256SUMS.txt && sha256sum -- * >"$work/sums" && mv "$work/sums" SHA256SUMS.txt && cat SHA256SUMS.txt)
gh release upload "$tag" -R "$repo" "$(path "$apk")" "$(path "$work/out/SHA256SUMS.txt")"
gh release edit "$tag" -R "$repo" --draft=false
