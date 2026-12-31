import { expect, test } from '#tests/playwright-utils.ts'

const watch = () => {
  const taken = (at: any) => at && Object.keys(at).some((key) => key.startsWith('__reactFiber'))
  const say = (what: string) => console.log(`PROBE ${Date.now()} ${what}`)
  say(`document ${location.pathname}`)
  addEventListener('load', () => say('load'))
  const timer = setInterval(() => taken(document.body) && (say('React has the page'), clearInterval(timer)), 4)
  for (const kind of ['click', 'input', 'change', 'submit'])
    addEventListener(kind, ({ target }: any) => say(`${kind} ${target.localName} ${target.name ?? ''} ${taken(target) ? 'with React' : 'BEFORE React'}`), true)
}

for (let round = 1; round <= 6; round++) {
  for (const what of ['menu', 'pictures']) {
    test(`${what} ${round}`, async ({ page, login, navigate }) => {
      const said: string[] = []
      page.on('console', (message) => message.text().startsWith('PROBE') && said.push(message.text().slice(6)))
      await page.addInitScript(watch)
      const user = await login()
      let good = false
      if (what === 'menu') {
        await navigate('/settings/profile')
        await page.getByRole('link', { name: 'User menu' }).click()
        good = await page.getByRole('menuitem', { name: /logout/i }).waitFor({ timeout: 3000 }).then(() => true, () => false)
      } else {
        await navigate('/users/:username/notes', { username: user.username })
        await page.getByRole('link', { name: 'new note' }).click()
        await page.getByRole('textbox', { name: 'title' }).fill('one')
        await page.getByLabel('image').nth(0).setInputFiles('tests/fixtures/images/kody-notes/cute-koala.png')
        await page.getByLabel('alt text').nth(0).fill('two')
        await page.getByRole('button', { name: 'add image' }).click()
        await expect(page.getByLabel('alt text')).toHaveCount(2)
        await page.waitForTimeout(1000)
        good = (await page.locator('input[type=file]').first().evaluate((input: any) => input.files.length)) === 1
      }
      const start = Number(said[0]?.split(' ')[0])
      console.log(`PROBE ${what} ${good ? 'ok' : 'BAD'} | ${said.map((line) => `${Number(line.split(' ')[0]) - start} ${line.slice(14)}`).join(' | ')}`)
    })
  }
}
