import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { withTerminal } from '@microsoft/tui-test/test';

// It takes colours by their number only: 1 is red, 2 is green.
// expectExitCode() only knows the commands of a shell, and says so of a program that runs by itself.
const using = (name, run) => () => withTerminal({ cols: 80, rows: 24, program: ['bash', `${process.env.PROGRAMS}/${name}.sh`] }, run);

describe('programs', { concurrency: Number(process.env.AT_ONCE) }, () => {
  test('answers a question', using('ask', async (terminal) => {
    await terminal.getByText('Name?').expect();
    await terminal.submit('Ada');
    await terminal.getByText('Hello Ada').expect();
    await terminal.waitExit();
    assert.equal((await terminal.state()).exited, 0);
  }));

  test('types a password that is not shown', using('secret', async (terminal) => {
    await terminal.getByText('Password:').expect();
    await terminal.submit('hunter2');
    await terminal.getByText('7 characters').expect();
    await terminal.getByText('hunter2').expect({ not: true });
  }));

  test('chooses from a menu', using('menu', async (terminal) => {
    await terminal.getByText('> Apple').expect();
    await terminal.press('Down', 'Down');
    await terminal.getByText('> Cherry').withStyle({ inverse: true }).expect();
    await terminal.press('Enter');
    await terminal.getByText('You chose Cherry').expect();
  }));

  test('goes back up in a menu', using('menu', async (terminal) => {
    await terminal.getByText('> Apple').expect();
    await terminal.press('Down');
    await terminal.getByText('> Banana').expect();
    await terminal.press('Up');
    await terminal.getByText('> Apple').expect();
    await terminal.press('Enter');
    await terminal.getByText('You chose Apple').expect();
  }));

  test('shows a failure in red', using('build', async (terminal) => {
    await terminal.getByText('compiled').withStyle({ foreground: '2' }).expect();
    await terminal.getByText('failed').withStyle({ foreground: '1' }).expect();
  }));

  test('says its exit code', using('build', async (terminal) => {
    await terminal.waitExit();
    assert.equal((await terminal.state()).exited, 3);
  }));

  test('follows the size of the window', using('size', async (terminal) => {
    await terminal.getByText('now 80 columns').expect();
    await terminal.resize(100, 24);
    await terminal.getByText('now 100 columns').expect();
  }));

  test('stops with control c', using('serve', async (terminal) => {
    await terminal.getByText('serving').expect();
    await terminal.press('Ctrl+C');
    await terminal.getByText('stopped').expect();
    await terminal.waitExit();
    assert.equal((await terminal.state()).exited, 130);
  }));
});
