import { test, expect } from 'everytest';

/** An app that draws itself, as Flutter's do: elements say what is there, and the canvas gets the pointer. */
const app = `
  <canvas width="400" height="200" style="position: fixed; inset: 0"></canvas>
  <div style="pointer-events: none">
    <button style="position: fixed; left: 20px; top: 20px; width: 80px; height: 30px; opacity: 0">Save</button>
    <p role="status" style="position: fixed; left: 20px; top: 80px; opacity: 0.01"></p>
  </div>
  <script>
    document.querySelector('canvas').onclick = ({ offsetX, offsetY }) => {
      document.querySelector('p').textContent = 'clicked at ' + offsetX + ', ' + offsetY;
    };
  </script>`;

test('clicks what a canvas draws', async ({ page }) => {
  await page.setContent(app);
  await page.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByRole('status')).toHaveText('clicked at 60, 35');
});

test('does not click through what covers an element', async ({ page }) => {
  await page.setContent('<button>Save</button><canvas style="position: fixed; inset: 0"></canvas>');
  await expect(page.getByRole('button').click({ timeout: 200 })).rejects.toThrow('is covered by <canvas');
});
