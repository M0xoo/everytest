// What a task or a command leaves for the comparison.
const { appendFileSync } = require('node:fs');

exports.leave = (test, value) => appendFileSync(process.env.EFFECTS, `${JSON.stringify({ for: test, node: value })}\n`);
if (require.main === module) exports.leave(...process.argv.slice(2));
