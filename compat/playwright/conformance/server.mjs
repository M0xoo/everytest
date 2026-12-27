import { createServer } from 'node:http';

const page = (body) => `<!doctype html><title>Conformance</title><body>${body}`;
const PAGES = {
  '/': page('<h1>Home</h1><a href="/form">Form</a><p id="late"></p><script>setTimeout(() => (late.textContent = "arrived"), 150)</script>'),
  '/form': page(`<form onsubmit="event.preventDefault(); done.textContent = 'Hello ' + who.value + (agree.checked ? '!' : '?')">
    <label>Name <input id="who"></label><label><input type="checkbox" id="agree"> Agree</label>
    <label>Colour <select id="colour"><option>Red</option><option value="b">Blue</option></select></label>
    <button>Send</button><button type="button" disabled>Never</button></form><p id="done" role="status"></p>
    <ul><li>One</li><li>Two</li><li hidden>Three</li></ul>`),
  '/cookie': page('<p id="seen"></p><script>seen.textContent = document.cookie || "none"; document.cookie = "visited=yes"</script>'),
};
createServer((request, response) => {
  const body = PAGES[request.url];
  response.writeHead(body ? 200 : 404, { 'content-type': 'text/html' }).end(body ?? page('Not found'));
}).listen(4197, '127.0.0.1');
