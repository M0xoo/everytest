#!/usr/bin/env ruby
# frozen_string_literal: true

# A page for EveryTest Studio with the tests the team has put aside, kept in a
# text file of the project: one test per line, then the reason and who did it,
# separated by tabs.

require 'etc'
require 'json'

$stdout.sync = true

DEFAULT_FILE = 'quarantine.txt'
HEADER = "# test\treason\twho\n"

class Failure < StandardError
  attr_reader :code

  def initialize(code, message)
    super(message)
    @code = code
  end
end

# What goes into one column of one line.
def clean(text)
  text.to_s.scrub.gsub(/\e\[[0-9;]*m/, '').gsub(/[\t\r\n]+/, ' ').strip
end

# A test is its file and titles. The line moves when the file is edited.
def key_of(test)
  name = clean([test['file'], *test['titles']].compact.join(' › '))
  raise Failure.new('invalid', 'The test has neither a file nor a title') if name.empty?

  name
end

class Session
  attr_reader :presses

  def initialize(params)
    options = params['options'] || {}
    @file = options['file'].to_s.empty? ? DEFAULT_FILE : options['file'].to_s
    @directory = params['directory']
    @presses = {}
  end

  def path
    return @file if @file.start_with?("/")
    unless @directory
      raise Failure.new('invalid', "Open the project on this computer: #{@file} is a file of the project")
    end

    File.join(@directory, @file)
  end

  def lines
    File.exist?(path) ? File.readlines(path, encoding: 'UTF-8').map(&:scrub) : []
  rescue SystemCallError => e
    raise Failure.new('invalid', clean("Cannot read #{@file}: #{e.message}"))
  end

  def entry(line)
    return nil if line.strip.empty? || line.start_with?('#')

    test, reason, who = line.chomp.split("\t", 3)
    { test: test.to_s.strip, reason: reason.to_s.strip, who: who.to_s.strip }
  end

  def entries
    lines.map { |line| entry(line) }.compact
  end

  def find(key)
    entries.find { |found| found[:test] == key }
  end

  def save(all)
    draft = "#{path}.#{Process.pid}.tmp"
    File.write(draft, all.join)
    File.rename(draft, path)
  rescue SystemCallError => e
    raise Failure.new('invalid', clean("Cannot write #{@file}: #{e.message}"))
  end

  def put_aside(key, reason)
    return "#{key} is put aside already" if find(key)

    all = lines
    all = [HEADER] if all.empty?
    all[-1] = "#{all[-1]}\n" unless all[-1].end_with?("\n")
    save(all + ["#{key}\t#{reason}\t#{myself}\n"])
    "#{key} is put aside"
  end

  def take_back(key)
    return "#{key} was not put aside" unless find(key)

    save(lines.reject { |line| entry(line)&.fetch(:test) == key })
    "#{key} is taken back"
  end

  def myself
    name = ENV['USER'].to_s.empty? ? Etc.getlogin : ENV['USER']
    name.to_s.empty? ? 'unknown' : clean(name)
  end
end

def sentence(text, tone = nil)
  { block: 'sentence', text: text, tone: tone }.compact
end

def by(found)
  who = found[:who].empty? ? 'somebody' : found[:who]
  reason = found[:reason].empty? ? 'no reason given' : found[:reason]
  "by #{who}: #{reason}"
end

def page(session, params)
  raise Failure.new('invalid', "There is no page #{params['page']}") unless params['page'] == 'quarantine'

  all = session.entries
  count = case all.size
          when 0 then 'No test is put aside.'
          when 1 then '1 test is put aside.'
          else "#{all.size} tests are put aside."
          end
  blocks = [sentence(count)]
  unless all.empty?
    rows = all.map { |found| { text: found[:test], more: by(found), tone: 'doubt' } }
    blocks << { block: 'list', title: 'Put aside', rows: rows }
  end
  { again: 5, blocks: blocks }
end

def about(session, params)
  test = params['test']
  return { blocks: [] } unless test

  found = session.find(key_of(test))
  if found
    { blocks: [sentence("Put aside #{by(found)}", 'doubt'),
               { block: 'action', id: 'back', name: 'Take it back' }] }
  elsif test['status'] == 'failed'
    { blocks: [sentence('Not put aside.'),
               { block: 'action', id: 'aside', name: 'Put it aside' }] }
  else
    { blocks: [] }
  end
end

def act(session, params)
  press = params['press']
  return session.presses[press] if press && session.presses.key?(press)

  button = params['action']
  raise Failure.new('unsupported', "There is no button #{button}") unless %w[aside back].include?(button)

  test = params.dig('about', 'test')
  raise Failure.new('invalid', 'Press this next to a test') unless test

  key = key_of(test)
  said = if button == 'aside'
           error = clean(test['error'].to_s.lines.first)
           session.put_aside(key, error.empty? ? 'put aside in Studio' : "failed: #{error[0, 200]}")
         else
           session.take_back(key)
         end
  answer = { said: said }
  session.presses[press] = answer if press
  answer
end

HELLO = {
  name: 'quarantine', version: '1.0.0', protocol: 1, kinds: ['studio'], actions: [],
  options: [{ name: 'file', description: "The text file with the tests put aside (#{DEFAULT_FILE})" }]
}.freeze

sessions = {}
last = 0

$stdin.each_line do |line|
  request = nil
  begin
    request = JSON.parse(line)
    params = request['params'] || {}
    result = case request['method']
             when 'hello' then HELLO
             when 'open'
               sessions[last += 1] = Session.new(params)
               last
             when 'call'
               session = sessions[request['session']] or raise Failure.new('closed', 'The session is gone')
               case request['action']
               when 'pages' then { pages: [{ id: 'quarantine', name: 'Quarantine' }] }
               when 'page' then page(session, params)
               when 'about' then about(session, params)
               when 'act' then act(session, params)
               else raise Failure.new('unsupported', "There is no action #{request['action']}")
               end
             when 'close'
               sessions.delete(request['session'])
               nil
             end
    puts JSON.generate(id: request['id'], result: result)
    break if request['method'] == 'shutdown'
  rescue Failure => e
    puts JSON.generate(id: request['id'], error: { code: e.code, message: e.message })
  rescue StandardError => e
    warn e.full_message
    puts JSON.generate(id: request && request['id'], error: { code: 'internal', message: clean(e.message) })
  end
end
