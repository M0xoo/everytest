// A plugin that tells pull requests in a folder: told.log has what it was asked, one JSON object in each line, and comments.json
// what the service has then. While there is a file `slow`, an answer takes until it is gone. What `answers.json` has comes instead
// of an answer, one after the other: the code of an error, or "lost", where the service has heard it and nobody is told so.
import { appendFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as pause } from 'node:timers/promises';

let folder;
const file = name => join(folder, name);
const read = (name, other) => (existsSync(file(name)) ? JSON.parse(readFileSync(file(name), 'utf8')) : other);

async function tell({ repository, id, pull, project, message, kept }) {
  appendFileSync(file('told.log'), `${JSON.stringify({ repository, id, pull, project, run: message.run.id, type: message.type, kept })}\n`);
  while (existsSync(file('slow'))) await pause(20);
  const [answer, ...others] = read('answers.json', []);
  writeFileSync(file('answers.json'), JSON.stringify(others));
  if (answer && answer !== 'lost') throw Object.assign(new Error(`the service says ${answer}`), { code: answer });
  const comments = read('comments.json', []);
  const own = comments.find(comment => (kept ? comment.number === kept.comment : comment.pull === pull && comment.project === project));
  const comment = own ?? { number: comments.length + 1, pull, project };
  comment.says = `${message.type} ${message.run.id}`;
  writeFileSync(file('comments.json'), JSON.stringify(own ? comments : [...comments, comment]));
  if (answer === 'lost') throw Object.assign(new Error('no answer'), { code: 'internal' });
  return { kept: { comment: comment.number } };
}

const methods = {
  hello: () => ({ name: 'news', version: '1.0.0', protocol: 1, kinds: ['news'], actions: [] }),
  open({ directory, options }) {
    folder = options.place ?? directory;
    return 1;
  },
  call: (params, action) => ({ tell })[action](params),
  close: () => null,
};

createInterface({ input: process.stdin }).on('line', async line => {
  const { id, method, action, params } = JSON.parse(line);
  let said;
  try {
    said = { id, result: await methods[method](params, action) };
  } catch (error) {
    said = { id, error: { code: error.code ?? 'internal', message: error.message } };
  }
  process.stdout.write(`${JSON.stringify(said)}\n`);
});
