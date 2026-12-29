// Puts mistakes into the sources of EveryTest, to prove that compare.mjs sees them: with PLANTED=<action>, that action does nothing
// and says that it went well. Only for a copy that is thrown away.
import { readFileSync, writeFileSync } from 'node:fs';

const root = `${import.meta.dirname}/../../..`;
const is = (action) => `std::env::var("PLANTED").is_ok_and(|planted| planted == "${action}")`;
const plants = [
  ['plugins/chromium/src/input.rs', 'fn mouse(&self, kind: &str, button: Option<Button>, count: u32) -> Pending {', `let kind = if ${is('click')} { "mouseMoved" } else { kind };`],
  ['plugins/chromium/src/input.rs', 'fn key_event(&self, kind: &str, modifiers: u8, key: &Key, repeats: bool, commands: &[&str]) -> Pending {', `let kind = if ${is('key')} { "keyUp" } else { kind };`],
  ['plugins/chromium/src/input.rs', 'reacted([self.send("Input.insertText", json!({ "text": text }))]).await?;', `if ${is('text')} { return Ok(Typed { is_secret }); }`, 'before'],
  ['plugins/chromium/src/input.rs', 'pub async fn wheel(&self, x: f64, y: f64) -> Result<()> {', `if ${is('scroll')} { return Ok(()); }`],
  ['plugins/chromium/src/input.rs', 'async fn drag_event(&self, kind: &str) -> Result<()> {', `if ${is('drag')} { return Ok(()); }`],
  ['crates/engine/src/native/electron.rs', '"evaluate" | "evaluateHandle" => return', `"evaluate" if ${is('menu')} => Value::Undefined,`, 'before'],
];
for (const [file, line, code, where] of plants) {
  const source = readFileSync(`${root}/${file}`, 'utf8');
  if (source.split(line).length !== 2) throw new Error(`${file} has not one \`${line}\``);
  writeFileSync(`${root}/${file}`, source.replace(line, () => (where ? `${code}\n${line}` : `${line}\n${code}`)));
}
