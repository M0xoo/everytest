# How Cypress behaves where the documentation does not say

Seen in Cypress 16.7.0, 15.21.2 and 13.17.0 on 28 December 2026, with the tests in `conformance/cypress/e2e`. They write down what
they saw, and `conformance/compare.mjs` compares that with EveryTest. "16" means that only version 16 does so.

## The queue (`queue.cy.js`)

- Commands run after the code around them, and commands inside a callback run before those that come after it.
- `then` gives what its callback returns; `undefined` keeps the subject, `null` replaces it. With commands inside and nothing
  returned it gives what the last of them gave. A value returned next to commands fails: "you are mixing up async and sync code".
- A command of the project or a `then` may return a promise next to commands: the promise ends first, then the commands run. `then`
  hands on what was promised, if that is not `undefined`, else what the last command gave; a command of the project always the latter.
- In `then` a promise that is given a chain, as by `await cy.wrap(1)`, goes on at once with `undefined`. One that waits for a command
  otherwise never ends, as the command waits for it: `then` fails when its time is up. In a command of the project both are stuck. 16
  ends the test some time, 15 and 13 stand still for ever; EveryTest fails when the time of the command is up.
- `wrap` and `then` wait for a promise as long as a command may take, and fail with the reason it was rejected with.
- `each` gives the list. If its callback runs commands, it gives what the last of them gave.
- After an action that replaces its element, a chain that goes on fails with "the page updated as a result of this command". It
  names `cy.should()` if an assertion comes next.
- An alias of elements is looked for again when it is used; one of the type `static` is not.

## Trying again (`retry.cy.js`)

- All queries since the last command that is none are asked again with the assertions that follow, until the time of the last one
  is over. The time given to the query counts, not the one in the config.
- A `should` that has passed is not asked again while a query after it waits. One that changes the subject is read anew for the
  assertion right after it: `should('have.attr', 'href').and('eq', '/two')` waits for the attribute to change.
- `have.attr`, `have.prop`, `have.css` and `have.data` change the subject to the value if only a name is given. `have.property` does
  always.
- What a `should` callback returns is ignored, and commands in it are refused.
- After `should('not.exist')` the subject is `null` at once. What is asserted behind it in the same chain fails with "never found it".

## Commands that ask again themselves (`upcoming.cy.js`)

- `cy.verifyUpcomingAssertions(value, options, { onRetry, onFail, ensureExistenceFor })` holds the assertions right behind the command
  against the value. If one fails, it tells `onFail` and calls `onRetry` in a while, until `options.timeout` is over. What the last
  assertion hands on goes on behind it, but the promise itself gives the value. Without `onRetry` it fails at once.
- Elements have to be there unless an assertion speaks of that or `ensureExistenceFor` is `false`.
- If the command has put commands in line, the assertions belong to the last of those.
- `cy.retry(ask, options)` calls `ask` in a while. When the time is up, it fails with `options.error`.

## Finding (`queries.cy.js`)

- `contains` finds the deepest element with the text, but prefers a button, a link or a label around it. Of all fields only
  `input[type=submit]` is found by its value. Space is folded, case counts, `script` and `style` are left out.

## By role, text and label (`getby.cy.js`)

- `getByRole` came with 16.2, `getByText` and `getByLabelText` with 16.7. Before, they are no functions.
- A role that HTML has an element for is found by that element only, unless `native: false`. The first role of the attribute that is
  known counts; capital letters make it unknown. Every `header` is a `banner` and every `footer` a `contentinfo`, wherever it is.
  `search`, `summary`, `label`, `legend`, `svg` and fields for dates and passwords have no role. A link with an empty `href` is none.
- Hidden is what has `aria-hidden="true"`, `display: none` or `visibility: hidden`, itself or from above. `inert`, `opacity: 0` and a
  closed `details` do not hide.
- A name comes from `aria-labelledby`, `aria-label`, what the element has for it (`label`, `alt`, `legend`, `caption`), its content if the
  role allows it, then `title`. A placeholder gives none, nor does `::before`. What is not `inline` has spaces around it, a `br` has not.
- `getByText` looks at the text right in an element, not in its children, and below the `body` only. The text asked for is compared as it
  is: two spaces in it are never found. Hidden elements are found too.
- `getByLabelText` leaves out the text of fields and buttons inside a label. `aria-labelledby` puts labels aside; `aria-label` does not.
  Several labels count together and each alone.
- They look below the element before them, never at itself. With `includeShadowDom` what is in a shadow comes where its host is.

## Actions (`actions.cy.js`)

- `select` compares values and positions first, and texts only if no value fits. A text has to fit exactly, double spaces too.
- `check` and `uncheck` with values give only the elements that have them.
- `trigger` sends a plain `Event` unless `eventConstructor` is given.
- Keys pressed together, as `{shift+alt+q}`, type nothing. With `{ctrl}` held, a letter that follows is still typed.
- Typing sends `beforeinput`, `textInput`, `input`; the last has no `inputType`.
- A right click sends `contextmenu` before `pointerup`, and no `auxclick`. `buttons` is 0 on release in 16, and still 2 before.
- Whether Cypress waits for an element that moves is a matter of luck: it compares two moments that no frame has to be between. With
  60 frames a second it gives up on what a script never stops moving (179 of 180 times); where a frame takes 50 ms it clicks (60 of
  60). What CSS moves for longer than the time limit, 13 and 15 click about every second time. Here an element has to stand still for
  a frame, or for 20 ms where a frame takes longer, unless its animation never ends.
- `select` presses the menu twice, and an `option` never.
- When the browser window does not have the focus, the browser sends no `focus`, `focusin`, `blur` and `focusout`. Cypress sends them
  itself then, also when the page moves the focus: not trusted, not `composed`, without a `relatedTarget`, and made in its own window.
  `document.hasFocus()` always says yes to the page. The window of Cypress seldom loses the focus by itself (seen once,
  in 13 and in 15, for the rest of a file), and always when another tab is in front. EveryTest keeps the focus, and does the same where a test takes it away.
- An assertion right behind a `then`, `spread`, `each` or `within` whose callback added no commands is looked at once, and not tried
  again. The same goes for a command of the project. Behind `within` it is so with commands inside too.
- Behind a `then`, `spread`, `each` or a command of the project that did add some, the assertion belongs to the last command inside,
  which is asked again with it; of an `each`, to that of its last turn.
- `type` on an element that is no field, but has one inside, presses it first, and refuses only if nothing got the focus.
- `invoke` does not wait for a promise that the function returns, though its documentation says so: the promise is what it gives.
- 16 asks the browser's `checkVisibility` whether an element is visible; before, Cypress has rules of its own.
- Of several elements one is enough: `be.visible` holds if any is seen, `be.hidden` if any is hidden, and so both can hold at
  once. `Cypress.dom.isVisible` asks for all of them in 16, and for the first before.
- `wrap`, `then`, a command of the project and `cy.now` hand on an element as jQuery, also a list of elements and what a promise
  gives; the first of a list decides. `its` and `invoke` hand on the element itself, and so does `wrap` to the assertions right
  behind it and to what follows those.
- Such an element itself is enough for `find`, `parent`, `first`, `within`, `screenshot` and commands of the project. `click`, `type`, `clear`,
  `focus`, `blur`, `check`, `select`, `submit`, `trigger`, `scrollIntoView`, `selectFile` and `contains` fail on it, as does `scrollTo` before 16.
- `cy.focus` waits for nothing. A field, a list or a button that is `disabled` itself and has no `tabindex` fails at once. All else that can
  be focused hears `focus` and `focusin` right away, also if it cannot have the focus, as it is hidden or in a disabled `fieldset`.
  Cypress is slow to get there, though: once something it waited for holds, the next command mostly comes 40 ms later or more before 16,
  and 20 to 30 ms later in 16. EveryTest gives the page 40 and 25 ms after `cy.wait('@alias')`, and before `cy.focus` fails on what is
  `disabled`.
- `cy.focus` on what has the focus already says `focus` and `focusin` again, with events of Cypress's own.
- `{enter}` presses a button that has the focus before `keyup`, a space after it, each once. This click does not bubble and cannot be
  prevented: a listener on the document hears it only when it captures. Enter makes no click on a link, a checkbox or a radio.
- `{enter}` sends the form around what has the focus, also around a link or a box: through its submit button, else with an `Event` of its own if
  it has a single field. Only a text area and an editor keep it. A submit button that has the focus is pressed first, so its form is sent twice.
- `click` is a `MouseEvent`, not a `PointerEvent`; only the click of a key is one. `click`, `dblclick` and `rightclick` refuse a `<select>`.
- Enter in an editor asks with `insertParagraph` in `beforeinput`, and inserts the line as text.
- A press on a `label` reaches its field as a second click with `detail` 0.
- A field that is typed into says `change` when a command or a script takes the focus from it within the same test, also when `cy.focus`
  gives it once more. It says none when it is removed, moved, hidden or disabled. The next test knows nothing of it.
- `type` and `clear` press their element only if neither it nor what is under the pointer has the focus once it can be used. If the page
  gives it the focus while they wait, or a field in the middle of the element has it, they send just the keys.
- `contains` looks inside all of its subjects first, in the order of the page, and at the subjects themselves only if nothing is there. The
  innermost element with the words counts, also with a selector. The nearest submit input, button, link or label around it is taken
  instead if it is inside the subject and fits the selector.
- `type` with `force` sends the keys to its element, whatever has the focus, and changes the text of a field that is disabled or read-only too.
  An element that takes no keys itself is pressed, and then the command fails, also if there is a field in it.
- A page that calls `focus()` on something visible that is disabled and has a `tabindex`, or is in a disabled `fieldset` or in what is
  `inert`, takes the focus from what had it. The element hears `focus` and `focusin` each time, and nothing has the focus. React does
  this to a button that its own press disables.
- A page that calls `focus()` on its `body` changes nothing. If it gives the focus to a button while that is pressed, the button hears
  `focus` and `focusin` twice.
- `type` presses its element and sends the keys to what has the focus then. If the page prevents the `mousedown`, that is what had it before;
  if nothing has it, the command fails.
- `scrollTo` reckons its places from the content width of a box before 16, without padding and as if scroll bars took no room, and from
  the `clientWidth` in 16; of a page from the smaller one of `html` and `body`. It scrolls to whole pixels.
- What a press cannot focus, as something that its `mousedown` hid, hears `focus` and `focusin` all the same.
- A press on something disabled still moves the focus, to what can have it around it. A button that its own press disables says
  `blur` and `focusout`, and the focus is on `body` then.
- What is said about elements (`have.class`, `be.visible`, `contain` …, also with `not`) never holds for an empty list, with
  `expect` neither. All else is asked of it as well: `not.have.property`, `be.an`, `not.equal`, `satisfy` and a callback can hold for
  an element that is not there. If something does not, the message is that the element was not found.
- After the press and after the release Cypress looks again what is under the pointer, and moves it there with all events. The
  release goes to what has opened meanwhile, the click to what holds both places. What its own press removes gets no
  focus and no click. The second press of a `dblclick` goes to what is there by then, and `contextmenu` comes after the second look.
  With `force` all goes to the element.

## Errors and hooks (`errors.cy.js`)

- An error of the page fails the running test, also from a timer or a rejected promise, unless a listener of `uncaught:exception`
  returns `false`. `console.error` and missing files do not fail it. A listener of `fail` that lets the error pass hears the next one too.
- If a `beforeEach` or `afterEach` fails, the rest of its block is left out. If an `after` fails, the last test of the block fails.
- If a `before` fails, the first test of its block fails and the rest is left out.
- Hooks of a test run again when the test does; `before` does not.
- `Cypress.config()` in a test lasts for the tests after it in the file.

## Between tests (`isolation.cy.js`)

- Each test starts on `about:blank` with no cookies, local storage or session storage. With `testIsolation: false` the page stays.
- `session` clears the page and all storage, and puts cookies and storage back. It is made once for each name, and made again when
  `validate` fails. A `validate` that plainly returns `false` counts as valid; only a promise or a command that yields `false` does not.
- Cookies are asked for again until the assertions hold in 16, and once before.
- `getCookies` and `clearCookies` are about the host of the page, whatever the path of a cookie.

## Pages and the network (`pages.cy.js`, `network.cy.js`)

- The first page of a test may be at any origin. A second origin in the same test needs `cy.origin`; without it the next command that
  touches the page fails, naming both origins.
- Pages are shown without `x-frame-options` and `content-security-policy`, and take themselves for the outermost window where they
  compare `top` or `window.parent` with their own, or read its `location`.
- Without a `baseUrl` an address with no host is a file of the project (`files/`), from `fileServerFolder` and never from the page
  before. A folder is its `index.html`, at an address that ends with `/`. A file that is missing or is no page is named as the test
  named it. `cy.request` finds files only once a page is open, and before 16 it gets Cypress's own page instead. With the option
  `qs` Cypress asks for an address that does not exist. EveryTest finds the file in both cases.
- When the server sends the first visit of a test to another origin, the tests go on at that one, without `cy.origin`. The test begins
  again there, and so do the `before` hooks around it.
- `cy.wait('@alias')` takes the first answer that was not waited for yet, and says which one never came: "the 2nd request".
  Names in a list take one each, also the same name twice.
- An answer that a route gives by itself has `null` as `method`, `httpVersion` and `statusMessage`.
  Two routes may have one name: their requests are taken in the order of the routes.
  It does not stay with one request: two waits get the two that were answered, whichever they are.
- A page that is left takes its requests along. One whose handler still thinks is `Errored`, one whose answer a handler still looks at
  stays `ResponseIntercepted`, and `req.continue(callback)` for one that is gone fails the test. One that only the server thinks about
  is `Errored` in 16, and stays `Received` before. `cy.wait` passes over all of these in 16; before, it gives those that are `Errored`.
- Cypress asks for a page itself before it leaves the one before it, so a short request on its way mostly still arrives. EveryTest is
  quicker, and lets what a test intercepts arrive before `cy.visit` leaves the page, for 100 ms at most.
- Under `cy.clock(now)` the time begins at `now` again on every page that is opened, whatever was ticked on the one before.
- `cy.clock()` replaces all of `performance` too: its `now` ticks, `getEntries` and the like give an empty list, and the rest does
  nothing. `timeOrigin` is a number since 15. With names given, `performance` stays as it is. `queueMicrotask` is never stopped.
- An assertion or an error in a function given to `intercept` fails the test.
- `cy.visit` asks with `accept: text/html,*/*`; a link or a form asks as the browser does.
- In `cy.origin` there is no `cy.intercept` and no second `cy.origin`, and `Cypress.require` needs `experimentalOriginDependencies`.
- Names that mocha's context has cannot be aliases: `test`, `runnable`, `timeout`, `slow`, `skip`, `inspect`.

## What plugins hear (`log.cy.js`, `log-details.cy.js`)

Nothing is made for the log unless somebody listens to `log:added` or `log:changed`.

- Each command is an entry, without those with `{ log: false }` and without `as`, `each`, `fixture`, `spread` and `then`. A `then` that throws is one.
- An assertion is an entry of its own, with what it is about between `**`. Of those that are tried again only the last try is told. It is a `child` behind a command and a `parent` in a callback of `then`.
  Where Chai checks several things for one `should`, as in `have.property` with a value, only the first is told.
- In `Cypress.log()` the name and the message that are not given are those of the command that runs. The entry ends with that command.
- `click`, `dblclick` and `rightclick` with `multiple` are one entry for each element.
- A stub and a spy are an entry with `instrument: 'agent'`, and each call is one. An intercept is `instrument: 'route'`.
- What the page does by itself is told too: `page load`, `new url`, `form sub`, and `request` for each `fetch` and `XMLHttpRequest`, with `event: true`. A request that a route takes has the route's alias.
- `cy.session` is an entry with what it does inside: create, restore, recreate and validate, each a group.
- `consoleProps` is a function in the entry, and its result in what `log:added` hands over: `{ name, type, props }`, with `error`, `groups` and `table` where there is something to say.
- A command that found something is not to blame for a `should` that fails: its entry has passed, and that of the assertion has the error.
- `click`, `dblclick`, `rightclick`, `type` and `clear` have a `table` of the events they sent, each a function: `1` those of the mouse, `2` those of the keys.
- Runnables are counted with the suites, the file first: the `testId` of the first test in a `describe` is `r3`.
- An intercepted `fetch` has the `resourceType` `fetch`, also where a route asks for it.

## What a reporter hears (`options/reporter.js`)

A reporter is made for each file, with the runner and `{ reporterOptions }` alone. Those of the command line have their kinds: `yes=true` is no text.

- The events are `start`, `suite`, `test`, `hook`, `hook end`, `pass`, `fail`, `pending`, `retry`, `test end`, `suite end`, `end`. The file itself is a suite without a title. A suite without tests is not told.
- `pass` comes after the hooks of `afterEach`, `fail` and `retry` before them.
- The last test of a suite with an `after` ends when that is over. When it fails, `fail` is told of `"after all" hook for "title"`, and there is no `pass`.
- A test that is skipped is `pending` and then `test`, without an end. One that skips itself has both, and its hooks.
- After a hook that fails, the tests that are left out are not told.
- `before` and `after` run also in a suite whose tests are all skipped. A `before` that fails is the failure of the first test, also of one that is skipped or has no body. The hooks inside a `describe.skip` do not run.
- `done` is called with 0 failures, however many there are, and the run goes on when it calls back.
- A suite below the file has `file: null`. The file itself has its `type` only once the run has started. `isPending()` of a test is `true` or nothing.
- `cypress-multi-reporters` with `mocha-junit-reporter` and `mochawesome` runs beside Mocha 12 too, though they call `Base` and `mocha/lib/stats-collector` as functions, which Mocha 12 alone does not allow.
- In Cypress a reporter that asks for `mocha` gets 7.0.1 (Cypress 13) or 7.2.0 (15 and 16), whatever the project has. In EveryTest it gets the project's, so the version that mochawesome writes into its file differs.

## Windows, and a window (`options/`)

- On Windows `Cypress.spec.relative`, `projectRoot` and the folders are written with `\`, `absolute` and `relativeToCommonRoot` with `/`.
  A page that is missing is named with `/` and without its drive.
- `configFile` is what `--config-file` says, as it was typed.
- With component tests `supportFile` is a whole path with `\`, and so is the file of a reporter's root suite, from the project on.
- `--headed` and `--headless` together are an error. With `--headed`, `Cypress.browser` says `isHeaded`.

## Tests of components (`components/`)

Seen with React 18 and with Vue 3, each with Vite and with webpack 5, in 13.17, 15.21 and 16.7. React 17 and Create React App are in 13.17 alone, as Cypress 14 took both out.

- The test file and the component share one window. All tests of a file share one page: what a test leaves in `window` or in the body is there in the next one. `localStorage`, `sessionStorage`, cookies and the size of the page begin anew.
- The page is 500 by 500 pixels, unless the config says otherwise. It is `/__cypress/iframes/index.html?specPath=…`, made from `indexHtmlFile`. `baseUrl` is the server of the bundler, and its files are below `/__cypress/src/`.
- `window` has `cy`, `Cypress`, `expect`, `assert`, `chai` and Mocha's functions, but neither `$` nor `_`.
- A component goes away at the end of its test, behind the `afterEach` hooks, also in the last test. A second `mount` takes the first component away, `rerender` keeps its state.
- `mount` waits for its turn in the queue. In the log it is `mount` with `<Name ... />`, or `<Unknown ... />` without a name, in Vue `<unknown ... />`.
- React: `mount` gives `component` and `rerender`. Vue: `wrapper` and `component`. Transitions are stubs there.
- Cypress 13 still has what version 11 took out, and each of these fails the test with its own words: `unmount`, also the one that `mount` gives, `mountHook`, Vue's `mountCallback`, the options `style`, `styles`, `stylesheet`, `stylesheets`, `cssFile` and `cssFiles`, React's option `alias`, and all that Vue's `mount` once gave besides `wrapper` and `component`.
  Cypress 14 and later ignore these options. The `mount` that is installed with 13 takes the words from `Cypress.utils.throwErrByPath`.
- `makeMountFn` takes a `render` and a `reactDom` as its last argument and fails without them. It calls `render` with the component, the root and that `reactDom`, and neither `cleanup` nor `unmount`: what it put there stays. `createMount` cannot be given them and fails each time.
- Without `[data-cy-root]` in the page `mount` fails. A root that a test has removed is missing in the tests behind it too.
- An error while React renders fails the test as one of the application. One in the `setup` of a Vue component comes out of `mount` as it is.
- React 17 throws an error of a first render a second time, out of `mount`. Cypress puts that on the next `afterEach` hook and skips the rest of the file. EveryTest fails the same test and runs the others.
- With React 17 Cypress waits without an end before the test behind one that removed `[data-cy-root]`. EveryTest goes on.
- `cy.visit`, `cy.origin` and `cy.session` fail with "cy.visit from a component spec is not allowed".
- `cy.reload` loads the test file again, which begins anew, without an end. EveryTest stops the test instead.
- `testIsolation` cannot be set for a test: that test fails, and no test behind it runs.
- Files that `e2e.specPattern` names are left out.
- A file that cannot be read or that throws is one failed test, "An uncaught error was detected outside of a test". The files behind it run.
- Cypress 16 takes only Vite 8.
- With webpack the page has neither `process` nor `global`, with Vite it has both. Of the config's `devServer` Cypress keeps `static`, `headers` and `proxy`; without `static` the folder `public` is there.
- A file that webpack cannot put together fails when it is loaded, with webpack's own words: "Cannot find module", "Module build failed".
- `cypress/react` and its like, and the config as a function, are the same with both.
- A `devServer` function gets `specs`, `cypressConfig`, `devServerEvents` and `config`, and gives back `port`. Cypress asks that server for `devServerPublicPathRoute` + `/index.html`. The page hands `Cypress.onSpecWindow` what loads the support file and the test file, and they are loaded one after the other. `Cypress.config('supportFile')` is a whole path there.
- Cypress 13 does not reach such a server when it listens on `::1` alone, and waits without an end.
- Around each test come `test:before:run`, `test:before:run:async`, the test with its hooks, `test:before:after:run:async` and `test:after:run`. Cypress waits for what a listener of the two `async` ones gives back. The last two know how the test ended. Cypress's own `mount` takes its component away in `test:before:after:run:async`.
