//! Sheaf Converter: a small window for turning one's own DRM-free books,
//! Bibles, commentaries and dictionaries into Sheaf files.
//!
//! [`source`] finds what a file or folder holds, [`licence`] is what the user
//! says about each item's licence (never guessed), [`convert`] runs the
//! importers and validates what they write, and [`app`] is the window.

#[cfg(target_os = "android")]
pub mod android;
pub mod app;
pub mod convert;
pub mod licence;
pub mod picked;
pub mod reference;
pub mod source;
