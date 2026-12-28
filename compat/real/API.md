# The calls real suites make

Made by `api.mjs` from the tests of 62 public projects with Playwright. A call is found by its name, so one that
something else has too, such as `filter` or `close`, is counted too often.

- **284 of 302** calls (94.0 %) are in Rust and have a conformance test. They are 99.7 % of all places.
- 294 are in Rust, 237 in Node.

"Yes" for Rust and Node means that the name is there, not that it does all that Playwright does. That is for the tests.

| Call | Of | Suites | Places | Rust | Node | Tested |
|---|---|---|---|---|---|---|
| `click` | Page, Frame, ElementHandle, Locator, Mouse | 62 | 53911 | yes | yes | yes |
| `getByRole` | Page, Frame, Locator, FrameLocator | 60 | 34725 | yes | yes | yes |
| `goto` | Page, Frame | 60 | 14012 | yes | yes | yes |
| `toBe` | GenericAssertions | 59 | 47578 | yes | yes | yes |
| `locator` | Page, Frame, Locator, FrameLocator | 59 | 43752 | yes | yes | yes |
| `fill` | Page, Frame, ElementHandle, Locator | 59 | 9028 | yes | yes | yes |
| `toEqual` | GenericAssertions | 58 | 19549 | yes | yes | yes |
| `toBeVisible` | LocatorAssertions | 57 | 42042 | yes | yes | yes |
| `getByText` | Page, Frame, Locator, FrameLocator | 56 | 11066 | yes | yes | yes |
| `evaluate` | Page, Frame, Worker, JSHandle, Locator, ElectronApplication | 56 | 8762 | yes | yes | yes |
| `filter` | Locator | 56 | 8232 | yes | yes | yes |
| `get` | APIRequestContext | 55 | 24917 | yes | yes | yes |
| `toContain` | GenericAssertions | 55 | 9971 | yes | yes | yes |
| `describe` | Locator | 55 | 8650 | yes | yes | yes |
| `all` | Locator | 55 | 2789 | yes | yes | yes |
| `toBeGreaterThan` | GenericAssertions | 54 | 2391 | yes | yes | yes |
| `on` | Page, BrowserContext, Browser, Worker, CDPSession, ElectronApplication, BrowserServer, Debugger, WebSocket | 54 | 2175 | yes | yes | yes |
| `first` | Locator, FrameLocator | 53 | 8473 | yes | yes | yes |
| `url` | Page, Frame, Worker, APIResponse, WebSocketRoute, Download, Request, Response, WebSocket | 53 | 4217 | yes | yes | yes |
| `toHaveCount` | LocatorAssertions | 52 | 10383 | yes | yes | yes |
| `toHaveText` | LocatorAssertions | 51 | 9809 | yes | yes | yes |
| `toContainText` | LocatorAssertions | 51 | 8746 | yes | yes | yes |
| `text` | APIResponse, ConsoleMessage, Response | 51 | 6597 | yes | yes | yes |
| `close` | Page, BrowserContext, Browser, ConnectOverCDPTransport, WebSocketRoute, ElectronApplication, BrowserServer | 51 | 2499 | yes | yes | yes |
| `type` | Page, Frame, ElementHandle, Locator, ConsoleMessage, Dialog, Keyboard | 50 | 5527 | yes | yes | yes |
| `waitForTimeout` | Page, Frame | 50 | 5050 | yes | yes | yes |
| `toString` | Locator | 50 | 4088 | yes | yes | yes |
| `toHaveValue` | LocatorAssertions | 50 | 3593 | yes | yes | yes |
| `getAttribute` | Page, Frame, ElementHandle, Locator | 50 | 3350 | yes | yes | yes |
| `count` | Locator | 50 | 1971 | yes | yes | yes |
| `route` | Page, BrowserContext | 50 | 1558 | yes | yes | yes |
| `context` | Page, ElectronApplication | 50 | 608 | yes | yes | yes |
| `press` | Page, Frame, ElementHandle, Locator, Keyboard | 49 | 11668 | yes | yes | yes |
| `toHaveLength` | GenericAssertions | 49 | 4117 | yes | yes | yes |
| `nth` | Locator, FrameLocator | 49 | 3455 | yes | yes | yes |
| `status` | APIResponse, Response | 49 | 2673 | yes | yes | yes |
| `toBeTruthy` | GenericAssertions | 49 | 2260 | yes | yes | yes |
| `toMatch` | GenericAssertions | 49 | 2054 | yes | yes | yes |
| `reload` | Page | 49 | 1658 | yes | yes | yes |
| `toHaveAttribute` | LocatorAssertions | 48 | 6354 | yes | yes | yes |
| `toBeHidden` | LocatorAssertions | 48 | 4325 | yes | yes | yes |
| `getByLabel` | Page, Frame, Locator, FrameLocator | 48 | 2957 | yes | yes | yes |
| `toHaveURL` | PageAssertions | 48 | 2082 | yes | yes | yes |
| `toBeLessThan` | GenericAssertions | 48 | 679 | yes | yes | yes |
| `getByTestId` | Page, Frame, Locator, FrameLocator | 47 | 29379 | yes | yes | yes |
| `waitFor` | Locator | 47 | 4100 | yes | yes | yes |
| `json` | APIResponse, Response | 47 | 3909 | yes | yes | yes |
| `toBeNull` | GenericAssertions | 47 | 2415 | yes | yes | yes |
| `focus` | Page, Frame, ElementHandle, Locator | 47 | 1644 | yes | yes | yes |
| `dispatchEvent` | Page, Frame, ElementHandle, Locator | 47 | 1265 | yes | yes | yes |
| `toBeDefined` | GenericAssertions | 46 | 2079 | yes | yes | yes |
| `waitForURL` | Page, Frame | 46 | 1607 | yes | yes | yes |
| `toBeGreaterThanOrEqual` | GenericAssertions | 46 | 706 | yes | yes | yes |
| `waitForEvent` | Page, BrowserContext, Worker, ElectronApplication, WebSocket | 46 | 547 | yes | yes | yes |
| `hover` | Page, Frame, ElementHandle, Locator | 45 | 2418 | yes | yes | yes |
| `textContent` | Page, Frame, ElementHandle, Locator | 45 | 2064 | yes | yes | yes |
| `newPage` | BrowserContext, Browser | 45 | 598 | yes | yes | yes |
| `toMatchObject` | GenericAssertions | 44 | 4595 | yes | yes | yes |
| `boundingBox` | ElementHandle, Locator | 44 | 2001 | yes | yes | yes |
| `request` | Response, Route | 44 | 1928 | yes | yes | yes |
| `delete` | APIRequestContext, Download, Video | 43 | 2088 | yes | yes | yes |
| `fulfill` | Route | 43 | 1397 | yes | yes | yes |
| `error` | WebError | 43 | 713 | yes | yes | yes |
| `ok` | APIResponse, Response | 42 | 5562 | yes | yes | yes |
| `toBeUndefined` | GenericAssertions | 42 | 1822 | yes | yes | yes |
| `isVisible` | Page, Frame, ElementHandle, Locator | 42 | 1347 | yes | yes | yes |
| `clear` | Locator, WebStorage | 42 | 892 | yes | yes | yes |
| `addInitScript` | Page, BrowserContext | 42 | 243 | yes | yes | yes |
| `waitForSelector` | Page, Frame, ElementHandle | 41 | 2588 | yes | yes | yes |
| `check` | Page, Frame, ElementHandle, Locator | 41 | 795 | yes | yes | yes |
| `toBeAttached` | LocatorAssertions | 41 | 558 | yes | yes | yes |
| `send` | ConnectOverCDPTransport, CDPSession, WebSocketRoute | 40 | 2517 | yes | yes | yes |
| `last` | Locator, FrameLocator | 40 | 1849 | yes | yes | yes |
| `move` | Mouse | 40 | 1275 | yes | yes | yes |
| `toBeLessThanOrEqual` | GenericAssertions | 40 | 734 | yes | yes | yes |
| `post` | APIRequestContext | 39 | 4372 | yes | yes | yes |
| `toBeDisabled` | LocatorAssertions | 39 | 1297 | yes | yes | yes |
| `method` | Request | 39 | 1010 | yes | yes | yes |
| `setViewportSize` | Page | 39 | 788 | yes | yes | yes |
| `innerText` | Page, Frame, ElementHandle, Locator | 39 | 692 | yes | yes | yes |
| `headers` | APIResponse, Request, Response | 39 | 405 | yes | yes | yes |
| `toBeEnabled` | LocatorAssertions | 38 | 1296 | yes | yes | yes |
| `toBeFocused` | LocatorAssertions | 37 | 2248 | yes | yes | yes |
| `toThrow` | GenericAssertions | 37 | 1699 | yes | yes | yes |
| `waitForFunction` | Page, Frame, Locator | 37 | 543 | yes | yes | yes |
| `newContext` | Browser, APIRequest | 37 | 383 | yes | yes | yes |
| `toHaveClass` | LocatorAssertions | 36 | 2099 | yes | yes | yes |
| `toBeChecked` | LocatorAssertions | 36 | 1410 | yes | yes | yes |
| `waitForLoadState` | Page, Frame | 36 | 938 | yes | yes | yes |
| `waitForResponse` | Page | 36 | 867 | yes | yes | yes |
| `getByPlaceholder` | Page, Frame, Locator, FrameLocator | 36 | 804 | yes | yes | yes |
| `down` | Keyboard, Mouse | 35 | 719 | yes | yes | yes |
| `up` | Keyboard, Mouse | 35 | 708 | yes | yes | yes |
| `continue` | Route | 35 | 633 | yes | yes | yes |
| `goBack` | Page | 35 | 373 | yes | yes | yes |
| `abort` | Route | 35 | 254 | yes | yes | yes |
| `toHaveCSS` | LocatorAssertions | 34 | 1817 | yes | yes | yes |
| `fetch` | APIRequestContext, Route | 34 | 1509 | yes | yes | yes |
| `toBeInViewport` | LocatorAssertions | 34 | 843 | yes | yes | yes |
| `scrollIntoViewIfNeeded` | ElementHandle, Locator | 34 | 607 | yes | yes | yes |
| `pressSequentially` | Locator | 32 | 483 | yes | yes | yes |
| `inputValue` | Page, Frame, ElementHandle, Locator | 32 | 400 | yes | yes | yes |
| `toBeFalsy` | GenericAssertions | 31 | 569 | yes | yes | yes |
| `bind` | Browser | 31 | 349 | yes | yes | yes |
| `launch` | BrowserType, Electron | 31 | 229 | yes | yes | yes |
| `once` | Page, BrowserContext, Browser, Worker, CDPSession, ElectronApplication, BrowserServer, Debugger, WebSocket | 31 | 181 | yes | yes | yes |
| `setItem` | WebStorage | 30 | 285 | yes | yes | yes |
| `off` | Page, BrowserContext, Browser, Worker, CDPSession, ElectronApplication, BrowserServer, Debugger, WebSocket | 30 | 152 | yes | yes | yes |
| `toBeCloseTo` | GenericAssertions | 29 | 682 | yes | yes | yes |
| `blur` | Locator | 29 | 321 | yes | yes | yes |
| `evaluateAll` | Locator | 29 | 295 | yes | yes | yes |
| `uncheck` | Page, Frame, ElementHandle, Locator | 29 | 216 | yes | yes | yes |
| `allTextContents` | Locator | 29 | 196 | yes | yes | yes |
| `suggestedFilename` | Download | 29 | 95 | yes | **no** | yes |
| `toHaveProperty` | GenericAssertions | 28 | 2321 | yes | yes | yes |
| `getByTitle` | Page, Frame, Locator, FrameLocator | 28 | 285 | yes | yes | yes |
| `newCDPSession` | BrowserContext | 28 | 111 | yes | **no** | yes |
| `dispose` | JSHandle, APIResponse, APIRequestContext, Disposable | 27 | 1270 | yes | yes | yes |
| `frameLocator` | Page, Frame, Locator, FrameLocator | 27 | 285 | yes | **no** | yes |
| `toContainEqual` | GenericAssertions | 27 | 253 | yes | yes | yes |
| `or` | Locator | 27 | 203 | yes | yes | yes |
| `toBeEmpty` | LocatorAssertions | 27 | 145 | yes | yes | yes |
| `screenshot` | Page, ElementHandle, Locator | 26 | 670 | yes | yes | yes |
| `stop` | Screencast, Tracing | 25 | 492 | yes | yes | yes |
| `selectOption` | Page, Frame, ElementHandle, Locator | 25 | 353 | yes | yes | yes |
| `getItem` | WebStorage | 25 | 293 | yes | **no** | yes |
| `waitForRequest` | Page | 25 | 166 | yes | yes | yes |
| `setInputFiles` | Page, Frame, ElementHandle, Locator | 24 | 352 | yes | yes | yes |
| `grantPermissions` | BrowserContext | 24 | 118 | yes | yes | yes |
| `evaluateHandle` | Page, Frame, Worker, JSHandle, Locator, ElectronApplication | 24 | 115 | yes | **no** | yes |
| `body` | APIResponse, Response | 23 | 880 | yes | yes | yes |
| `start` | Screencast, Tracing | 23 | 602 | yes | yes | yes |
| `dblclick` | Page, Frame, ElementHandle, Locator, Mouse | 23 | 397 | yes | yes | yes |
| `setFiles` | FileChooser | 23 | 218 | yes | yes | yes |
| `isChecked` | Page, Frame, ElementHandle, Locator | 23 | 144 | yes | yes | yes |
| `viewportSize` | Page | 23 | 91 | yes | yes | yes |
| `toHaveTitle` | PageAssertions | 22 | 387 | yes | yes | yes |
| `postDataJSON` | Request | 22 | 285 | yes | yes | yes |
| `toHaveJSProperty` | LocatorAssertions | 22 | 249 | yes | **no** | yes |
| `page` | Frame, Locator, ConsoleMessage, Dialog, Download, FileChooser, WebError | 22 | 238 | yes | yes | yes |
| `innerHTML` | Page, Frame, ElementHandle, Locator | 22 | 202 | yes | yes | yes |
| `postData` | Request | 22 | 132 | yes | yes | yes |
| `cookies` | BrowserContext, APIRequestContext | 22 | 94 | yes | yes | yes |
| `resourceType` | Request | 22 | 68 | yes | yes | yes |
| `toStrictEqual` | GenericAssertions | 21 | 1056 | yes | yes | yes |
| `toBeInstanceOf` | GenericAssertions | 21 | 278 | yes | yes | yes |
| `toHaveAccessibleName` | LocatorAssertions | 21 | 199 | yes | yes | yes |
| `clearCookies` | BrowserContext, APIRequestContext | 21 | 115 | yes | yes | yes |
| `elementHandle` | Locator | 21 | 78 | yes | **no** | yes |
| `and` | Locator | 20 | 609 | yes | yes | yes |
| `connect` | BrowserType | 20 | 417 | yes | yes | yes |
| `wheel` | Mouse | 20 | 195 | yes | yes | yes |
| `install` | Clock | 20 | 97 | yes | yes | yes |
| `contentFrame` | ElementHandle, Locator | 20 | 80 | yes | **no** | yes |
| `title` | Page, Frame | 19 | 332 | yes | yes | yes |
| `insertText` | Keyboard | 19 | 151 | yes | yes | yes |
| `dismiss` | Dialog | 19 | 146 | yes | yes | yes |
| `addStyleTag` | Page, Frame | 19 | 101 | yes | yes | yes |
| `unroute` | Page, BrowserContext | 19 | 93 | yes | yes | yes |
| `kill` | BrowserServer | 19 | 86 | yes | yes | yes |
| `emulateMedia` | Page | 19 | 76 | yes | yes | yes |
| `put` | APIRequestContext | 18 | 874 | yes | yes | yes |
| `cancel` | Download | 18 | 308 | yes | **no** | **no** |
| `allInnerTexts` | Locator | 18 | 68 | yes | yes | yes |
| `next` | Debugger | 17 | 911 | yes | yes | yes |
| `detach` | CDPSession | 17 | 64 | yes | **no** | yes |
| `path` | Download, Video | 17 | 55 | yes | yes | yes |
| `storageState` | BrowserContext, APIRequestContext | 17 | 51 | yes | yes | yes |
| `setContent` | Page, Frame | 16 | 1804 | yes | yes | yes |
| `dragTo` | Locator | 16 | 160 | yes | yes | yes |
| `name` | Frame, BrowserType | 16 | 83 | yes | yes | yes |
| `content` | Page, Frame | 15 | 117 | yes | yes | yes |
| `removeItem` | WebStorage | 15 | 100 | yes | **no** | yes |
| `accept` | Dialog | 15 | 97 | yes | yes | yes |
| `goForward` | Page | 15 | 95 | yes | yes | yes |
| `isClosed` | Page, BrowserContext, WebSocket | 15 | 94 | yes | yes | yes |
| `fallback` | Route | 15 | 86 | yes | yes | yes |
| `setSystemTime` | Clock | 15 | 81 | yes | **no** | yes |
| `isEnabled` | Page, Frame, ElementHandle, Locator | 15 | 51 | yes | yes | yes |
| `jsonValue` | JSHandle | 15 | 32 | yes | yes | yes |
| `patch` | APIRequestContext | 14 | 473 | yes | yes | yes |
| `toHaveAccessibleDescription` | LocatorAssertions | 14 | 94 | yes | **no** | yes |
| `exposeFunction` | Page, BrowserContext | 14 | 29 | yes | **no** | yes |
| `toMatchSnapshot` | SnapshotAssertions | 13 | 571 | yes | **no** | yes |
| `register` | Selectors | 13 | 115 | yes | **no** | yes |
| `pages` | BrowserContext | 13 | 58 | yes | yes | yes |
| `addCookies` | BrowserContext, APIRequestContext | 13 | 40 | yes | yes | yes |
| `resume` | Clock, Debugger | 13 | 35 | yes | yes | yes |
| `isNavigationRequest` | Request | 13 | 27 | yes | yes | yes |
| `toHaveScreenshot` | LocatorAssertions, PageAssertions | 12 | 1058 | yes | **no** | yes |
| `bringToFront` | Page | 12 | 67 | yes | **no** | yes |
| `setChecked` | Page, Frame, ElementHandle, Locator | 12 | 57 | yes | yes | yes |
| `selectText` | ElementHandle, Locator | 12 | 44 | yes | yes | yes |
| `frame` | Page, Request, Response | 12 | 37 | yes | yes | yes |
| `pause` | Page | 12 | 36 | yes | yes | yes |
| `head` | APIRequestContext | 12 | 31 | yes | yes | yes |
| `message` | Dialog | 11 | 86 | yes | yes | yes |
| `response` | Request | 11 | 70 | yes | yes | yes |
| `unrouteAll` | Page, BrowserContext | 11 | 46 | yes | yes | yes |
| `toBeEditable` | LocatorAssertions | 11 | 35 | yes | yes | yes |
| `normalize` | Locator | 11 | 32 | **no** | **no** | **no** |
| `mainFrame` | Page | 11 | 22 | yes | **no** | yes |
| `browser` | BrowserContext | 10 | 1686 | yes | yes | yes |
| `isDisabled` | Page, Frame, ElementHandle, Locator | 10 | 61 | yes | yes | yes |
| `removeListener` | Page, BrowserContext, Browser, Worker, CDPSession, ElectronApplication, BrowserServer, Debugger, WebSocket | 10 | 55 | yes | yes | yes |
| `onMessage` | WebSocketRoute | 10 | 33 | yes | **no** | yes |
| `getByAltText` | Page, Frame, Locator, FrameLocator | 10 | 27 | yes | yes | yes |
| `isHidden` | Page, Frame, ElementHandle, Locator | 10 | 24 | yes | yes | yes |
| `routeWebSocket` | Page, BrowserContext | 10 | 21 | yes | **no** | yes |
| `saveAs` | Download, Video | 10 | 13 | yes | **no** | yes |
| `statusText` | APIResponse, Response | 9 | 76 | yes | yes | yes |
| `runFor` | Clock | 9 | 74 | yes | **no** | yes |
| `failure` | Download, Request | 9 | 26 | yes | yes | yes |
| `setFixedTime` | Clock | 9 | 12 | yes | **no** | yes |
| `tap` | Page, Frame, ElementHandle, Locator, Touchscreen | 8 | 58 | yes | yes | yes |
| `location` | ConsoleMessage, WebError | 8 | 38 | yes | yes | yes |
| `fastForward` | Clock | 8 | 24 | yes | **no** | yes |
| `headerValue` | Request, Response | 8 | 20 | yes | yes | yes |
| `waitForNavigation` | Page, Frame | 8 | 17 | yes | **no** | yes |
| `waitForElementState` | ElementHandle | 8 | 15 | yes | **no** | yes |
| `connectToServer` | WebSocketRoute | 8 | 14 | yes | **no** | yes |
| `toMatchAriaSnapshot` | LocatorAssertions, PageAssertions | 7 | 91 | yes | yes | yes |
| `toContainClass` | LocatorAssertions | 7 | 76 | yes | **no** | yes |
| `toThrowError` | GenericAssertions | 7 | 49 | yes | yes | yes |
| `setOffline` | BrowserContext | 7 | 47 | yes | yes | yes |
| `allHeaders` | Request, Response | 7 | 37 | yes | yes | yes |
| `firstWindow` | ElectronApplication | 7 | 25 | **no** | **no** | **no** |
| `addListener` | Page, BrowserContext, Browser, Worker, CDPSession, ElectronApplication, BrowserServer, Debugger, WebSocket | 7 | 14 | yes | yes | yes |
| `setExtraHTTPHeaders` | Page, BrowserContext | 7 | 13 | yes | yes | yes |
| `removeAllListeners` | Page, BrowserContext, Browser | 7 | 12 | yes | yes | yes |
| `addScriptTag` | Page, Frame | 7 | 8 | yes | yes | yes |
| `frames` | Page | 7 | 8 | yes | yes | yes |
| `toBeOK` | APIResponseAssertions | 6 | 91 | yes | yes | yes |
| `finished` | Response | 6 | 26 | yes | yes | yes |
| `createReadStream` | Download | 6 | 25 | yes | **no** | yes |
| `drop` | Locator | 6 | 22 | yes | yes | **no** |
| `pauseAt` | Clock | 6 | 18 | yes | **no** | yes |
| `browserType` | Browser | 6 | 8 | yes | **no** | yes |
| `element` | FileChooser | 5 | 307 | **no** | yes | **no** |
| `group` | Tracing | 5 | 29 | yes | yes | yes |
| `elementHandles` | Locator | 5 | 17 | yes | **no** | yes |
| `process` | ElectronApplication, BrowserServer | 5 | 15 | yes | yes | yes |
| `addLocatorHandler` | Page | 5 | 10 | yes | **no** | yes |
| `args` | ConsoleMessage | 5 | 8 | yes | yes | yes |
| `clearPermissions` | BrowserContext | 5 | 8 | yes | yes | yes |
| `toBeNaN` | GenericAssertions | 5 | 8 | yes | yes | yes |
| `callTool` | WebMCP | 4 | 272 | **no** | **no** | **no** |
| `setDefaultTimeout` | Page, BrowserContext | 4 | 13 | yes | yes | yes |
| `version` | Browser | 4 | 13 | yes | **no** | yes |
| `executablePath` | BrowserType | 4 | 12 | yes | yes | **no** |
| `setDefaultNavigationTimeout` | Page, BrowserContext | 4 | 11 | yes | yes | yes |
| `postDataBuffer` | Request | 4 | 11 | yes | yes | yes |
| `toHaveRole` | LocatorAssertions | 4 | 8 | yes | yes | yes |
| `windows` | ElectronApplication | 4 | 6 | yes | **no** | **no** |
| `connectOverCDP` | BrowserType | 4 | 4 | yes | **no** | yes |
| `contexts` | Browser | 4 | 4 | yes | yes | yes |
| `within` | Locator | 3 | 782 | yes | yes | **no** |
| `visible` | Locator | 3 | 43 | yes | yes | **no** |
| `onClose` | WebSocketRoute | 3 | 24 | yes | **no** | yes |
| `stopTracing` | Browser | 3 | 18 | **no** | **no** | **no** |
| `startTracing` | Browser | 3 | 17 | **no** | **no** | **no** |
| `serviceWorkers` | BrowserContext | 3 | 9 | yes | yes | yes |
| `video` | Page | 3 | 8 | yes | yes | yes |
| `launchPersistentContext` | BrowserType | 3 | 8 | yes | **no** | yes |
| `ariaSnapshot` | Page, Locator | 3 | 6 | yes | yes | yes |
| `toHaveId` | LocatorAssertions | 3 | 5 | yes | yes | yes |
| `isEditable` | Page, Frame, ElementHandle, Locator | 3 | 4 | yes | yes | yes |
| `dragAndDrop` | Page, Frame | 3 | 4 | yes | yes | yes |
| `pageErrors` | Page | 3 | 4 | yes | yes | yes |
| `items` | WebStorage | 2 | 123 | yes | yes | yes |
| `redirectedFrom` | Request | 2 | 11 | yes | yes | yes |
| `workers` | Page | 2 | 10 | yes | yes | yes |
| `isConnected` | Browser | 2 | 7 | yes | **no** | yes |
| `description` | Locator | 2 | 6 | yes | yes | **no** |
| `timing` | APIResponse, Request | 2 | 4 | yes | **no** | yes |
| `headerValues` | Response | 2 | 4 | yes | **no** | yes |
| `asElement` | JSHandle | 2 | 3 | yes | **no** | yes |
| `headersArray` | APIResponse, Request, Response | 2 | 3 | yes | yes | yes |
| `setStorageState` | BrowserContext | 2 | 3 | yes | **no** | yes |
| `timestamp` | ConsoleMessage | 2 | 2 | yes | **no** | **no** |
| `getProperty` | JSHandle | 2 | 2 | yes | **no** | yes |
| `owner` | FrameLocator | 2 | 2 | yes | yes | yes |
| `exposeBinding` | Page, BrowserContext | 2 | 2 | yes | **no** | yes |
| `browserWindow` | ElectronApplication | 2 | 2 | **no** | **no** | **no** |
| `unbind` | Browser | 2 | 2 | **no** | **no** | **no** |
| `startJSCoverage` | Coverage | 2 | 2 | yes | **no** | yes |
| `stopJSCoverage` | Coverage | 2 | 2 | yes | **no** | yes |
| `startChunk` | Tracing | 2 | 2 | yes | **no** | yes |
| `stopChunk` | Tracing | 2 | 2 | yes | **no** | yes |
| `fromServiceWorker` | Response | 1 | 17 | yes | yes | **no** |
| `worker` | ConsoleMessage | 1 | 9 | yes | yes | yes |
| `childFrames` | Frame | 1 | 7 | yes | **no** | yes |
| `redirectedTo` | Request | 1 | 6 | yes | yes | **no** |
| `isMultiple` | FileChooser | 1 | 2 | yes | yes | yes |
| `consoleMessages` | Page | 1 | 2 | yes | **no** | yes |
| `frameElement` | Frame | 1 | 1 | yes | **no** | yes |
| `setGeolocation` | BrowserContext | 1 | 1 | yes | yes | yes |
| `sizes` | Request | 1 | 1 | yes | **no** | yes |
| `parentFrame` | Frame | 1 | 1 | yes | **no** | yes |
| `isDetached` | Frame | 1 | 1 | yes | **no** | yes |
| `pdf` | Page | 1 | 1 | yes | yes | yes |
| `toHaveValues` | LocatorAssertions | 1 | 1 | yes | **no** | yes |
