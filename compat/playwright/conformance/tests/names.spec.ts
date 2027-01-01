import { expect, test } from '@playwright/test';

test('an element can be one of its own labels', async ({ page }) => {
  await page.setContent(`<span id="what">Date format</span>
    <button id="date" aria-labelledby="what date"><b>MM/DD</b><i hidden>no</i></button>
    <button id="first" aria-labelledby="first what">Pick</button>
    <button id="told" aria-label="Told" aria-labelledby="what told">not this</button>
    <div role="group" id="all" aria-labelledby="what all">Days</div>`);
  await expect(page.getByRole('button', { name: 'Date format MM/DD', exact: true })).toHaveCount(1);
  await expect(page.locator('#date')).toHaveAccessibleName('Date format MM/DD');
  await expect(page.locator('#first')).toHaveAccessibleName('Pick Date format');
  await expect(page.locator('#told')).toHaveAccessibleName('Date format Told');
  await expect(page.locator('#all')).toHaveAccessibleName('Date format Days');
});

test('a field adds its value to the name of what it stands in, not its own name', async ({ page }) => {
  await page.setContent(`<table>
    <tr><td id="edited"><div contenteditable role="textbox" aria-label="Editor"><p>Stable <b>text</b></p></div></td></tr>
    <tr><td id="typed">Name <input aria-label="Called" value="Ada"></td></tr>
    <tr><td id="chosen"><select aria-label="Size"><option>Small<option selected>Large</select></td></tr>
    <tr><td id="picked"><div role="combobox" aria-label="Town"><ul role="listbox"><li role="option">Oslo<li role="option" aria-selected="true">Rome</ul></div></td></tr>
    <tr><td id="counted"><input type="number" aria-label="Count" value="3"> of <span role="slider" aria-label="Level" aria-valuenow="4" aria-valuetext="four"></span></td></tr>
    <tr><td id="menu">More <ul role="menu" aria-label="Actions"><li role="menuitem">Copy</ul></td></tr>
    <tr><td id="ticked"><input type="checkbox" aria-label="Agree"> terms</td></tr>
  </table>
  <button aria-labelledby="field">x</button><input id="field" aria-label="Field" value="Written">`);
  await expect(page.getByRole('cell', { name: 'Stable text', exact: true }).locator('p')).toHaveText('Stable text');
  await expect(page.locator('#edited')).toHaveAccessibleName('Stable text');
  await expect(page.locator('#typed')).toHaveAccessibleName('Name Ada');
  await expect(page.locator('#chosen')).toHaveAccessibleName('Large');
  await expect(page.locator('#picked')).toHaveAccessibleName('Rome');
  await expect(page.locator('#counted')).toHaveAccessibleName('3 of four');
  await expect(page.locator('#menu')).toHaveAccessibleName('More');
  await expect(page.locator('#ticked')).toHaveAccessibleName('Agree terms');
  await expect(page.getByRole('button')).toHaveAccessibleName('Written');
  await expect(page.getByRole('textbox', { name: 'Editor' })).toHaveText('Stable text');
});

test('a group inside a tree item is not part of its name', async ({ page }) => {
  await page.setContent(`<ul role="tree">
    <li role="treeitem" id="branch"><span>src</span><section>all</section><ul role="group"><li role="treeitem">app.tsx</li></ul></li></ul>
    <button id="button">Open <nav>menu</nav><p>now</p><article>news</article></button>
    <p id="label">Told <span role="group">by a group</span></p><button id="labelled" aria-labelledby="label"></button>`);
  await expect(page.getByRole('treeitem', { name: 'app.tsx' })).toHaveCount(1);
  await expect(page.locator('#branch')).toHaveAccessibleName('src all');
  await expect(page.locator('#button')).toHaveAccessibleName('Open now');
  await expect(page.locator('#labelled')).toHaveAccessibleName('Told by a group');
});

test('what is hidden names an element that refers to it, with all it holds', async ({ page }) => {
  await page.setContent(`<label><input type="checkbox" id="ticked" aria-labelledby="deep"><span id="deep" aria-hidden="true"><span>a <b>choice</b></span></span></label>
    <button id="far" aria-labelledby="away">x</button><div id="away" style="display: none">Far <i>away</i><script>no</script></div>
    <button id="partly" aria-labelledby="open">x</button><div id="open">Open <span aria-hidden="true">not <b>this</b></span></div>
    <label for="field" hidden>For <b>a field</b></label><input id="field">
    <button id="told" aria-describedby="deep">Told</button>`);
  await expect(page.getByRole('checkbox', { name: 'a choice', exact: true })).toHaveCount(1);
  await expect(page.locator('#ticked')).toHaveAccessibleName('a choice');
  await expect(page.locator('#far')).toHaveAccessibleName('Far away');
  await expect(page.locator('#partly')).toHaveAccessibleName('Open');
  await expect(page.locator('#field')).toHaveAccessibleName('For a field');
  await expect(page.locator('#told')).toHaveAccessibleDescription('a choice');
});

test('what stands in a line as a block is a word of its own in a name', async ({ page }) => {
  await page.setContent(`<style>.apart { display: inline-block } .row { display: inline-flex }</style>
    <label for="title">Title<span class="apart">*</span></label><input id="title">
    <button id="row">Save<span class="row">all</span><i>s</i></button><button id="lines">One<br>two</button>`);
  await expect(page.getByRole('textbox', { name: 'Title *', exact: true })).toHaveCount(1);
  await expect(page.locator('#row')).toHaveAccessibleName('Save all s');
  await expect(page.locator('#lines')).toHaveAccessibleName('One two');
});

test('an element in what names it is a part of its name', async ({ page }) => {
  await page.setContent(`<h5 id="title">Question <span><button id="clear" aria-labelledby="title"><b>Clear</b></button></span></h5>
    <div id="around">Name <input id="typed" aria-labelledby="around" value="Ada"></div>
    <label>Town <input id="own" value="Rome"> now</label>`);
  await expect(page.getByRole('button', { name: 'Clear' })).toHaveCount(1);
  await expect(page.locator('#clear')).toHaveAccessibleName('Question Clear');
  await expect(page.locator('#typed')).toHaveAccessibleName('Name Ada');
  await expect(page.locator('#own')).toHaveAccessibleName('Town now');
});
