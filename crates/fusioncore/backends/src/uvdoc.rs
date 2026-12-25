//! UVDoc: finds the shape of a sheet of paper in a photo, for flattening it.
use std::sync::Arc;

use fusion_ocr_core::{ImageBuffer, OcrError, Point2D, Result};
use fusion_ocr_preprocess::Mesh;

use crate::ppocr_v6::resize_rgb;
use crate::OnnxSession;

const WIDTH: usize = 496;
const HEIGHT: usize = 720;

#[derive(Default)]
pub struct UvDocBackend {
    session: Option<Arc<dyn OnnxSession>>,
}

impl UvDocBackend {
    pub fn new(session: Arc<dyn OnnxSession>) -> Self {
        Self {
            session: Some(session),
        }
    }

    pub fn has_weights(&self) -> bool {
        self.session.is_some()
    }

    /// Free the memory of the model until it is needed again.
    pub fn release(&self) {
        if let Some(s) = &self.session {
            s.release();
        }
    }

    /// The sheet as a mesh on `view`, which it should roughly fill.
    fn look(&self, view: &ImageBuffer, max_side: u32) -> Result<Option<Mesh>> {
        let Some(session) = &self.session else {
            return Ok(None);
        };
        let mut tensor = resize_rgb(view, WIDTH, HEIGHT);
        tensor.iter_mut().for_each(|v| *v /= 255.0);
        let (grid, shape) = session.run(&tensor, &[1, 3, HEIGHT, WIDTH])?;
        let [_, 2, rows, columns] = shape[..] else {
            return Err(OcrError::InvalidOperation(format!(
                "unexpected UVDoc output {shape:?}"
            )));
        };
        let n = rows * columns;
        if grid.len() < 2 * n {
            return Ok(None);
        }
        let to = |v: f32, size: u32| (v + 1.0) / 2.0 * (size - 1) as f32;
        let points =
            (0..n).map(|i| Point2D::new(to(grid[i], view.width), to(grid[n + i], view.height)));
        Ok(Mesh::new(points.collect(), columns, max_side))
    }

    /// Find the sheet of paper that `start` roughly frames. Every pass looks at the result of the one
    /// before and straightens what is left.
    pub fn find_sheet(
        &self,
        img: &ImageBuffer,
        start: Mesh,
        passes: usize,
        max_side: u32,
    ) -> Result<Option<Mesh>> {
        let mut sheet = start;
        for _ in 0..passes {
            // Twice the network's size is enough to look at, and resizing smooths the rest.
            let scale = (2.0 * HEIGHT as f32 / sheet.width.max(sheet.height) as f32).min(1.0);
            let small = |n: u32| ((n as f32 * scale) as u32).max(32);
            let view = sheet.sample(img, small(sheet.width), small(sheet.height))?;
            let Some(found) = self.look(&view, max_side)? else {
                return Ok(None);
            };
            let Some(next) = found.within(&sheet, view.width, view.height, max_side) else {
                return Ok(None);
            };
            sheet = next;
        }
        Ok(Some(sheet))
    }
}
