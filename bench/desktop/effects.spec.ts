import { test, type Desktop } from 'everytest';

// Each action once and twice, as in mac2.mjs. What it does is read from what the apps wrote, by effects.py.
type Act = (desktop: Desktop, time: number) => Promise<unknown>;
const run = (act: Act, times: number) => async ({ desktop }: { desktop: Desktop }) => {
  for (let time = 0; time < times; time++) await act(desktop, time);
  // An app writes some of it down only after what it was asked for, and ends with the test.
  await new Promise((done) => setTimeout(done, 300));
};
const each = (actions: Record<string, Act>) => {
  for (const [name, act] of Object.entries(actions)) {
    test(`effect: ${name}, once`, run(act, 1));
    test(`effect: ${name}, twice`, run(act, 2));
  }
};

each({
  click: (desktop) => desktop.getByRole('checkbox', { name: 'Pinned' }).click(),
  choose: async (desktop, time) => {
    await desktop.getByRole('combobox').click();
    await desktop.getByRole('menuitem', { name: ['Blue', 'Green'][time] }).click();
  },
  type: (desktop) => desktop.getByTestId('title').type('ab c'),
  fill: (desktop) => desktop.getByTestId('title').fill('Paint'),
  key: async (desktop) => {
    await desktop.getByTestId('title').type('ab');
    await desktop.press('Backspace');
  },
  menu: async (desktop) => {
    await desktop.menu('Edit', 'Delete All…');
    await desktop.getByRole('button', { name: 'Delete', exact: true }).click();
  },
});

test.describe('what a hidden app cannot do', () => {
  const env = { EFFECTS: process.env.EFFECTS ?? '' };
  test.use({ desktopOptions: { app: '../../examples/desktop/app/build/Workbench.app', shown: true, env } });
  each({
    'double click': (desktop) => desktop.getByText('Tool 2', { exact: true }).doubleTap(),
    'context menu': async (desktop) => {
      await desktop.getByText('Tool 3', { exact: true }).openMenu();
      await desktop.getByRole('menuitem', { name: 'Lend out' }).click();
    },
    scroll: (desktop, time) => desktop.getByText(['Tool 200', 'Tool 1'][time], { exact: true }).scrollIntoView(),
    drag: async (desktop) => {
      const from = await desktop.getByText('Card', { exact: true }).area();
      const to = await desktop.getByText('Tray', { exact: true }).area();
      const start = { x: from.left + 0.002, y: (from.top + from.bottom) / 2 };
      await desktop.drag({ from: start, to: { x: to.left + 0.004, y: to.bottom + 0.012 }, duration: 600 });
    },
  });
});
