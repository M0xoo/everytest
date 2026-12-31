#!/usr/bin/env ruby
# A way in for the jobs of our own CI service: HS256 tokens that name the repository.
require "json"
require "openssl"
require "base64"

OPTIONS = [
  { name: "key", description: "The key that the service signs with" },
  { name: "issuer", description: "What `iss` of a token has to be, if set" },
]
ACTIONS = [{ name: "check", description: "Which repository a job belongs to" }]
SESSIONS = {}

class Failure < StandardError
  attr_reader :code
  def initialize(code, message)
    super(message)
    @code = code
  end
end

def invalid(message)
  raise Failure.new("invalid", message)
end

def decode(part)
  invalid("the token is not a JWT") unless part =~ /\A[A-Za-z0-9_-]*\z/
  Base64.urlsafe_decode64(part + "=" * (-part.length % 4))
rescue ArgumentError
  invalid("the token is not a JWT")
end

def object(part)
  value = JSON.parse(decode(part))
  invalid("the token is not a JWT") unless value.is_a?(Hash)
  value
rescue JSON::ParserError
  invalid("the token is not a JWT")
end

def same?(a, b)
  return false unless a.bytesize == b.bytesize
  a.bytes.zip(b.bytes).reduce(0) { |sum, (x, y)| sum | (x ^ y) }.zero?
end

def text?(value)
  value.is_a?(String) && !value.empty?
end

def check(options, params)
  token = params["token"]
  invalid("there is no token") unless text?(token)
  parts = token.split(".", -1)
  invalid("the token is not a JWT") unless parts.length == 3
  header = object(parts[0])
  invalid("the token is not signed with HS256") unless header["alg"] == "HS256" && !header.key?("crit")
  signature = OpenSSL::HMAC.digest("SHA256", options["key"], "#{parts[0]}.#{parts[1]}")
  invalid("the signature of the token is wrong") unless same?(signature, decode(parts[2]))

  claims = object(parts[1])
  now = Time.now.to_i
  invalid("the token does not say when it ends") unless claims["exp"].is_a?(Numeric)
  invalid("the token is too old") unless now < claims["exp"]
  invalid("the token is not valid yet") if claims["nbf"].is_a?(Numeric) && claims["nbf"] > now + 30
  audience = params["audience"]
  invalid("the token was not made for this server") unless text?(audience) && Array(claims["aud"]).include?(audience)
  invalid("the token is from another service") if options["issuer"] && claims["iss"] != options["issuer"]
  unless text?(claims["repository"]) && text?(claims["repository_id"])
    invalid("the token does not name a repository and its id")
  end
  { repository: claims["repository"], id: claims["repository_id"] }
end

def answer(request)
  params = request["params"] || {}
  case request["method"]
  when "hello"
    { name: "acmeci", version: "1.0.0", protocol: 1, kinds: ["ci"], options: OPTIONS, actions: ACTIONS }
  when "open"
    options = params["options"] || {}
    invalid("set `key` to the key that the service signs with") unless text?(options["key"])
    SESSIONS[request["id"]] = options
    request["id"]
  when "call"
    raise Failure.new("unsupported", "no action #{request["action"]}") unless request["action"] == "check"
    options = SESSIONS[request["session"]] or raise Failure.new("closed", "the session is gone")
    check(options, params)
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
  rescue Failure => error
    { error: { code: error.code, message: error.message } }
  rescue StandardError => error
    warn "#{error.class}: #{error.message}"
    { error: { code: "internal", message: "the plugin failed: #{error.class}" } }
  end
  puts JSON.generate({ id: request["id"], **reply })
  break if request["method"] == "shutdown"
end
