"""Puts mistakes into the sources of the desktop plugin: with PLANTED=<action>, that action does nothing and says that it went well.

    python3 plant.py mac|windows|linux

Only for a copy that is thrown away.
"""

import sys
from pathlib import Path

source = Path(__file__).parents[2] / "plugins/desktop/src" / {"mac": "app.rs", "windows": "windows/app.rs", "linux": "linux/app.rs"}[sys.argv[1]]
PLANTS = {
    "async fn double_touch(&self, finger: &Finger) -> Result<bool> {": ("double", "Ok(true)"),
    "async fn touch(&self, finger: &Finger) -> Result<bool> {": ("click", "Ok(true)"),
    "pub async fn open_menu(&self, element: usize) -> Result<()> {": ("context", "Ok(())"),
    "async fn press(&self, key: &str) -> Result<()> {": ("key", "Ok(())"),
    "async fn type_text(&self, text: &str) -> Result<()> {": ("text", "Ok(())"),
    "async fn set_text(&self, text: &str) -> Result<()> {": ("text", "Ok(())"),
    "async fn scroll(&self, from: Point, to: Point) -> Result<()> {": ("scroll", "Ok(())"),
    "async fn show(&self, element: usize) -> Result<bool> {": ("scroll", "Ok(true)"),
    "pub async fn choose(&self, path: Vec<String>, end: Instant) -> Result<()> {": ("menu", "Ok(())"),
    "async fn drag(&self, finger: &Finger) -> Result<bool> {": ("drag", "Ok(true)"),
}
if sys.argv[1] == "linux":
    # there the wheel is a part of touch
    del PLANTS["async fn scroll(&self, from: Point, to: Point) -> Result<()> {"]
text = source.read_text(encoding="utf-8")
for line, (action, answer) in PLANTS.items():
    if text.count(line) != 1:
        sys.exit(f"{source} has not one `{line}`")
    only = " && finger.path.len() == 1" if action == "click" else ""
    text = text.replace(line, f'{line}\nif std::env::var("PLANTED").is_ok_and(|planted| planted == "{action}"){only} {{ return {answer}; }}')
source.write_text(text, encoding="utf-8")
