use super::programs::image_path;
use crate::launch::validate_target;
use crate::store::Kind;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationSelectionItemPattern,
    IUIAutomationValuePattern, TreeScope_Descendants, UIA_ControlTypePropertyId,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_SelectionItemPatternId,
    UIA_TabItemControlTypeId, UIA_ValuePatternId,
};
use windows::core::Result;
use windows_sys::Win32::Foundation::{HWND as RawWindow, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // The scan initialized COM on this thread before constructing this guard.
        unsafe { CoUninitialize() };
    }
}

unsafe extern "system" fn collect_visible_window(window: RawWindow, context: LPARAM) -> i32 {
    // EnumWindows supplies the handle and the pointer to our thread-local output vector.
    let windows = unsafe { &mut *(context as *mut VisibleWindows) };
    let mut pid = 0u32;
    unsafe {
        if IsWindowVisible(window) != 0 && GetWindowThreadProcessId(window, &mut pid) != 0 {
            windows.push((HWND(window), pid));
        }
    }
    1
}

type VisibleWindows = Vec<(HWND, u32)>;

fn browser_process(pid: u32) -> bool {
    image_path(pid).is_some_and(|path| {
        Path::new(&path)
            .file_stem()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                ["chrome", "msedge", "brave"]
                    .iter()
                    .any(|browser| name.eq_ignore_ascii_case(browser))
            })
    })
}

struct TabRestore(IUIAutomationSelectionItemPattern);
impl Drop for TabRestore {
    fn drop(&mut self) {
        // Restore the original tab even if a later element goes stale.
        unsafe {
            if self
                .0
                .CurrentIsSelected()
                .is_ok_and(|selected| !selected.as_bool())
            {
                let _ = self.0.Select();
            }
        }
    }
}

fn chrome_element(
    automation: &IUIAutomation,
    window: &IUIAutomationElement,
    element: &IUIAutomationElement,
) -> Result<bool> {
    // Only use controls outside page documents. Web pages may contain their own tab and edit controls.
    unsafe {
        let walker = automation.ControlViewWalker()?;
        let mut parent = walker.GetParentElement(element)?;
        for _ in 0..32 {
            if automation.CompareElements(&parent, window)?.as_bool() {
                return Ok(true);
            }
            if parent.CurrentControlType()? == UIA_DocumentControlTypeId {
                return Ok(false);
            }
            parent = walker.GetParentElement(&parent)?;
        }
    }
    Ok(false)
}

fn omnibox(
    automation: &IUIAutomation,
    window: &IUIAutomationElement,
) -> Result<Option<IUIAutomationValuePattern>> {
    unsafe {
        let edits = automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_EditControlTypeId.0),
        )?;
        let edits = window.FindAll(TreeScope_Descendants, &edits)?;
        for index in 0..edits.Length()? {
            let Ok(edit) = edits.GetElement(index) else {
                continue;
            };
            let is_address_bar = edit
                .CurrentClassName()
                .is_ok_and(|name| name.to_string().ends_with("OmniboxViewViews"))
                || edit
                    .CurrentName()
                    .is_ok_and(|name| name == "Address and search bar");
            if is_address_bar && chrome_element(automation, window, &edit).unwrap_or(false) {
                return edit.GetCurrentPatternAs(UIA_ValuePatternId).map(Some);
            }
        }
    }
    Ok(None)
}

fn read_stable(
    value: &IUIAutomationValuePattern,
    selected: &IUIAutomationSelectionItemPattern,
) -> Result<Option<String>> {
    let start = Instant::now();
    let mut previous = None;
    let mut unchanged_since = start;
    while start.elapsed() < Duration::from_millis(1200) {
        // Both selected-state checks bracket the actual read.
        let address = unsafe {
            if !selected.CurrentIsSelected()?.as_bool() {
                return Ok(None);
            }
            let address = value.CurrentValue()?.to_string();
            if !selected.CurrentIsSelected()?.as_bool() {
                return Ok(None);
            }
            address
        };
        if previous.as_ref() != Some(&address) {
            unchanged_since = Instant::now();
            previous = Some(address);
        } else if unchanged_since.elapsed() >= Duration::from_millis(300) {
            return Ok(previous);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(None)
}

fn read_window(
    automation: &IUIAutomation,
    hwnd: HWND,
    all_tabs: bool,
    addresses: &mut Vec<String>,
) -> Result<bool> {
    unsafe {
        let window = automation.ElementFromHandle(hwnd)?;
        let Some(value) = omnibox(automation, &window)? else {
            return Ok(false);
        };
        if !all_tabs {
            addresses.push(value.CurrentValue()?.to_string());
            return Ok(true);
        }

        let tabs = automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_TabItemControlTypeId.0),
        )?;
        let tabs = window.FindAll(TreeScope_Descendants, &tabs)?;
        let tabs: Vec<IUIAutomationSelectionItemPattern> = (0..tabs.Length()?)
            .filter_map(|index| {
                let tab = tabs.GetElement(index).ok()?;
                chrome_element(automation, &window, &tab)
                    .ok()?
                    .then_some(())?;
                tab.GetCurrentPatternAs(UIA_SelectionItemPatternId).ok()
            })
            .collect();
        let Some(original) = tabs.iter().find(|tab| {
            tab.CurrentIsSelected()
                .is_ok_and(|selected| selected.as_bool())
        }) else {
            addresses.push(value.CurrentValue()?.to_string());
            return Ok(false);
        };
        let _restore = TabRestore(original.clone());
        let mut complete = true;
        for tab in &tabs {
            if !tab
                .CurrentIsSelected()
                .is_ok_and(|selected| selected.as_bool())
                && tab.Select().is_err()
            {
                complete = false;
                continue;
            }
            match read_stable(&value, tab) {
                Ok(Some(address)) => addresses.push(address),
                _ => complete = false,
            }
        }
        Ok(complete)
    }
}

pub struct BrowserScan {
    pub links: Vec<(String, String)>,
    pub incomplete: bool,
}

pub fn scan(all_tabs: bool, infer_scheme: bool) -> Result<BrowserScan> {
    // UI Automation is isolated on a worker thread with an MTA apartment.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _apartment = Apartment;
    let automation: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };
    let mut windows = VisibleWindows::new();
    // EnumWindows calls the callback synchronously before the vector can move or drop.
    unsafe {
        EnumWindows(
            Some(collect_visible_window),
            std::ptr::from_mut(&mut windows) as LPARAM,
        )
    };
    let mut processes = HashMap::new();
    let mut addresses = Vec::new();
    let mut incomplete = false;
    for (window, pid) in windows {
        if *processes.entry(pid).or_insert_with(|| browser_process(pid)) {
            incomplete |= read_window(&automation, window, all_tabs, &mut addresses) != Ok(true);
        }
    }
    let mut seen = HashSet::new();
    let links = addresses
        .into_iter()
        .filter_map(|address| {
            let address = if infer_scheme && !address.contains("://") && !address.is_empty() {
                format!("https://{address}")
            } else {
                address
            };
            validate_target(Kind::Link, &address).ok()?;
            let parsed = url::Url::parse(&address).ok()?;
            let host = parsed.host_str()?;
            if (infer_scheme && !host.contains('.')) || !seen.insert(address.clone()) {
                return None;
            }
            Some((host.to_owned(), address))
        })
        .collect();
    Ok(BrowserScan { links, incomplete })
}
