POST http://127.0.0.1:4311/todos
Authorization: Bearer test-token
{ "title": "Walk the dog" }
HTTP 201
[Captures]
id: jsonpath "$.id"

PATCH http://127.0.0.1:4311/todos/{{id}}
Authorization: Bearer test-token
{ "done": true }
HTTP 200

GET http://127.0.0.1:4311/todos/{{id}}
Authorization: Bearer test-token
HTTP 200
[Asserts]
jsonpath "$.id" == {{id}}
jsonpath "$.title" == "Walk the dog"
jsonpath "$.done" == true
