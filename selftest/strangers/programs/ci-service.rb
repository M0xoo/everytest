# Stand-in for the company's CI service: POST /token gives a job its token.
require "socket"
require "json"
require "openssl"
require "base64"

def b64(text)
  Base64.urlsafe_encode64(text, padding: false)
end

key = ENV.fetch("CI_KEY")
server = TCPServer.new("127.0.0.1", Integer(ENV.fetch("CI_PORT", "0")))
$stdout.sync = true
puts server.addr[1]
loop do
  client = server.accept
  begin
    first = client.gets.to_s
    length = 0
    while (line = client.gets) && line != "\r\n"
      length = line.split(":", 2)[1].to_i if line.downcase.start_with?("content-length:")
    end
    if first.start_with?("POST /token ")
      asked = JSON.parse(client.read(length))
      claims = { iss: "acme-ci", aud: asked["audience"], exp: Time.now.to_i + 600,
                 repository: asked["repository"], repository_id: asked["repository_id"] }
      signed = "#{b64(JSON.generate(alg: "HS256", typ: "JWT"))}.#{b64(JSON.generate(claims))}"
      status, body = "200 OK", "#{signed}.#{b64(OpenSSL::HMAC.digest("SHA256", key, signed))}"
    else
      status, body = "404 Not Found", "no"
    end
  rescue JSON::ParserError
    status, body = "400 Bad Request", "not JSON"
  end
  client.print "HTTP/1.1 #{status}\r\nContent-Length: #{body.bytesize}\r\nConnection: close\r\n\r\n#{body}"
  client.close
end
