//! NoteTypeSys core: the document model and the egui-free engine.
//!
//! The source files live in the legacy crate's `src/model` and `src/engine` and are compiled here
//! by path, so there is a single copy. Modules that need egui (input, pen, pdf_view, the egui
//! painter in `smoothing`) are not part of the core.

// The app uses more of these files than what is built here.
#![allow(unused_imports, dead_code)]

#[allow(unused_macros)]
#[macro_use]
#[path = "../../../src/logging.rs"]
mod logging;
pub mod engine;
#[cfg(windows)]
#[path = "../../../src/guard.rs"]
pub mod guard;
#[path = "../../../src/i18n/mod.rs"]
pub mod i18n;
#[path = "../../../src/model/mod.rs"]
pub mod model;

#[cfg(test)]
mod perf_bench;
