import { test, expect } from 'everytest';

// The press leaves a part on the home screen whose process ends, and iOS says nothing of the whole screen then.
test('the home screen can be read after a long press on the status bar', async ({ ios }) => {
  await ios.tapAt({ x: 0.5, y: 0.01, held: 3_000 });
  await ios.launch({ package: 'com.apple.Preferences', stop: true });
  await ios.launch({ package: 'com.apple.springboard', stop: false });
  await expect(ios.getByText('Safari')).toBeVisible();
});
