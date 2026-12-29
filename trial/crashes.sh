set -u
sw_vers; csrutil status; nvram boot-args 2>/dev/null
cd "$RUNNER_TEMP"
clang "$GITHUB_WORKSPACE/trial/crashes.c" -o crashes || exit 1
clang "$GITHUB_WORKSPACE/trial/aborts.c" -o plain
cp plain hardened; codesign --force --sign - -o runtime hardened
cp plain unsigned; codesign --remove-signature unsigned
apps=$GITHUB_WORKSPACE/examples/desktop/app/build
perl -e 'alarm 200; exec @ARGV' ./crashes "$PWD/plain" "$PWD/hardened" "$apps/Notes.app/Contents/MacOS/Notes" /System/Applications/Calculator.app/Contents/MacOS/Calculator
sleep 5; ls -t ~/Library/Logs/DiagnosticReports | head -20
