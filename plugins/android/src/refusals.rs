//! What devices refuse, and what lets them.

/// Some makers have a switch of their own for what adb may do otherwise.
const SWITCH: &str = "the maker of this phone does not let adb do this. In Settings > Developer options, turn on \"USB debugging \
                      (Security settings)\" or \"Disable permission monitoring\", whichever is there";

const REFUSALS: &[(&str, &str)] = &[
    ("INJECT_EVENTS", SWITCH),
    ("WRITE_SECURE_SETTINGS", SWITCH),
    ("GRANT_RUNTIME_PERMISSIONS", SWITCH),
    (
        "INSTALL_FAILED_USER_RESTRICTED",
        "the phone asks whether adb may install apps, or forbids it. Tap Install there, or turn on \"Install via USB\" in Settings > \
         Developer options",
    ),
    (
        "INSTALL_FAILED_VERIFICATION_FAILURE",
        "Play Protect stopped the installation. Turn off \"Verify apps over USB\" in Settings > Developer options",
    ),
    (
        "INSTALL_FAILED_NO_MATCHING_ABIS",
        "the app has no code for the processor of this device. Phones need arm64-v8a, and most emulators x86_64",
    ),
    ("INSTALL_FAILED_OLDER_SDK", "the app needs a newer Android than this device has"),
    ("INSTALL_FAILED_INSUFFICIENT_STORAGE", "there is not enough room on the device"),
];

/// The next step for an error that a device gives, if there is one.
pub fn explained(said: &str) -> Option<String> {
    let (_, step) = REFUSALS.iter().find(|(name, _)| said.contains(name))?;
    Some(format!("{step}. ({})", said.lines().find(|line| !line.trim().is_empty()).unwrap_or_default().trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_to_turn_on() {
        let refused = "java.lang.SecurityException: Injecting to another application requires INJECT_EVENTS permission";
        assert!(explained(refused).unwrap().contains("USB debugging (Security settings)"));
        let refused = "Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]";
        let step = explained(refused).unwrap();
        assert!(step.contains("Install via USB") && step.ends_with(&format!("({refused})")), "{step}");
        assert_eq!(explained("Failure [INSTALL_FAILED_INVALID_APK]"), None);
    }
}
