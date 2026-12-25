pub mod bend;
pub mod binarize;
pub mod deskew;
pub mod diagram;
pub mod mesh;
pub mod ruled;
pub mod segment;
pub mod table;
pub mod warp;

pub use bend::Bend;
pub use binarize::{otsu_threshold, sauvola_binarize, to_dark_on_light, to_grayscale};
pub use deskew::{estimate_text_angle, rotate_expand, rotate_gray, rotate_image, rotate_quarter};
pub use diagram::detect_diagram_boxes;
pub use mesh::{Mesh, PageMap};
pub use ruled::{strip_ruled_paper, CleanedPaper};
pub use segment::{
    crop_line, segment_lines_projection, sort_reading_order, split_word_spans, xy_cut_blocks,
    LineBox,
};
pub use table::{detect_borderless_table, detect_table_grid, detect_tables, GridCell, TableGrid};
pub use warp::{compute_crop_hash, warp_quad};
