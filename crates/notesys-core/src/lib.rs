//! NoteTypeSys core: the document model and the egui-free engine.
//!
//! The source files live in the legacy crate's `src/model` and `src/engine` and are compiled here
//! by path, so there is a single copy. Modules that need egui (input, pen, pdf_view, the egui
//! painter in `smoothing`) are not part of the core.

// The app uses more of these files than what is built here.
#![allow(unused_imports, dead_code)]

pub mod engine;
#[path = "../../../src/model/mod.rs"]
pub mod model;
