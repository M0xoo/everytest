//! Shortcuts as Chromium expects them.

use everytest_web::keys::{ALT, CONTROL, META, SHIFT};

/// What macOS itself makes of a shortcut before an app sees it. Browsers elsewhere know theirs.
pub fn mac_commands(modifiers: u8, code: &str) -> &'static [&'static str] {
    let extends = modifiers & SHIFT != 0;
    let known = MAC_COMMANDS.iter().find(|(held, name, ..)| *held == modifiers & !SHIFT && *name == code);
    known.map_or(&[], |(_, _, plain, shifted)| if extends { shifted } else { plain })
}

type Commands = &'static [&'static str];

/// The modifiers besides shift, the key, and what it does without and with shift.
const MAC_COMMANDS: &[(u8, &str, Commands, Commands)] = &[
    (0, "Home", &["scrollToBeginningOfDocument"], &["moveToBeginningOfDocumentAndModifySelection"]),
    (0, "End", &["scrollToEndOfDocument"], &["moveToEndOfDocumentAndModifySelection"]),
    (0, "PageUp", &["scrollPageUp"], &["pageUpAndModifySelection"]),
    (0, "PageDown", &["scrollPageDown"], &["pageDownAndModifySelection"]),
    (META, "KeyA", &["selectAll"], &[]),
    (META, "KeyC", &["copy"], &[]),
    (META, "KeyV", &["paste"], &[]),
    (META, "KeyX", &["cut"], &[]),
    (META, "KeyZ", &["undo"], &["redo"]),
    (META, "Backspace", &["deleteToBeginningOfLine"], &["deleteToBeginningOfLine"]),
    (META, "ArrowLeft", &["moveToLeftEndOfLine"], &["moveToLeftEndOfLineAndModifySelection"]),
    (META, "ArrowRight", &["moveToRightEndOfLine"], &["moveToRightEndOfLineAndModifySelection"]),
    (META, "ArrowUp", &["moveToBeginningOfDocument"], &["moveToBeginningOfDocumentAndModifySelection"]),
    (META, "ArrowDown", &["moveToEndOfDocument"], &["moveToEndOfDocumentAndModifySelection"]),
    (ALT, "Backspace", &["deleteWordBackward"], &["deleteWordBackward"]),
    (ALT, "Delete", &["deleteWordForward"], &["deleteWordForward"]),
    (ALT, "ArrowLeft", &["moveWordLeft"], &["moveWordLeftAndModifySelection"]),
    (ALT, "ArrowRight", &["moveWordRight"], &["moveWordRightAndModifySelection"]),
    (ALT, "ArrowUp", &["moveBackward", "moveToBeginningOfParagraph"], &["moveParagraphBackwardAndModifySelection"]),
    (ALT, "ArrowDown", &["moveForward", "moveToEndOfParagraph"], &["moveParagraphForwardAndModifySelection"]),
    (ALT, "PageUp", &["pageUp"], &["pageUp"]),
    (ALT, "PageDown", &["pageDown"], &["pageDown"]),
    (CONTROL, "KeyA", &["moveToBeginningOfParagraph"], &["moveToBeginningOfParagraphAndModifySelection"]),
    (CONTROL, "KeyB", &["moveBackward"], &["moveBackwardAndModifySelection"]),
    (CONTROL, "KeyD", &["deleteForward"], &["deleteForward"]),
    (CONTROL, "KeyE", &["moveToEndOfParagraph"], &["moveToEndOfParagraphAndModifySelection"]),
    (CONTROL, "KeyF", &["moveForward"], &["moveForwardAndModifySelection"]),
    (CONTROL, "KeyH", &["deleteBackward"], &["deleteBackward"]),
    (CONTROL, "KeyK", &["deleteToEndOfParagraph"], &["deleteToEndOfParagraph"]),
    (CONTROL, "KeyN", &["moveDown"], &["moveDownAndModifySelection"]),
    (CONTROL, "KeyP", &["moveUp"], &["moveUpAndModifySelection"]),
    (CONTROL, "KeyT", &["transpose"], &["transpose"]),
    (CONTROL, "KeyV", &["pageDown"], &["pageDownAndModifySelection"]),
    (CONTROL, "KeyY", &["yank"], &["yank"]),
    (CONTROL, "Backspace", &["deleteBackwardByDecomposingPreviousCharacter"], &["deleteBackwardByDecomposingPreviousCharacter"]),
    (CONTROL, "ArrowLeft", &["moveToLeftEndOfLine"], &["moveToLeftEndOfLineAndModifySelection"]),
    (CONTROL, "ArrowRight", &["moveToRightEndOfLine"], &["moveToRightEndOfLineAndModifySelection"]),
    (CONTROL, "ArrowUp", &["scrollPageUp"], &[]),
    (CONTROL, "ArrowDown", &["scrollPageDown"], &[]),
];
