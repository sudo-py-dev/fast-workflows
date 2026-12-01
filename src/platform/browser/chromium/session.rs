//! Decode Chromium's unencrypted SNSS log into current tab URLs.

use super::super::{Found, link};
use std::collections::{BTreeMap, HashSet};

#[derive(Default)]
struct ChromiumTab {
    window: i32,
    position: Option<i32>,
    selected: Option<i32>,
    pages: BTreeMap<i32, (String, Option<String>)>,
}

impl ChromiumTab {
    fn prune(&mut self, index: i32, count: i32) -> Option<()> {
        let end = index.checked_add(count)?;
        if index < 0 || count <= 0 {
            return None;
        }
        if let Some(selected) = &mut self.selected {
            if *selected >= end {
                *selected -= count;
            } else if *selected >= index {
                *selected = index - 1;
            }
        }
        self.pages = std::mem::take(&mut self.pages)
            .into_iter()
            .filter_map(|(at, page)| {
                if at < index {
                    Some((at, page))
                } else if at >= end {
                    Some((at - count, page))
                } else {
                    None
                }
            })
            .collect();
        Some(())
    }
}

pub(super) fn decode(bytes: &[u8], all_tabs: bool) -> Option<Vec<Found>> {
    // Chromium's unencrypted SNSS versions 1 and 3. Version 3 requires a
    // marker after the initial state. Later encrypted variants use native APIs.
    let mut bytes = bytes.strip_prefix(b"SNSS")?;
    let version = take_i32(&mut bytes)?;
    if !matches!(version, 1 | 3) {
        return None;
    }
    let mut ready = version == 1;
    let mut tabs = BTreeMap::<i32, ChromiumTab>::new();
    let mut selected_tabs = BTreeMap::new();
    let mut closed_windows = HashSet::new();
    while let Some((size, rest)) = bytes.split_first_chunk::<2>() {
        let size = u16::from_le_bytes(*size) as usize;
        // The browser can append a record while we are reading. A partial
        // trailing record cannot supply any tab state.
        let Some((command, remaining)) = rest.split_at_checked(size) else {
            break;
        };
        bytes = remaining;
        let (&id, mut payload) = command.split_first()?;
        match id {
            0 => {
                let window = take_i32(&mut payload)?;
                tabs.entry(take_i32(&mut payload)?).or_default().window = window;
            }
            2 => {
                let tab = tabs.entry(take_i32(&mut payload)?).or_default();
                tab.position = Some(take_i32(&mut payload)?);
            }
            5 => {
                let tab = tabs.entry(take_i32(&mut payload)?).or_default();
                let index = take_i32(&mut payload)?;
                tab.pages.retain(|at, _| *at < index);
            }
            6 => {
                let payload_size = usize::try_from(take_i32(&mut payload)?).ok()?;
                if payload_size != payload.len() {
                    return None;
                }
                let tab = tabs.entry(take_i32(&mut payload)?).or_default();
                let index = take_i32(&mut payload)?;
                let url = std::str::from_utf8(pickle_string(&mut payload, 1)?)
                    .ok()?
                    .to_owned();
                let title = String::from_utf16(
                    &pickle_string(&mut payload, 2)?
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| u16::from_le_bytes(*pair))
                        .collect::<Vec<_>>(),
                )
                .ok();
                tab.pages.insert(index, (url, title));
            }
            7 => {
                let tab = tabs.entry(take_i32(&mut payload)?).or_default();
                tab.selected = Some(take_i32(&mut payload)?);
            }
            8 => {
                selected_tabs.insert(take_i32(&mut payload)?, take_i32(&mut payload)?);
            }
            16 => {
                tabs.remove(&take_i32(&mut payload)?);
            }
            17 => {
                closed_windows.insert(take_i32(&mut payload)?);
            }
            11 | 24 => {
                let tab = tabs.entry(take_i32(&mut payload)?).or_default();
                let index = if id == 24 { take_i32(&mut payload)? } else { 0 };
                tab.prune(index, take_i32(&mut payload)?)?;
            }
            255 => ready = true,
            _ => {}
        }
    }
    if !ready {
        return None;
    }
    let mut tabs: Vec<_> = tabs.into_values().collect();
    tabs.sort_by_key(|tab| (tab.window, tab.position));
    Some(
        tabs.into_iter()
            .filter_map(|mut tab| {
                if tab.window <= 0
                    || closed_windows.contains(&tab.window)
                    || (!all_tabs
                        && !tab.position.is_some_and(|position| {
                            selected_tabs.get(&tab.window) == Some(&position)
                        }))
                {
                    return None;
                }
                let (url, title) = tab.pages.remove(&tab.selected?)?;
                link(url, title.as_deref())
            })
            .collect(),
    )
}

fn take_i32(bytes: &mut &[u8]) -> Option<i32> {
    let (value, rest) = bytes.split_first_chunk::<4>()?;
    *bytes = rest;
    Some(i32::from_le_bytes(*value))
}

fn pickle_string<'a>(bytes: &mut &'a [u8], unit: usize) -> Option<&'a [u8]> {
    let length = usize::try_from(take_i32(bytes)?).ok()?.checked_mul(unit)?;
    let (padded, rest) = bytes.split_at_checked(length.checked_next_multiple_of(4)?)?;
    *bytes = rest;
    padded.get(..length)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(file: &mut Vec<u8>, id: u8, payload: &[u8]) {
        file.extend_from_slice(&u16::try_from(payload.len() + 1).unwrap().to_le_bytes());
        file.push(id);
        file.extend_from_slice(payload);
    }

    fn fields(file: &mut Vec<u8>, id: u8, values: &[i32]) {
        let bytes: Vec<_> = values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        command(file, id, &bytes);
    }

    fn navigation(file: &mut Vec<u8>, tab: i32, index: i32, url: &str, title: &str) {
        let mut payload = Vec::new();
        for value in [tab, index, url.len() as i32] {
            payload.extend_from_slice(&value.to_le_bytes());
        }
        payload.extend_from_slice(url.as_bytes());
        payload.resize(payload.len().next_multiple_of(4), 0);
        let title: Vec<_> = title.encode_utf16().collect();
        payload.extend_from_slice(&(title.len() as i32).to_le_bytes());
        payload.extend(title.into_iter().flat_map(u16::to_le_bytes));
        payload.resize(payload.len().next_multiple_of(4), 0);
        let mut pickle = (payload.len() as i32).to_le_bytes().to_vec();
        pickle.extend(payload);
        command(file, 6, &pickle);
    }

    #[test]
    fn chromium_reads_selected_navigation_and_ignores_closed_tabs() {
        let mut file = b"SNSS\x03\0\0\0".to_vec();
        for (id, window, position) in [(1, 10, 0), (2, 10, 1), (3, 10, 2), (4, 20, 0), (5, 10, 3)] {
            fields(&mut file, 0, &[window, id]);
            fields(&mut file, 2, &[id, position]);
            navigation(&mut file, id, 0, "https://example.com/old", "Old");
            fields(&mut file, 7, &[id, 0]);
        }
        navigation(&mut file, 1, 1, "https://example.com/current", "Café");
        navigation(&mut file, 1, 2, "https://example.com/forward", "Forward");
        fields(&mut file, 7, &[1, 1]);
        fields(&mut file, 24, &[1, 0, 1]);
        navigation(&mut file, 2, 0, "https://example.org/inactive", "Inactive");
        navigation(&mut file, 5, 0, "chrome://settings", "Settings");
        fields(&mut file, 8, &[10, 0]);
        fields(&mut file, 16, &[3]);
        fields(&mut file, 17, &[20]);
        assert!(decode(&file, true).is_none());
        command(&mut file, 255, &[]);
        file.extend_from_slice(&[20, 0, 6]); // A partially appended record.

        let all = decode(&file, true).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].target, "https://example.com/current");
        assert_eq!(all[0].name, "Café");
        assert_eq!(all[1].target, "https://example.org/inactive");
        let active = decode(&file, false).unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].target, all[0].target);
        assert!(decode(b"SNSS\x05\0\0\0", true).is_none());
    }
}
