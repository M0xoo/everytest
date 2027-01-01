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
  writeFileSync(file, `${marked.join('\n')}\nimport { runInThisContext as inNodeItself } from 'node:vm';\nconst usageOfNode = inNodeItself("() => { if (process.env.SPEED_GC && !globalThis.speedGc) { globalThis.speedGc = true; process.getBuiltinModule('node:v8').setFlagsFromString('--trace-gc'); } const dir = process.env.SPEED_PROFILE; if (dir) { const g = globalThis; if (!g.speedSession) { const { Session } = process.getBuiltinModule('node:inspector'); g.speedSession = new Session(); g.speedSession.connect(); g.speedSession.post('Profiler.enable'); g.speedSession.post('Profiler.setSamplingInterval', { interval: 500 }); g.speedSession.post('Profiler.start'); g.speedMarks = 0; } if (++g.speedMarks % 30 === 0) { g.speedSession.post('Profiler.stop', (e, r) => process.getBuiltinModule('node:fs').writeFileSync(dir + '/' + process.argv[1].split('/').pop() + '-' + process.pid + '-' + g.speedMarks + '.cpuprofile', JSON.stringify(r.profile))); g.speedSession.post('Profiler.start'); } } const u = process.resourceUsage(), m = process.memoryUsage(); return [u.userCPUTime, u.systemCPUTime, u.minorPageFault, m.rss, m.arrayBuffers, m.heapUsed].join(',') }") as () => string;\nfunction mark(line: number) { const used = usageOfNode(); console.log('MARK ' + line + ' ' + Date.now() + ' ' + used); }\n`);
}
