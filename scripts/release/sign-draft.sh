#!/bin/sh
# Signs the Mac programs of a drafted release on this Mac and puts them into the draft: `sign-draft.sh v0.1.0`.
# It takes them from the run of the tag; sign.sh says what it needs to have them notarized.
set -eu
tag=${1:?which tag, such as v0.1.0}
repository=M0xoo/everytest
here=$(cd "$(dirname "$0")" && pwd)
[ "v$(node "$here/workspace.mjs" version)" = "$tag" ] || { echo "this is not the source of $tag" >&2; exit 1; }
draft() { [ "$(gh release view "$tag" --repo "$repository" --json isDraft --jq .isDraft)" = true ] || { echo "$tag is not a draft" >&2; exit 1; }; }
draft
run=$(gh run list --repo "$repository" --workflow release.yml --event push --branch "$tag" --limit 1 --json databaseId --jq '.[].databaseId')
[ -n "$run" ] || { echo "release.yml did not run for $tag" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh run download "$run" --repo "$repository" --name release --dir "$work/built"
(cd "$work/built" && shasum -a 256 -c SHA256SUMS)
mkdir "$work/dist"
cp "$work"/built/everytest-*.tar.gz "$work/dist"
"$here/sign.sh" "$work"/dist/everytest-*macos-*.tar.gz
for archive in "$work"/dist/everytest-*macos-*.tar.gz; do "$here/check-signature.sh" "$archive" "$work/built/$(basename "$archive")"; done
export EVERYTEST_DIST="$work/dist"
"$here/checksums.sh"
node "$here/formula.mjs"

draft
gh release upload "$tag" --repo "$repository" --clobber "$work"/dist/everytest-*macos-*.tar.gz "$work/dist/SHA256SUMS" "$work/dist/everytest.rb"
echo "next: gh workflow run publish.yml --repo $repository --ref $tag"
