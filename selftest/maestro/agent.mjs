// Stands in for an agent that looks at the picture: what it answers is known before.
import { readFileSync } from 'node:fs';

const [, , way] = process.argv;
const task = readFileSync(0, 'utf8');
const isPicture = readFileSync('screen.png').subarray(1, 4).toString() === 'PNG';
const answer = (said) => console.log(`I looked at the picture.\n\`\`\`json\n${JSON.stringify(said, null, 2)}\n\`\`\``);

if (!isPicture) throw new Error('there is no picture');
if (way === 'sleeps') setTimeout(Date, 3_600_000);
else if (way === 'mumbles') console.log('assertion: true\n{"holds": "yes", "defects": "none", "text": 1}');
else if (task.includes('The cart is empty')) answer(way === 'denies' ? { holds: false, why: 'it has one thing' } : { holds: true });
else if (task.includes('defects')) answer({ defects: way === 'finds' ? ['the button is cut off', 'no picture'] : [] });
else if (task.includes('the new total')) answer({ text: 'One thing' });
else answer({ text: way === 'misses' ? null : 'Empty' });
