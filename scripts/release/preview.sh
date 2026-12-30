#!/bin/sh
# Publishes what the newest green run of release.yml on main built as the pre-release `preview`, in place of the one before.
# The Mac programs are signed on this Mac, but not notarized; sign.sh says what that needs.
set -eu
repository=M0xoo/everytest
here=$(cd "$(dirname "$0")" && pwd)
found=$(gh run list --repo "$repository" --workflow release.yml --branch main --status success --limit 1 --json databaseId,headSha,createdAt \
  --jq '.[] | "\(.databaseId) \(.headSha) \(.createdAt[:10])"')
[ -n "$found" ] || { echo "release.yml has no green run on main" >&2; exit 1; }
read -r run commit day <<EOF
$found
EOF

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh run download "$run" --repo "$repository" --name release --dir "$work/built"
(cd "$work/built" && shasum -a 256 -c SHA256SUMS)
mkdir "$work/dist"
cp "$work"/built/everytest-*.tar.gz "$here/../../install.sh" "$here/../../install.ps1" "$work/dist"
"$here/sign.sh" --no-notarize "$work"/dist/everytest-macos-*.tar.gz
for archive in "$work"/dist/everytest-macos-*.tar.gz; do
  "$here/check-signature.sh" --no-notarize "$archive" "$work/built/$(basename "$archive")"
done
EVERYTEST_DIST="$work/dist" "$here/checksums.sh" >"$work/sums"
# The installers show this line.
about="This is a preview of commit $(printf %.8s "$commit") of $day, not a release: things will change."
{ echo "# $about"; cat "$work/sums"; } >"$work/dist/SHA256SUMS"
cat "$work/dist/SHA256SUMS"

# As a draft first: the old one is away only for the moment in which the new one takes its name.
gh release delete preview-next --repo "$repository" --yes 2>/dev/null || true
gh release create preview-next --repo "$repository" --draft --prerelease --latest=false --target "$commit" --title Preview \
  --notes "For testing. $about

macOS and Linux: \`curl -fsSL https://everytest.dev/install.sh | EVERYTEST_VERSION=preview sh\`

Windows, in PowerShell: \`\$env:EVERYTEST_VERSION = 'preview'; irm https://everytest.dev/install.ps1 | iex\`

Not in it yet: tests of web pages and terminals on Windows, and runs \`--on\` a machine with another system or processor than
yours. On a Mac, install it with the line above: macOS refuses programs from a browser that Apple has not checked.

Built from $commit by [this run](https://github.com/$repository/actions/runs/$run)." "$work"/dist/*
gh release delete preview --repo "$repository" --cleanup-tag --yes 2>/dev/null || true
gh release edit preview-next --repo "$repository" --tag preview --target "$commit" --draft=false --prerelease --latest=false
