//! Modular WordCraft NSM UI Studio panels for NoteTypeSys:
//!
//! - [`chrome`]: cm/margin ruler, page borders/watermarks, wavy underlines, header/footer bar, nav pane, outline view
//! - [`inline_objects`]: interactive inline tables, charts, form controls, SmartArt, and WordArt
//! - [`flow_editor`]: multi-page block-flow rich canvas with pagination, track changes, and galley caching
//! - [`drawer`]: unified WordCraft right inspector drawer

mod chrome;
pub mod clip;
mod drawer;
mod floating;
mod flow_editor;
mod inline_objects;
mod picture;
mod reach;
mod table;

pub use chrome::{paint_ruler, show_hf_inline_bar, show_nav_pane, show_outline_view};
pub(crate) use drawer::block_of_line;
pub use drawer::show_word_drawer;
pub use flow_editor::{block_edit_id, show_block_flow_document};
pub(crate) use flow_editor::{clear_caches, forget_kept_text};
pub use table::{chosen as chosen_cells, marked_letters};
