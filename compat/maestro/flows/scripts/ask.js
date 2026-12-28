const headers = { 'Content-Type': 'application/json', 'X-Own': 'yes' };

function send(address, content) {
  return http.post(address, { headers, body: JSON.stringify(content) });
}

const response = send(ADDRESS + '/echo', { name: NAME });
output.status = response.status;
output.ok = response.ok;
output.answer = json(response.body);
output.missing = http.get(`${ADDRESS}/missing`).status;
console.log('asked ' + ADDRESS);
