import { test } from "../fixtures";
import { login, restoreSqliteSnapshot } from "../util-test";

for (let round = 1; round <= 12; round++)
test(`probe ${round}`, async ({ page }) => {
  await restoreSqliteSnapshot(page);
  const told = [];
  page.on("console", (message) => message.text().startsWith("TOLD ") && told.push(message.text().slice(5)));
  await page.addInitScript(() => {
    const tell = (what) => console.log(`TOLD ${Date.now()} ${what}`);
    tell("page starts");
    const days = (text) => /"keepDataPeriodDays":("?-?\d+"?|null)/.exec(text)?.[1];
    const Real = window.WebSocket;
    window.WebSocket = class extends Real {
      constructor(...given) {
        super(...given);
        this.addEventListener("message", ({ data }) => typeof data === "string" && days(data) && tell(`server says ${days(data)}`));
      }
      send(data) {
        if (typeof data === "string" && /"[gs]etSettings"/.test(data)) tell(`page ${/"[gs]etSettings"/.exec(data)[0]} ${days(data) ?? ""}`);
        return super.send(data);
      }
    };
    const field = () => document.querySelector("#keepDataPeriodDays");
    let was;
    const look = () => {
      const is = field()?.value;
      if (is !== was) tell(`field shows ${(was = is)}`);
      requestAnimationFrame(look);
    };
    requestAnimationFrame(look);
    addEventListener("input", (event) => event.target.id === "keepDataPeriodDays" && tell(`input ${event.target.value}`), true);
    addEventListener("click", (event) => tell(`click ${event.target.textContent.trim().slice(0, 12)}, field ${field()?.value}`), true);
  });
  const field = page.locator("#keepDataPeriodDays");
  const name = page.getByPlaceholder("Username");
  await page.goto("./settings/monitor-history");
  await Promise.race([field.waitFor(), name.waitFor()]);
  if (await name.isVisible()) await login(page);
  await field.waitFor();
  await field.fill("30");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  told.push(`${Date.now()} RELOAD`);
  await page.reload();
  await page.waitForTimeout(1500);
  const start = Number(told[0].split(" ")[0]);
  const lines = told.map((line) => `${Number(line.split(" ")[0]) - start} ${line.split(" ").slice(1).join(" ")}`);
  console.log(`PROBE ${(await field.inputValue()) === "30" ? "ok" : "BAD"} | ${lines.join(" | ")}`);
});
