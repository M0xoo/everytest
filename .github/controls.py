"""Takes out one protection at a time. The test named with it has to fail then."""
import pathlib, re, subprocess, sys
place = pathlib.Path('plugins/terminal/src/pty/windows.rs')
whole = place.read_text(encoding='utf-8')
controls = [
    ('Control+C stays ignored', r'SetConsoleCtrlHandler\(None, false\)\?;', '', 'programs_can_be_interrupted_whoever_started_us'),
    ('the terminal is not closed at the end', r'if self\.group\.is_empty\(\) \{', 'if false {', 'keeps_all_that_was_printed_and_the_exit_code'),
    ('the terminal is closed although others go on', r'if self\.group\.is_empty\(\) \{', 'if true {', 'programs_in_the_background_go_on'),
    ('the job does not end with us', r'group\.end_with_us\(\)\?;', '', 'nothing_outlives_a_plugin_that_is_killed'),
    ('the program is not in the job', r'attributes\.add\(PROC_THREAD_ATTRIBUTE_JOB_LIST[^;]*;', '', 'ends_a_program_with_all_that_it_started'),
]
for name, pattern, instead, test in [('nothing', None, None, None)] + controls:
    text = whole
    if pattern:
        text, count = re.subn(pattern, instead, whole)
        assert count == 1, name
    place.write_text(text, encoding='utf-8')
    command = ['cargo', 'test', '--locked', '-p', 'everytest-terminal', '--test', 'runs_on_windows', '--', '--test-threads=2']
    try:
        done = subprocess.run(command + ([test] if test else []), capture_output=True, text=True, encoding='utf-8', errors='replace', timeout=120)
        said = done.stdout + done.stderr
        built = 'test result:' in said
        verdict = 'NOT BUILT' if not built else 'passes' if done.returncode == 0 else 'fails'
    except subprocess.TimeoutExpired:
        said, verdict = '', 'never ends'
    print(f'== {name}: {test or "all tests"}: {verdict}', flush=True)
    print('\n'.join(said.splitlines()[-25:]) if verdict in ('NOT BUILT', 'fails') else '', flush=True)
place.write_text(whole, encoding='utf-8')
