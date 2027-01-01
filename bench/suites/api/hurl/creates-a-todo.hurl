POST http://127.0.0.1:4311/todos
Authorization: Bearer test-token
{ "title": "Buy milk" }
HTTP 201
[Asserts]
jsonpath "$.id" isInteger
jsonpath "$.title" == "Buy milk"
jsonpath "$.done" == false
