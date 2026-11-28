//! macOS: running application bundles, Finder windows and browser tabs through Apple
//! events, icons from NSWorkspace, and the native open panel.

use super::{Found, OpenNow, Scan};
use crate::i18n::tr;
use crate::icons::{self, Source};
use crate::store::{Kind, Result};
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace};
use std::collections::HashSet;
use std::process::Command;

/// Browsers whose tabs can be read through Apple events, by bundle identifier.
const BROWSERS: &[&str] = &[
    "com.apple.Safari",
    "com.google.Chrome",
    "com.brave.Browser",
    "com.microsoft.edgemac",
    "com.vivaldi.Vivaldi",
];

pub fn scan(_all_tabs: bool) -> Scan {
    let mut scan = Scan::default();
    scan.found
        .extend(programs().into_iter().map(|(name, target)| Found {
            kind: Kind::Program,
            name,
            target,
        }));
    match finder_folders() {
        Ok(folders) => scan.found.extend(folders.into_iter().map(|target| Found {
            kind: Kind::Folder,
            name: leaf(&target),
            target,
        })),
        Err(error) => scan.notes.push(tr!("Finder folders: {0}", error)),
    }
    match browser_tabs() {
        Ok(links) => scan.found.extend(links.into_iter().filter_map(|target| {
            let host = url::Url::parse(&target).ok()?.host_str()?.to_owned();
            Some(Found {
                kind: Kind::Link,
                name: host,
                target,
            })
        })),
        Err(error) => scan.notes.push(tr!("Browser tabs: {0}", error)),
    }
    scan
}

pub fn open_now(kinds: &[Kind]) -> OpenNow {
    OpenNow {
        programs: if kinds.contains(&Kind::Program) {
            programs().into_iter().map(|(_, target)| target).collect()
        } else {
            Vec::new()
        },
        folders: if kinds.contains(&Kind::Folder) {
            finder_folders().unwrap_or_default()
        } else {
            Vec::new()
        },
        links: if kinds.contains(&Kind::Link) {
            browser_tabs().unwrap_or_default()
        } else {
            Vec::new()
        },
    }
}

pub fn icon(kind: Kind, target: &str) -> Option<Source> {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
    use objc2_foundation::{NSDictionary, NSString};

    if kind == Kind::Link {
        return None;
    }
    objc2::rc::autoreleasepool(|_| {
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(target));
        let tiff = image.TIFFRepresentation()?;
        // The TIFF holds every size. Encode the smallest one that still covers the icon.
        let reps = NSBitmapImageRep::imageRepsWithData(&tiff);
        let rep = (0..reps.count())
            .filter_map(|index| {
                reps.objectAtIndex(index)
                    .downcast::<NSBitmapImageRep>()
                    .ok()
            })
            .filter(|rep| rep.pixelsWide() >= 64)
            .min_by_key(|rep| rep.pixelsWide())?;
        let png = unsafe {
            // The properties dictionary is empty, which the API accepts for PNG output.
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        }?;
        icons::decode_png(&png.to_vec())
    })
}

pub fn pick_path(
    ui: &crate::MainWindow,
    folder: bool,
    done: impl FnOnce(crate::MainWindow, std::result::Result<Option<String>, String>) + Send + 'static,
) {
    use slint::ComponentHandle;

    // AppKit panels must run on the main thread, where the Slint event loop also runs.
    let dialog = rfd::FileDialog::new();
    let path = if folder {
        dialog.pick_folder()
    } else {
        dialog.pick_file()
    };
    let result = path
        .map(|path| {
            path.into_os_string()
                .into_string()
                .map_err(|_| tr!("The selected path is not valid Unicode."))
        })
        .transpose();
    done(ui.clone_strong(), result);
}

pub fn installed() -> Vec<Found> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let folders = [
        Some("/Applications".into()),
        Some("/Applications/Utilities".into()),
        Some("/System/Applications".into()),
        Some("/System/Applications/Utilities".into()),
        home.map(|home| home.join("Applications")),
    ];
    folders
        .into_iter()
        .flatten()
        .filter_map(|folder: std::path::PathBuf| std::fs::read_dir(folder).ok())
        .flat_map(|listing| listing.flatten())
        .filter_map(|entry| {
            let path = entry.path();
            let bundle = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
            if !bundle || !path.is_dir() {
                return None;
            }
            Some(Found {
                kind: Kind::Program,
                name: path.file_stem()?.to_str()?.to_owned(),
                target: path.to_str()?.to_owned(),
            })
        })
        .collect()
}

fn leaf(path: &str) -> String {
    std::path::Path::new(path.trim_end_matches('/'))
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
        .to_owned()
}

fn running_bundles() -> HashSet<String> {
    objc2::rc::autoreleasepool(|_| {
        let applications = NSWorkspace::sharedWorkspace().runningApplications();
        (0..applications.count())
            .filter_map(|index| {
                let application: objc2::rc::Retained<NSRunningApplication> =
                    applications.objectAtIndex(index);
                application.bundleIdentifier().map(|id| id.to_string())
            })
            .collect()
    })
}

/// Runs an AppleScript and returns its non-empty output lines.
///
/// The first run asks the user to allow Fast Workflows to control Finder or the browser.
fn osascript(lines: &[String]) -> Result<Vec<String>> {
    let mut command = Command::new("/usr/bin/osascript");
    for line in lines {
        command.arg("-e").arg(line);
    }
    let output = command.output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .trim()
            .to_owned()
            .into());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

fn finder_folders() -> Result<Vec<String>> {
    let script = [
        "set out to \"\"",
        "tell application id \"com.apple.finder\"",
        "repeat with w in (every Finder window)",
        "try",
        "set out to out & POSIX path of (target of w as alias) & linefeed",
        "end try",
        "end repeat",
        "end tell",
        "return out",
    ]
    .map(str::to_owned);
    let mut folders = osascript(&script)?;
    for folder in &mut folders {
        // Finder reports folders with a trailing slash. The root stays "/".
        if folder.len() > 1 {
            folder.truncate(folder.trim_end_matches('/').len());
        }
    }
    Ok(folders)
}

/// URLs of every tab in running browsers. Browsers that are not running are skipped, so
/// the scan never launches one.
fn browser_tabs() -> Result<Vec<String>> {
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
        .filter(|url| crate::launch::validate_target(Kind::Link, url).is_ok())
        .collect())
}

fn programs() -> Vec<(String, String)> {
    objc2::rc::autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let applications = workspace.runningApplications();
        let mut seen = HashSet::new();
        let mut rows = Vec::new();
        for index in 0..applications.count() {
            let application = applications.objectAtIndex(index);
            if application.activationPolicy() != NSApplicationActivationPolicy::Regular
                || application.processIdentifier() == std::process::id() as i32
            {
                continue;
            }
            let Some(target) = application
                .bundleURL()
                .and_then(|url| url.path())
                .map(|path| path.to_string())
            else {
                continue;
            };
            if seen.insert(target.clone()) {
                let name = application
                    .localizedName()
                    .map(|name| name.to_string())
                    .unwrap_or_else(|| target.clone());
                rows.push((name, target));
            }
        }
        rows.sort_unstable();
        rows
    })
}
