// It picks a free port, and only its output says which.
import { createServer } from 'node:http';

const server = createServer((request, response) => response.end(process.env.GREETING));
setTimeout(() => server.listen(0, () => process.stdout.write(`\x1b[32mListening\x1b[0m on port ${server.address().port}, have fun`)), 500);
