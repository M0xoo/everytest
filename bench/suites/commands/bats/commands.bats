bats_require_minimum_version 1.5.0

@test "counts the lines" {
  run bash -c 'seq 1 100 | wc -l'
  [ "$status" -eq 0 ]
  [ "$output" = 100 ]
}

@test "sorts what it is given" {
  run sort -n <<< $'10\n9\n1'
  [ "$output" = $'1\n9\n10' ]
}

@test "says what is wrong" {
  run ls /nowhere
  [ "$status" -eq 2 ]
  [[ "$output" == *"No such file or directory"* ]]
}

@test "keeps its output apart from its errors" {
  run --separate-stderr bash -c 'echo out; echo err >&2'
  [ "$status" -eq 0 ]
  [ "$output" = out ]
  [ "$stderr" = err ]
}

@test "writes a file" {
  run bash -c "printf 'a\nb\n' | tee '$BATS_TEST_TMPDIR/list'"
  [ "$status" -eq 0 ]
  [ "$(cat "$BATS_TEST_TMPDIR/list")" = $'a\nb' ]
}

@test "reads a variable" {
  GREETING=Hello run bash -c 'echo "$GREETING, Ada"'
  [ "$output" = "Hello, Ada" ]
}

@test "finds nothing" {
  run bash -c "printf 'a\nb\n' | grep c"
  [ "$status" -eq 1 ]
  [ -z "$output" ]
}

@test "works through a pipe" {
  run bash -c "printf 'b a c a' | tr ' ' '\n' | sort | uniq -c | sort -rn | head -1"
  [ "$(echo $output)" = "2 a" ]
}
