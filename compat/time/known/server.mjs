// An app whose own delays are known: each page is the plain one and one delay, in milliseconds.
import { createServer } from 'node:http';

const button = '<button>Go</button><p>-</p>';
const onClick = (work) => `${button}<script>
  const done = () => (document.querySelector('p').textContent = 'done');
  document.querySelector('button').onclick = () => { ${work} };
</script>`;
const PAGES = {
  '/plain': [0, onClick('done()')],
  '/server': [200, onClick('done()')],
  '/timer': [0, onClick('setTimeout(done, 300)')],
  '/busy': [0, onClick('const until = performance.now() + 150; while (performance.now() < until); done()')],
  '/fetch': [0, onClick("fetch('/answer').then(done)")],
  '/late': [0, `<main></main><script>
    addEventListener('load', () => setTimeout(() => {
      document.querySelector('main').innerHTML = '${button}';
      document.querySelector('button').onclick = () => (document.querySelector('p').textContent = 'done');
    }, 120));
  </script>`],
  '/clock': [0, `${onClick('done()')}<i></i><script>setInterval(() => (document.querySelector('i').textContent = performance.now()), 50)</script>`],
  '/answer': [250, 'yes'],
};
createServer((request, response) => {
  const [delay, body] = PAGES[request.url] ?? [0, ''];
  setTimeout(() => response.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><link rel="icon" href="data:,">${body}`), delay);
}).listen(4411);
