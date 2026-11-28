//! Application and file icons.
//!
//! Platform code finds an icon on a worker thread and returns pixels or a vetted file
//! path. The UI thread turns that into an image, caches it per target, and fills it into
//! every list that shows the item. Lists without a real icon show a symbol for the kind.

use crate::MainWindow;
use crate::app::AppState;
use crate::app::background;
use crate::store::Kind;
use slint::{Image, Model, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;

/// Icons are shown at up to 32 logical pixels, so 64 pixels covers 2x displays.
const SIZE: u32 = 64;
/// Icon files larger than this are ignored rather than decoded.
#[cfg(target_os = "linux")]
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// An icon found by platform code, ready to send to the UI thread.
pub enum Source {
    Pixels {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// An SVG file in a trusted icon directory, which Slint renders itself.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Svg(PathBuf),
}

type Key = (Kind, String);

thread_local! {
    static CACHE: RefCell<HashMap<Key, Option<Image>>> = RefCell::new(HashMap::new());
    static PENDING: RefCell<HashSet<Key>> = RefCell::new(HashSet::new());
}

/// Reads a PNG or SVG icon file within the size limit.
#[cfg(target_os = "linux")]
pub fn read_file(path: &Path) -> Option<Source> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    match path.extension()?.to_str()? {
        "png" => decode_png(&std::fs::read(path).ok()?),
        "svg" => Some(Source::Svg(path.to_owned())),
        _ => None,
    }
}

/// Decodes a PNG into RGBA pixels no larger than the icon size.
#[cfg(not(windows))]
pub fn decode_png(bytes: &[u8]) -> Option<Source> {
    let mut decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: 16 * 1024 * 1024,
        },
    );
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buffer).ok()?;
    let pixels = &buffer[..frame.buffer_size()];
    let rgba: Vec<u8> = match frame.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|[r, g, b]| [*r, *g, *b, 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|[gray, alpha]| [*gray, *gray, *gray, *alpha])
            .collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some(from_rgba(frame.width, frame.height, rgba))
}

/// Wraps RGBA pixels, shrinking them to the icon size with a box filter.
pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Source {
    let factor = (width.max(height) / SIZE).max(1);
    if factor == 1 {
        return Source::Pixels {
            width,
            height,
            rgba,
        };
    }
    let (out_width, out_height) = (width / factor, height / factor);
    let mut out = Vec::with_capacity((out_width * out_height * 4) as usize);
    for y in 0..out_height {
        for x in 0..out_width {
            let mut sum = [0u32; 4];
            for dy in 0..factor {
                for dx in 0..factor {
                    let index = (((y * factor + dy) * width + x * factor + dx) * 4) as usize;
                    for (channel, total) in sum.iter_mut().enumerate() {
                        *total += u32::from(rgba[index + channel]);
                    }
                }
            }
            out.extend(sum.map(|total| (total / (factor * factor)) as u8));
        }
    }
    Source::Pixels {
        width: out_width,
        height: out_height,
        rgba: out,
    }
}

fn to_image(source: Source) -> Option<Image> {
    match source {
        Source::Pixels {
            width,
            height,
            rgba,
        } => {
            if rgba.len() != (width * height * 4) as usize {
                return None;
            }
            let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
            buffer.make_mut_bytes().copy_from_slice(&rgba);
            Some(Image::from_rgba8(buffer))
        }
        Source::Svg(path) => Image::load_from_path(&path).ok(),
    }
}

fn cached(key: &Key) -> Option<Option<Image>> {
    CACHE.with(|cache| cache.borrow().get(key).cloned())
}

/// Puts cached icons into every visible list, then loads the missing ones in the
/// background and fills them in when they arrive.
pub fn fill(ui: &MainWindow) {
    let app = ui.app();
    let mut missing = Vec::new();
    macro_rules! patch {
        ($model:expr) => {{
            let model = $model;
            for index in 0..model.row_count() {
                let Some(mut row) = model.row_data(index) else {
                    continue;
                };
                let Some(kind) = Kind::from_index(row.kind_index) else {
                    continue;
                };
                let key = (kind, row.target.to_string());
                match cached(&key) {
                    Some(Some(icon)) if row.icon.size().width == 0 => {
                        row.icon = icon;
                        model.set_row_data(index, row);
                    }
                    Some(_) => {}
                    None => missing.push(key),
                }
            }
        }};
    }
    patch!(app.get_resources());
    patch!(app.get_capture_rows());
    patch!(app.get_staged_capture());
    patch!(app.get_picker_rows());
    patch!(app.get_open_programs());
    patch!(app.get_installed_rows());

    let missing: Vec<Key> = PENDING.with(|pending| {
        let mut pending = pending.borrow_mut();
        let mut unique = HashSet::new();
        missing
            .into_iter()
            .filter(|key| unique.insert(key.clone()) && pending.insert(key.clone()))
            .collect()
    });
    if missing.is_empty() {
        return;
    }
    let keys = missing.clone();
    let started = background(
        ui,
        "icon-loader",
        move || {
            keys.into_iter()
                .map(|(kind, target)| {
                    let icon = crate::platform::icon(kind, &target);
                    ((kind, target), icon)
                })
                .collect::<Vec<_>>()
        },
        |ui, icons| {
            for (key, source) in icons {
                PENDING.with(|pending| pending.borrow_mut().remove(&key));
                let image = source.and_then(to_image);
                CACHE.with(|cache| cache.borrow_mut().insert(key, image));
            }
            fill(&ui);
        },
    );
    if started.is_err() {
        PENDING.with(|pending| {
            let mut pending = pending.borrow_mut();
            for key in &missing {
                pending.remove(key);
            }
        });
    }
}

/// Loads every missing icon on the calling thread. Previews have no event loop to
/// deliver background results.
#[cfg(test)]
pub fn fill_now(ui: &MainWindow) {
    fill(ui);
    let keys: Vec<Key> = PENDING.with(|pending| pending.borrow_mut().drain().collect());
    for (kind, target) in keys {
        let image = crate::platform::icon(kind, &target).and_then(to_image);
        CACHE.with(|cache| cache.borrow_mut().insert((kind, target), image));
    }
    fill(ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_large_icons_with_a_box_filter() {
        let Source::Pixels {
            width,
            height,
            rgba,
        } = from_rgba(128, 128, vec![200; 128 * 128 * 4])
        else {
            panic!("expected pixels");
        };
        assert_eq!((width, height), (64, 64));
        assert_eq!(rgba.len(), 64 * 64 * 4);
        assert!(rgba.iter().all(|&value| value == 200));
    }
}
