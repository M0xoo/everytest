#!/usr/bin/env ruby
# A way to sign in to `everytest server`: a page of the company signs a JWT (HS256).
require "json"
require "openssl"
require "securerandom"
require "uri"

class Failure < StandardError
  attr_reader :code
  def initialize(code, message)
    super(message)
    @code = code
  end
end

OPTIONS = [
  { name: "page", description: "The page that knows people and signs tokens" },
  { name: "key", description: "The HS256 key that the page signs with" },
]
ACTIONS = [
  { name: "begin", description: "Where the browser has to go" },
  { name: "finish", description: "Who came back" },
]
SESSIONS = {}

def refuse(message)
  raise Failure.new("invalid", message)
end

def decode(part)
  refuse("The token is not a JWT") unless part =~ /\A[A-Za-z0-9_-]*\z/
  (part.tr("-_", "+/") + "=" * (-part.length % 4)).unpack1("m0")
rescue ArgumentError
  refuse("The token is not a JWT")
end

def same?(a, b)
  a.bytesize == b.bytesize &&
    a.bytes.zip(b.bytes).reduce(0) { |all, (x, y)| all | (x ^ y) }.zero?
end

def object(text)
  value = JSON.parse(text.force_encoding("UTF-8"))
  value.is_a?(Hash) ? value : refuse("The token is not a JWT")
rescue JSON::ParserError, EncodingError
  refuse("The token is not a JWT")
end

def claims(token, key)
  parts = token.to_s.split(".", -1)
  refuse("Nobody is signed in: there is no token") unless parts.length == 3
  # The algorithm is fixed here. The header may not choose another one.
  header = object(decode(parts[0]))
  refuse("The token is not signed with HS256") unless header["alg"] == "HS256" && !header.key?("crit")
  wanted = OpenSSL::HMAC.digest("SHA256", key, "#{parts[0]}.#{parts[1]}")
  refuse("The signature of the token is wrong") unless same?(wanted, decode(parts[2]))
  object(decode(parts[1]))
end

def begin_sign_in(options, params)
  state = params["state"].to_s
  page = URI.parse(options["page"])
  query = URI.decode_www_form(page.query.to_s) + [["back", params["back"]], ["state", state]]
  page.query = URI.encode_www_form(query)
  { url: page.to_s, kept: state }
end

def finish_sign_in(options, params)
  query = params["query"] || {}
  kept = params["kept"].to_s
  refuse("This sign-in was not started here") if kept.empty? || query["state"] != kept
  said = claims(query["token"], options["key"])
  now = Time.now.to_i
  refuse("The token has expired") unless said["exp"].is_a?(Numeric) && said["exp"] > now
  refuse("The token is not valid yet") if said["nbf"].is_a?(Numeric) && said["nbf"] > now + 60
  refuse("The token is for another sign-in") unless said["state"] == kept
  refuse("The token is for another server") unless said["aud"] == params["back"]
  id, name = said.values_at("sub", "name")
  refuse("The token does not say who you are") unless id.is_a?(String) && !id.empty?
  { id: id, name: name.is_a?(String) && !name.empty? ? name : id }
end

def answer(request)
  params = request["params"] || {}
  case request["method"]
  when "hello"
    { name: "jwt", version: "1.0.0", protocol: 1, kinds: ["sign-in"], options: OPTIONS, actions: ACTIONS }
  when "open"
    options = params["options"] || {}
    refuse("`page` has to be an http or https address") unless options["page"].to_s =~ %r{\Ahttps?://\S+\z}
    refuse("`key` has to be there") unless options["key"].is_a?(String) && !options["key"].empty?
    SESSIONS[request["id"]] = options
    request["id"]
  when "call"
    options = SESSIONS[request["session"]] or raise Failure.new("closed", "The session is gone")
    case request["action"]
    when "begin" then begin_sign_in(options, params)
    when "finish" then finish_sign_in(options, params)
    else raise Failure.new("unsupported", "No action #{request["action"]}")
    end
  when "close"
    SESSIONS.delete(request["session"])
    nil
  end
end

$stdout.sync = true
$stdin.each_line do |line|
  request = JSON.parse(line)
  reply = begin
    { result: answer(request) }
  rescue Failure => e
    { error: { code: e.code, message: e.message } }
  rescue StandardError => e
    warn "#{e.class}: #{e.message}"
    { error: { code: "internal", message: "The sign-in failed" } }
  end
  puts JSON.generate({ id: request["id"] }.merge(reply))
  break if request["method"] == "shutdown"
end
