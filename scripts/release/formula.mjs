// Writes the formula for a Homebrew tap to everytest.rb, from SHA256SUMS, in target/dist or in $EVERYTEST_DIST.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { root, version } from './workspace.mjs';

const dist = process.env.EVERYTEST_DIST ?? join(root, 'target/dist');
const release = version();
const sums = Object.fromEntries(
  readFileSync(join(dist, 'SHA256SUMS'), 'utf8').trim().split('\n').map((line) => line.split(/\s+/).reverse()),
);
const block = (system, processor, name) => {
  const file = `everytest-${name}.tar.gz`;
  if (!sums[file]) throw new Error(`SHA256SUMS does not list ${file}`);
  return `  on_${system} do
    on_${processor} do
      url "https://github.com/M0xoo/everytest/releases/download/v${release}/${file}"
      sha256 "${sums[file]}"
    end
  end`;
};
writeFileSync(
  join(dist, 'everytest.rb'),
  `class Everytest < Formula
  desc "Test runner for browsers, phones and terminals that runs Playwright test files"
  homepage "https://everytest.dev"
  version "${release}"
  license "Apache-2.0"

${[block('macos', 'arm', 'macos-arm64'), block('macos', 'intel', 'macos-x86_64'), block('linux', 'arm', 'linux-arm64'), block('linux', 'intel', 'linux-x86_64')].join('\n\n')}

  def install
    bin.install Dir["everytest*"]
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/everytest --version")
  end
end
`,
);
