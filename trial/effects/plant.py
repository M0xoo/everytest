"""Builds into EveryTest's source: the action that PLANTED names does nothing and says it did. python3 plant.py <native/browser.rs>"""

import sys
from pathlib import Path

source = Path(sys.argv[1])
text = source.read_text(encoding="utf-8")
LINE = "            let done = |_: Option<Json>| Value::Undefined;\n"
start = text.index("impl Host for Locator {")
at = text.index(LINE, start) + len(LINE)
if "            Ok(match &*method {" != text[at:].split("\n", 1)[0]:
    sys.exit(f"{source} does not go on as expected")
PLANT = """            if std::env::var("PLANTED").is_ok_and(|planted| planted == *method) {
                use std::io::Write;
                let mut log = std::fs::OpenOptions::new().create(true).append(true).open(std::env::var("PLANT_LOG").unwrap()).unwrap();
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
                writeln!(log, "{} {now}", &*method).unwrap();
                return Ok(Value::Undefined);
            }
"""
source.write_text(text[:at] + PLANT + text[at:], encoding="utf-8")
