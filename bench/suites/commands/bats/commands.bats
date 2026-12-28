bats_require_minimum_version 1.5.0

setup() {
  export TODO_FILE="$BATS_TEST_TMPDIR/todos"
}

@test "adds a todo" {
  run todo add "Buy milk"
  [ "$status" -eq 0 ]
  [ "$output" = "added 1" ]
}

@test "lists what was added" {
  todo add "Buy milk"
  todo add "Walk the dog"
  run todo list
  [ "$output" = $'Buy milk\nWalk the dog' ]
}

@test "reads todos from its input" {
  run todo import <<< $'Buy milk\nWalk the dog\nRead a book'
  [ "$output" = "now 3" ]
}

@test "says that a title is missing" {
  run todo add
  [ "$status" -eq 2 ]
  [[ "$output" == *"title is missing"* ]]
}

@test "keeps its output apart from its errors" {
  run --separate-stderr todo show nothing
  [ "$status" -eq 1 ]
  [ "$output" = "looking for nothing" ]
  [ "$stderr" = "no todo nothing" ]
}

@test "writes a file" {
  todo add "Buy milk"
  run todo export "$BATS_TEST_TMPDIR/exported"
  [ "$status" -eq 0 ]
  [ "$(cat "$BATS_TEST_TMPDIR/exported")" = "Buy milk" ]
}

@test "reads a variable" {
  TODO_USER=Ada run todo hello
  [ "$output" = "Hello, Ada" ]
}

@test "works through a pipe" {
  todo import <<< $'b\nc\na'
  run bash -c 'todo list | sort -r | head -1'
  [ "$output" = c ]
}
