# Fast Workflows design QA

final result: blocked

The historical captures support a regression review. The repository supplies no approved visual target for the current UI, and the native app could not connect to the available Wayland or X11 display from this session.

## Evidence

- Source captures came from `TestResults/ui-audit/` in this checkout. The tracked README demo is a separate 960 × 540 recording still with different content and was unsuitable for a same-state comparison.
- Current implementation captures came from the Slint software renderer in `/tmp/fast-workflows-qa.wrvkAK/en/` and `/tmp/fast-workflows-qa.wrvkAK/he/`. The matched primary captures are 1080 × 720 pixels and logical units at scale 1. Compact capture was compared at 760 × 540 at scale 1. CSS viewport and browser device density are inapplicable to the native app.
- Full views place the historical capture left and current capture right. The [home overview](/tmp/fast-workflows-qa.wrvkAK/home-overview.png), [launch selection](/tmp/fast-workflows-qa.wrvkAK/launch-overview.png), [Hebrew home](/tmp/fast-workflows-qa.wrvkAK/home-he-overview.png), [Hebrew details](/tmp/fast-workflows-qa.wrvkAK/details-he-overview.png), [dark home](/tmp/fast-workflows-qa.wrvkAK/home-dark-overview.png), and [compact capture](/tmp/fast-workflows-qa.wrvkAK/capture-minimum-overview.png) show the matched states. Dark home has a historical notification that is absent in the current capture.
- The full-resolution crops place the historical view above the current view. They cover [home cards and search](/tmp/fast-workflows-qa.wrvkAK/home-detail.png), [item controls](/tmp/fast-workflows-qa.wrvkAK/details-detail.png), [workspace settings](/tmp/fast-workflows-qa.wrvkAK/workspace-settings-detail.png), and [launch rows](/tmp/fast-workflows-qa.wrvkAK/launch-detail.png).

## Findings

- The README instructed users to reorder with arrows beside each row. The rendered item list uses an Actions menu with Move up and Move down. Updated the README to match. The implementation already exposed both actions, and the existing UI test exercised item ordering.
- The narrower search field, taller cards, and updated Launch and Details actions match the changes in the workspace navigation history. The item controls and removal of Category match the command-menu and category-removal changes. No visual rework was warranted from these historical comparisons.
- Heading weight, row text, and truncation were inspected in the focused comparisons. The latest settings dialog has a larger heading and a visibly red destructive action. The light and dark palettes retain their respective surface and text hierarchy. Resource icons remain crisp and aligned in the rendered fixtures. Actual OS-provided application icons and assistive technology behavior remain unverified.
- Hebrew layout mirrors the navigation and controls and translates the workspace count and empty card copy visible in the current fixtures. Temporary file paths differ between runs. Compact capture shows its primary controls and save action within the viewport.
- No actionable P0–P2 visual discrepancy was established against the available baselines. No visual fixes were made.

## Verification and remaining checks

- Automated tests covered workspace callbacks, item ordering, launch selection, capture staging, preferences, and legacy storage. Rendered previews exercised English and Hebrew app states, including dark theme and compact layouts.
- Native startup attempts returned display connection errors. Actual desktop launch, native permission prompts, external resource handoff, OS integrations, and Windows and macOS runtime behavior remain unverified.
- Use an approved, current visual target for formal fidelity sign-off. Verify the native window, focus order, and external handoff in a working desktop session.
