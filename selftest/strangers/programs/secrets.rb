#!/usr/bin/env ruby
# Secrets from a JSON object ({"NAME":"value"}) encrypted with `openssl enc`.
require "json"
require "open3"

OPTIONS = [
  { name: "file", description: "The encrypted file, from the folder of the config. secrets.enc if not set" },
  { name: "keyEnv", description: "The environment variable with the key. VAULT_KEY if not set" },
]
ACTIONS = [{ name: "get", kind: "read", description: "The value of a secret" }]
SESSIONS = {}

def decrypt(session)
  key = session[:key_env]
  raise "set #{key} to the key of #{session[:file]}" if ENV[key].to_s.empty?
  raise "there is no file #{session[:file]}" unless File.file?(session[:file])
  out, _err, status = Open3.capture3("openssl", "enc", "-d", "-aes-256-cbc", "-pbkdf2", "-md", "sha256",
                                     "-pass", "env:#{key}", "-in", session[:file], binmode: true)
  raise "openssl cannot decrypt #{session[:file]}: is #{key} the right key?" unless status.success?
  values = begin
    JSON.parse(out.force_encoding("UTF-8"))
  rescue JSON::ParserError, EncodingError
    nil # the parser's message would quote the secrets
  end
  raise "#{session[:file]} does not decrypt to a JSON object: is #{key} the right key?" unless values.is_a?(Hash)
  values
end

def answer(request)
  params = request["params"] || {}
  case request["method"]
  when "hello"
    { name: "opensslvault", version: "1.0.0", protocol: 1, kinds: ["secrets"], options: OPTIONS, actions: ACTIONS }
  when "open"
    options = params["options"] || {}
    SESSIONS[request["id"]] = {
      file: File.expand_path(options["file"] || "secrets.enc", params["directory"] || Dir.pwd),
      key_env: options["keyEnv"] || "VAULT_KEY",
    }
    request["id"]
  when "close"
    SESSIONS.delete(request["session"])
    nil
  when "call"
    return [:unsupported, "no action #{request["action"]}"] unless request["action"] == "get"
    session = SESSIONS[request["session"]] or return [:closed, "the session is gone"]
    name = params["name"]
    values = decrypt(session)
    raise "no secret #{name} in #{session[:file]}" unless values[name].is_a?(String)
    values[name]
  end
end

$stdout.sync = true
$stdin.each_line do |line|
  request = JSON.parse(line)
  reply = begin
    result = answer(request)
    if result.is_a?(Array) && result.first.is_a?(Symbol)
      { error: { code: result[0].to_s, message: result[1] } }
    else
      { result: result }
    end
  rescue StandardError => error
    { error: { code: "invalid", message: error.message.lines.first.to_s.strip } }
  end
  puts JSON.generate({ id: request["id"] }.merge(reply))
end
