import { test, type Desktop } from 'everytest';

// Each action once and twice, as in winappdriver.mjs. What it does is read from what the apps wrote, by ../effects.py.
const actions: Record<string, (desktop: Desktop, time: number) => Promise<unknown>> = {
  click: (desktop) => desktop.getByRole('checkbox', { name: 'Pinned' }).click(),
  'double click': (desktop) => desktop.getByText('Idea 3', { exact: true }).doubleTap(),
  'context menu': async (desktop) => {
    await desktop.getByText('Idea 3', { exact: true }).openMenu();
    await desktop.getByRole('menuitem', { name: 'Copy note' }).click();
  },
  choose: async (desktop, time) => {
    await desktop.getByRole('combobox').click();
    await desktop.getByRole('option', { name: ['Blue', 'Green'][time] }).click();
  },
  type: (desktop) => desktop.getByTestId('title').type('ab c'),
  fill: (desktop) => desktop.getByTestId('title').fill('Paint'),
  key: async (desktop) => {
    await desktop.getByTestId('title').type('ab');
    await desktop.press('Backspace');
  },
  slide: (desktop, time) => desktop.getByRole('slider').fill(['24', '8'][time]),
  menu: async (desktop) => {
    await desktop.menu('Edit', 'Delete All…');
    await desktop.getByRole('button', { name: 'OK', exact: true }).click();
  },
  scroll: (desktop, time) => desktop.getByText(['Idea 79', 'Idea 1'][time], { exact: true }).scrollIntoView(),
};
const run = (act: (typeof actions)[string], times: number) => async ({ desktop }: { desktop: Desktop }) => {
  for (let time = 0; time < times; time++) await act(desktop, time);
  // An app writes some of it down only after what it was asked for, and ends with the test.
  await new Promise((done) => setTimeout(done, 300));
};

for (const [name, act] of Object.entries(actions)) {
  test(`effect: ${name}, once`, run(act, 1));
  test(`effect: ${name}, twice`, run(act, 2));
}

test.describe('dragging', () => {
  test.use({ desktopOptions: { app: '../../../examples/desktop/windows/build/Workbench.exe' } });
  const drag = async (desktop: Desktop, time: number) => {
    if (!time) await desktop.getByRole('tab', { name: 'Tray' }).click();
    const card = await desktop.getByText('Card', { exact: true }).area();
    const middle = { x: (card.left + card.right) / 2, y: (card.top + card.bottom) / 2 };
    await desktop.drag({ from: middle, to: { x: middle.x + [0.25, -0.25][time], y: middle.y } });
  };
  test('effect: drag, once', run(drag, 1));
  test('effect: drag, twice', run(drag, 2));
});
