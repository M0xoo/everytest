# Releasing

1. In a pull request, set `version` in `Cargo.toml` (`[workspace.package]`), run `cargo update --workspace`, and rename
   `## [Unreleased]` in `CHANGELOG.md` to `## [0.1.0] - 2027-01-15`, with a new `## [Unreleased]` above it.
2. Merge it. Pull requests do not run everything on a Mac, so the newest nightly run on `main` has to be green in every
   workflow: `scripts/release/nightly.sh` tells, and publish.yml stops if one is not. Then push the tag:
   `git tag v0.1.0 && git push origin v0.1.0`.
   [release.yml](../../.github/workflows/release.yml) builds, packs and tries everything and leaves a draft of the release, in
   which the Mac programs are not signed yet.
3. On a Mac with our Developer ID in its keychain, from the source of the tag:
   `NOTARY_PROFILE=everytest scripts/release/sign-draft.sh v0.1.0`. It signs the Mac programs of that run, has Apple notarize
   them and puts them into the draft. It builds nothing and takes a minute or so. [sign.sh](sign.sh) says how it chooses the
   certificate and how else to name the key for the notarization.
4. `gh workflow run publish.yml --ref v0.1.0`. [publish.yml](../../.github/workflows/publish.yml) checks that the Mac programs
   are signed by us, notarized and otherwise what was built. Then it publishes to npm, the release on GitHub, and the site.

With the secrets that `release.yml` names, it does steps 3 and 4 itself. Started by hand it is a rehearsal: it builds, packs and
tries everything but makes no draft, on Linux and, unless you switch them off, on Macs. With Macs it then starts `publish.yml`
on the same branch, which goes through all of its steps but sends nothing: programs signed without a certificate, which its
check must refuse, `npm publish --dry-run`, and the site, built only.

A new certificate needs its SHA-1 in [check-signature.sh](check-signature.sh).

### The first release

Its pull request also removes what says that there is none yet, and lets the start page of the site show the installer:
`grep -rnE 'release is on its way|no release yet|Until the release' README.md CHANGELOG.md site/src site/docs install.sh install.ps1`.
In the two installers, `preview` becomes `latest`.

npm trusts a workflow only for a package that exists. So the job `npm` of `publish.yml` stops the first time, with everything else done and
the release on GitHub still a draft. Publish one of the programs yourself, let npm trust the workflow, and start the job again,
which publishes the rest. An unused trust ends after 48 hours, so do not set it up earlier. It needs npm 11.15 or newer.

```sh
run=$(gh run list --workflow publish.yml --limit 1 --json databaseId --jq '.[0].databaseId')
gh run download "$run" --name release --dir release
npm login
npm publish release/npm/everytest-0.1.0-darwin-arm64.tgz --access public --tag darwin-arm64
npm trust github everytest --file publish.yml --repo M0xoo/everytest --env npm --allow-publish
gh run rerun "$run" --failed
```

## A preview

`scripts/release/preview.sh` puts what the newest green run of `release.yml` on `main` built on GitHub, as the pre-release
`preview`, in place of the one before. It signs the Mac programs but does not have them notarized: `curl` does not ask for that, a
browser does. Start that run with `gh workflow run release.yml`. `EVERYTEST_VERSION=preview` installs it.

## On your own Mac

It needs [zig](https://ziglang.org) and [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) for the Linux programs.

```sh
for system in macos-arm64 macos-x86_64 linux-arm64 linux-x86_64; do scripts/release/build.sh $system; done
NOTARY_PROFILE=everytest scripts/release/sign.sh target/dist/everytest-macos-*.tar.gz
for archive in target/dist/everytest-macos-*.tar.gz; do scripts/release/check-signature.sh $archive; done
scripts/release/checksums.sh
node scripts/release/formula.mjs
(cd npm && npm ci --ignore-scripts) && node npm/build.mjs && (cd npm && npm test)
(cd selftest/install && ../../target/dist/everytest-macos-arm64/everytest check)
```

`NOTARY_PROFILE` is a name that `xcrun notarytool store-credentials` saved. `sign.sh --no-notarize` only signs.

## What is in a release

- `everytest-<system>.tar.gz`: `everytest` and the plugins that work there. A plugin that works only on some systems says so in
  its `Cargo.toml`: `[package.metadata.everytest]`, `systems = ["macos"]`.
- `everytest-studio-<system>.tar.gz`: [Studio](../../studio), which `studio.sh <system>` builds: an app for a Mac, and a program
  with its icon and its entry for the menu for Linux.
- `install.sh` and, for Windows, `install.ps1`, which the site also serves, at https://everytest.dev/install.sh and
  https://everytest.dev/install.ps1: `site/build.mjs` copies those in this repository.
- `SHA256SUMS`, which `install.sh` checks, and `everytest.rb`, a formula for a Homebrew tap.
- On npm, `everytest`, and one version of it per system (`0.1.0-darwin-arm64`) with the program for that system.

Another system is a line in `systems` of [workspace.mjs](workspace.mjs), in `build.sh` and in `publish.yml`.
A plugin that does not work on Windows yet says so in the same way; the archive for Windows leaves it out. `install.ps1` is
`install.sh` for PowerShell.
