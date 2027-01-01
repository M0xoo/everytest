GET http://127.0.0.1:4311/health
HTTP 200
[Asserts]
header "Content-Type" == "application/json"
