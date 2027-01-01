#!/usr/bin/env ruby
# Stand-in for the company's sign-in page. `?as=ada` says who is "signed in".
# Usage: SIGN_IN_KEY=... ruby page.rb PORT
require "json"
require "openssl"
require "socket"
require "uri"

KEY = ENV.fetch("SIGN_IN_KEY")
PEOPLE = { "ada" => ["7", "Ada"], "bob" => ["8", "Bob"] }
BACKS = %r{\Ahttp://127\.0\.0\.1:\d+/v1/signed-in/[\w-]+\z}

def part(data)
  [data].pack("m0").tr("+/", "-_").delete("=")
end

server = TCPServer.new("127.0.0.1", Integer(ARGV.fetch(0)))
loop do
  client = server.accept
  begin
    target = client.gets.to_s.split[1].to_s
    while (line = client.gets) && line != "\r\n"; end
    query = URI.decode_www_form(URI.parse(target).query.to_s).to_h
    id, name = PEOPLE[query["as"]]
    if id && query["back"] =~ BACKS
      body = { sub: id, name: name, state: query["state"], aud: query["back"], exp: Time.now.to_i + 60 }
      signed = "#{part(JSON.generate(alg: "HS256", typ: "JWT"))}.#{part(JSON.generate(body))}"
      token = "#{signed}.#{part(OpenSSL::HMAC.digest("SHA256", KEY, signed))}"
      to = "#{query["back"]}?#{URI.encode_www_form(state: query["state"], token: token)}"
      client.write("HTTP/1.1 302 Found\r\nLocation: #{to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    else
      client.write("HTTP/1.1 403 Forbidden\r\nContent-Length: 14\r\nConnection: close\r\n\r\nNot signed in\n")
    end
  rescue StandardError => e
    warn e.message
  ensure
    client.close
  end
end
