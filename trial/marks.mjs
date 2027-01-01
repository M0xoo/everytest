// usage: node marks.mjs <spec files...>: says when each statement of a test begins, for whatever tool runs it
import { readFileSync, writeFileSync } from 'node:fs';
for (const file of process.argv.slice(2)) {
  const lines = readFileSync(file, 'utf8').split('\n');
  let before = '';
  const marked = lines.map((line, at) => {
    const begins = /^\s+(const|await|fs\.|expect|formData|console)\b/.test(line) && /(;|\{)$/.test(before) && !/(where|data|include|select): \{$/.test(before);
    if (line.trim() && !/^\s*(\/\/|\*|\/\*)/.test(line)) before = line.trim();
    return begins ? line.replace(/^\s+/, (space) => `${space}mark(${at + 1}); `) : line;
  });
  writeFileSync(file, `${marked.join('\n')}\nimport { runInThisContext as inNodeItself } from 'node:vm';\nconst usageOfNode = inNodeItself("() => { const u = process.resourceUsage(), m = process.memoryUsage(); return [u.userCPUTime, u.systemCPUTime, u.minorPageFault, m.rss, m.arrayBuffers, m.heapUsed].join(',') }") as () => string;\nfunction mark(line: number) { const used = usageOfNode(); console.log('MARK ' + line + ' ' + Date.now() + ' ' + used); }\n`);
}
