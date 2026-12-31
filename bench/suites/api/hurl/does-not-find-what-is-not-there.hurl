GET http://127.0.0.1:4311/todos/999999
Authorization: Bearer test-token
HTTP 404
[Asserts]
jsonpath "$.error" == "no such todo"
