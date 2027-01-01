const http = require('node:http');

http.createServer((request, response) => {
  response.writeHead(200, { 'content-type': 'text/html' }).end('<label>Name <input></label><output></output><script>document.querySelector("input").oninput = ({ target }) => { document.querySelector("output").textContent = `Hello ${target.value}`; };</script>');
}).listen(4313);
