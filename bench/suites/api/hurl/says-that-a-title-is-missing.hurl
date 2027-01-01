POST http://127.0.0.1:4311/todos
Authorization: Bearer test-token
{}
HTTP 422
[Asserts]
jsonpath "$.error" == "title is missing"
