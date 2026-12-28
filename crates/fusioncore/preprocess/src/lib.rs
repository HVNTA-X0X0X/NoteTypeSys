pub mod bend;
pub mod binarize;
pub mod deskew;
pub mod diagram;
pub mod grid;
pub mod mesh;
pub mod ruled;
pub mod segment;
pub mod table;
pub mod warp;

pub use bend::Bend;
pub use binarize::{otsu_threshold, sauvola_binarize, to_dark_on_light, to_grayscale};
pub use deskew::{estimate_text_angle, rotate_expand, rotate_gray, rotate_image, rotate_quarter};
pub use diagram::detect_diagram_boxes;
pub use grid::{detect_open_tables, open_grid};
pub use mesh::{Mesh, PageMap};
pub use ruled::{CleanedPaper, strip_ruled_paper};
pub use segment::{
    LineBox, crop_line, segment_lines_projection, sort_reading_order, split_word_spans,
    xy_cut_blocks,
};
pub use table::{GridCell, TableGrid, detect_table_grid, detect_tables};
pub use warp::{compute_crop_hash, warp_quad};
