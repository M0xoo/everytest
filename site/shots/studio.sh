#!/bin/sh
# Takes the pictures of Studio, on a Mac: site/shots/studio.sh <folder for the PNG files>
# EVERYTEST is the everytest it runs. Studio draws its window into a file, after a real run of the tests in shop/.
set -eu
out=$(mkdir -p "$1" && cd "$1" && pwd)
cd "$(dirname "$0")/../.."
(cd studio && cargo build --locked)
project=$(mktemp -d)/tinmug
cp -R site/shots/shop "$project"
# The list of runs says on which branch each one was.
git init -q -b new-cart "$project"
git -C "$project" -c user.name=Tinmug -c user.email=shop@tinmug.example -c commit.gpgsign=false commit -q --allow-empty -m 'The cart asks for the order'
snap() {
  rm -rf "$project/.everytest"
  # Two runs from before the button got its new name, when all went well.
  for _ in 1 2; do (cd "$project" && env -u CI PHONE="$5" BUTTON='Place order' "$EVERYTEST" check --no-session); done
  # With CI set, runs are not kept, and no failed test waits.
  env -u CI PHONE="$5" EVERYTEST_SCENE="$project" studio/target/debug/everytest-studio --scene "$2" --theme "$3" --size "$4" --scale 2 --settle --snap "$out/$1-$3.png"
}
for theme in light dark; do
  snap studio-stopped steps "$theme" 1280x800 ''
  snap studio-runs runs "$theme" 1280x800 ''
  snap studio-code code "$theme" 1280x800 ''
  snap studio-terminal terminal "$theme" 1280x800 ''
  snap studio-narrow steps "$theme" 900x700 1
done
