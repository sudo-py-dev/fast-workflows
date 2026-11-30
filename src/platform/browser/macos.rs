//! Live Safari and Chromium tabs through Apple Events.

use super::{Found, link};

const BROWSERS: &[&str] = &[
    "com.apple.Safari",
    "com.google.Chrome",
    "com.brave.Browser",
    "com.microsoft.edgemac",
    "com.vivaldi.Vivaldi",
    "org.chromium.Chromium",
];

/// URLs of every tab in running browsers. Browsers that are not running are skipped, so
/// the scan never launches one.
pub(super) fn tabs() -> crate::store::Result<Vec<Found>> {
    use crate::platform::macos::{osascript, running_bundles};
    let running = running_bundles();
    let mut script = vec!["set out to \"\"".to_owned()];
    for id in BROWSERS.iter().filter(|id| running.contains(**id)) {
        script.push(format!("tell application id \"{id}\""));
        script.extend(
            [
                "repeat with w in windows",
                "repeat with t in tabs of w",
                "try",
                "set out to out & (URL of t) & linefeed",
                "end try",
                "end repeat",
                "end repeat",
                "end tell",
            ]
            .map(str::to_owned),
        );
    }
    if script.len() == 1 {
        return Ok(Vec::new());
    }
    script.push("return out".to_owned());
    Ok(osascript(&script)?
        .into_iter()
        .filter_map(|url| link(url, None))
        .collect())
}
