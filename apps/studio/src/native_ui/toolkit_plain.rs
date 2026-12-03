//! Plain Rust stand-ins for the toolkit types the runtime uses, for the egui
//! build (`docs/decisions/ADR-015-egui.md`). They mirror the small part of
//! Slint's API Studio relies on, so the runtime is unchanged.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::ops::Deref;
use std::rc::Rc;
use std::sync::Arc;

/// An immutable UI string.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SharedString(Rc<str>);

impl SharedString {
    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Deref for SharedString {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for SharedString {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SharedString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<&str> for SharedString {
    fn from(text: &str) -> Self {
        Self(Rc::from(text))
    }
}

impl From<String> for SharedString {
    fn from(text: String) -> Self {
        Self(Rc::from(text))
    }
}

impl From<&String> for SharedString {
    fn from(text: &String) -> Self {
        Self(Rc::from(text.as_str()))
    }
}

impl From<SharedString> for String {
    fn from(text: SharedString) -> Self {
        text.0.to_string()
    }
}

impl PartialEq<str> for SharedString {
    fn eq(&self, other: &str) -> bool {
        &*self.0 == other
    }
}

impl PartialEq<&str> for SharedString {
    fn eq(&self, other: &&str) -> bool {
        &*self.0 == *other
    }
}

impl PartialEq<String> for SharedString {
    fn eq(&self, other: &String) -> bool {
        &*self.0 == other.as_str()
    }
}

impl PartialEq<SharedString> for &str {
    fn eq(&self, other: &SharedString) -> bool {
        *self == &*other.0
    }
}

/// Read access to a UI list, as the runtime uses it.
pub trait Model {
    /// The row type.
    type Data;
    /// Number of rows.
    fn row_count(&self) -> usize;
    /// A copy of row `row`, if it exists.
    fn row_data(&self, row: usize) -> Option<Self::Data>;
    /// Replaces row `row`; out-of-range rows are ignored.
    fn set_row_data(&self, row: usize, data: Self::Data);
    /// Copies of every row, in order.
    fn iter(&self) -> std::vec::IntoIter<Self::Data>;
}

/// A shared UI list. Clones share rows; equality is identity, as in Slint.
#[derive(Debug)]
pub struct ModelRc<T>(Rc<RefCell<Vec<T>>>);

impl<T> Clone for ModelRc<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T> Default for ModelRc<T> {
    fn default() -> Self {
        Self(Rc::new(RefCell::new(Vec::new())))
    }
}

impl<T> PartialEq for ModelRc<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<T> From<Vec<T>> for ModelRc<T> {
    fn from(rows: Vec<T>) -> Self {
        Self(Rc::new(RefCell::new(rows)))
    }
}

impl<T: Clone> Model for ModelRc<T> {
    type Data = T;
    fn row_count(&self) -> usize {
        self.0.borrow().len()
    }
    fn row_data(&self, row: usize) -> Option<T> {
        self.0.borrow().get(row).cloned()
    }
    fn set_row_data(&self, row: usize, data: T) {
        if let Some(slot) = self.0.borrow_mut().get_mut(row) {
            *slot = data;
        }
    }
    fn iter(&self) -> std::vec::IntoIter<T> {
        self.0.borrow().clone().into_iter()
    }
}

/// An RGBA picture. Equality is identity; the egui front end uploads it as a
/// texture once per distinct image.
#[derive(Clone, Debug, Default)]
pub struct Image(Option<Arc<egui::ColorImage>>);

impl Image {
    /// From tightly packed 8-bit RGBA pixels; a mismatched buffer gives an
    /// empty image.
    pub fn from_rgba(rgba: &[u8], width: u32, height: u32) -> Self {
        let (Ok(width), Ok(height)) = (usize::try_from(width), usize::try_from(height)) else {
            return Self(None);
        };
        if width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(rgba.len()) {
            return Self(None);
        }
        Self(Some(Arc::new(egui::ColorImage::from_rgba_unmultiplied(
            [width, height],
            rgba,
        ))))
    }

    /// The pixels, if any.
    pub fn pixels(&self) -> Option<&Arc<egui::ColorImage>> {
        self.0.as_ref()
    }

    /// Width and height in pixels; zero for an empty image.
    pub fn size(&self) -> PhysicalSize {
        self.0
            .as_ref()
            .map_or_else(PhysicalSize::default, |image| PhysicalSize {
                width: u32::try_from(image.size[0]).unwrap_or(0),
                height: u32::try_from(image.size[1]).unwrap_or(0),
            })
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// An sRGB colour with alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color {
    /// Red, green, blue and alpha, 0 to 255.
    pub rgba: [u8; 4],
}

/// The window's size in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhysicalSize {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// The window's size in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LogicalSize {
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl PhysicalSize {
    /// The size at `scale` physical pixels per logical pixel.
    #[allow(clippy::cast_precision_loss)]
    pub fn to_logical(self, scale: f32) -> LogicalSize {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        LogicalSize {
            width: self.width as f32 / scale,
            height: self.height as f32 / scale,
        }
    }
}

/// The window the state is shown in; the egui front end keeps it current.
#[derive(Debug)]
pub struct Window {
    size: Cell<PhysicalSize>,
    scale: Cell<f32>,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            size: Cell::new(PhysicalSize {
                width: 1440,
                height: 900,
            }),
            scale: Cell::new(1.0),
        }
    }
}

impl Window {
    /// Current size in physical pixels.
    pub fn size(&self) -> PhysicalSize {
        self.size.get()
    }

    /// Physical pixels per logical pixel.
    pub fn scale_factor(&self) -> f32 {
        self.scale.get()
    }

    /// Records the window's current size and scale.
    pub fn set_size(&self, size: PhysicalSize, scale: f32) {
        self.size.set(size);
        self.scale.set(scale);
    }
}

/// The window could not be created or run.
#[derive(Debug)]
pub struct PlatformError(pub String);

impl fmt::Display for PlatformError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for PlatformError {}
