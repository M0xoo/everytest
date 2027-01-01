POST http://127.0.0.1:4311/todos
Authorization: Bearer test-token
{ "title": "Read a book" }
HTTP 201
[Captures]
id: jsonpath "$.id"

DELETE http://127.0.0.1:4311/todos/{{id}}
Authorization: Bearer test-token
HTTP 204

GET http://127.0.0.1:4311/todos/{{id}}
Authorization: Bearer test-token
HTTP 404
