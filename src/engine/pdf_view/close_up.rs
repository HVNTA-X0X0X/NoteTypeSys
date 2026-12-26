//! Sharp PDF pages at any zoom. A texture of a whole page has a limit, and past it the page would
//! blur. So the part in view is rendered on its own, pixel for pixel, and drawn over the page once
//! the zoom rests. Moving the page asks for the next part before the edge comes into view.

use egui::{Context, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use uuid::Uuid;

use super::{PdfView, add_global_pdf_bytes, bucket, safe_load_texture, sub_global_pdf_bytes};
use crate::engine::asyncload::{Done, Job, Loader, PdfPart};
use crate::model::{archive::NotebookAssets, document::Page, settings::PageColorMode};

/// How long the zoom rests before the part in view is rendered.
const SETTLE_S: f64 = 0.08;
/// What is rendered around the part in view, as a share of it, and how much of that must be left.
const AROUND: f64 = 0.3;
const LEFT: f64 = 0.08;
const MAX_SIDE: f64 = 4096.0;
const MAX_PIXELS: f64 = 14_000_000.0;
/// Frames a part is kept after its page was last drawn close up.
const KEEP: u64 = 20;

/// Which page a part belongs to, and how it is coloured.
type Sheet = (String, usize, PageColorMode);

struct Part {
    sheet: Sheet,
    /// Pixels of the whole page, as drawn on screen, this was rendered for.
    page: [f64; 2],
    /// Left, top, right and bottom in those pixels.
    area: [f64; 4],
    texture: TextureHandle,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
pub(super) struct CloseUps {
    parts: Vec<Part>,
    /// The part asked for: its number, page, page size and area.
    asked: Option<(u64, Sheet, [f64; 2], [f64; 4])>,
    next_id: u64,
    /// The last zoom seen, and since when.
    zoom: (u32, f64),
    /// A page whose part could not be drawn three times in a row is left alone.
    failed: Option<(Sheet, u8)>,
}

impl CloseUps {
    pub(super) fn clear(&mut self) {
        sub_global_pdf_bytes(self.parts.drain(..).map(|p| p.bytes).sum());
        self.asked = None;
    }

    fn drop_unused(&mut self, now: u64) {
        self.parts.retain(|p| {
            let keep = p.used + KEEP >= now;
            if !keep {
                sub_global_pdf_bytes(p.bytes);
            }
            keep
        });
    }
}

fn holds(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] >= b[3]
}

/// `area` with `share` of its size added on every side, inside the page and on whole pixels.
fn grown(area: [f64; 4], share: f64, page: [f64; 2]) -> [f64; 4] {
    let (dx, dy) = ((area[2] - area[0]) * share, (area[3] - area[1]) * share);
    [
        (area[0] - dx).floor().max(0.0),
        (area[1] - dy).floor().max(0.0),
        (area[2] + dx).ceil().min(page[0]),
        (area[3] + dy).ceil().min(page[1]),
    ]
}

/// From a page turned clockwise by `turns` quarters, as shares of it, back to the page as it was.
fn unturned(a: [f64; 4], turns: u16) -> [f64; 4] {
    match turns % 4 {
        1 => [a[1], 1.0 - a[2], a[3], 1.0 - a[0]],
        2 => [1.0 - a[2], 1.0 - a[3], 1.0 - a[0], 1.0 - a[1]],
        3 => [1.0 - a[3], a[0], 1.0 - a[1], a[2]],
        _ => a,
    }
}

impl PdfView {
    /// What to draw over the page's texture so that the part in view is sharp, and where. `None`
    /// while the texture is sharp enough by itself, or nothing better is ready.
    #[allow(clippy::too_many_arguments)]
    pub fn close_up(
        &mut self,
        ctx: &Context,
        doc: Uuid,
        page: &Page,
        assets: &NotebookAssets,
        page_rect: Rect,
        visible: Rect,
        color_mode: PageColorMode,
    ) -> Option<(TextureHandle, Rect)> {
        let index = page.pdf_page_index?;
        let now = ctx.cumulative_pass_nr();
        self.take_part(ctx, doc, now);
        self.close.drop_unused(now);
        let ppp = f64::from(ctx.pixels_per_point());
        let on_page = [page_rect.width(), page_rect.height()].map(|s| (f64::from(s) * ppp).round());
        let side = on_page[0].max(on_page[1]);
        let most = crate::perf::HardwareBudget::current().pdf_max_bucket_px;
        if side <= f64::from(bucket(side as f32, most)) * 1.05 || !visible.is_positive() {
            return None;
        }
        let seen = [
            visible.left() - page_rect.left(),
            visible.top() - page_rect.top(),
            visible.right() - page_rect.left(),
            visible.bottom() - page_rect.top(),
        ]
        .map(|v| f64::from(v) * ppp);
        let seen = grown(seen, 0.0, on_page);

        let time = ctx.input(|i| i.time);
        // Per millimetre, so that pages of different sizes agree.
        let zoom = (page_rect.width() / page.effective_dimensions_mm().0 * 1000.0).round() as u32;
        if self.close.zoom.0 != zoom {
            self.close.zoom = (zoom, time);
        }
        let settled = time - self.close.zoom.1 >= SETTLE_S;

        let name = page.pdf_asset.as_deref().unwrap_or("source.pdf");
        let sheet: Sheet = (name.to_owned(), index, color_mode);
        let have = self.close.parts.iter_mut().find(|p| p.sheet == sheet);
        let ready = have
            .as_ref()
            .is_some_and(|p| p.page == on_page && holds(&p.area, &grown(seen, LEFT, on_page)));
        let shown = have.and_then(|p| {
            p.used = now;
            // At another zoom it is still better than the page, until the new one is there.
            let scale = on_page[0] / p.page[0];
            if !(0.4..=2.5).contains(&scale) {
                return None;
            }
            let at = |i: usize| (p.area[i] * scale / ppp) as f32;
            let snap = |v: f32| ((f64::from(v) * ppp).round() / ppp) as f32;
            let min = Pos2::new(snap(page_rect.left()), snap(page_rect.top()));
            Some((
                p.texture.clone(),
                Rect::from_min_max(min + Vec2::new(at(0), at(1)), min + Vec2::new(at(2), at(3))),
            ))
        });

        if !ready
            && !self
                .close
                .failed
                .as_ref()
                .is_some_and(|(s, times)| *s == sheet && *times >= 3)
        {
            if !settled {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(SETTLE_S + 0.005));
            } else if self.close.asked.is_none()
                && let Some(bytes) = assets.files.get_arc(name)
            {
                let fits = |a: &[f64; 4]| {
                    let (w, h) = (a[2] - a[0], a[3] - a[1]);
                    w <= MAX_SIDE && h <= MAX_SIDE && w * h <= MAX_PIXELS
                };
                let area = [AROUND, LEFT * 1.5, 0.0]
                    .map(|share| grown(seen, share, on_page))
                    .into_iter()
                    .find(fits)
                    .filter(|a| a[2] > a[0] && a[3] > a[1]);
                if let Some(area) = area {
                    let turns = page.rotation_deg / 90;
                    let shares = [
                        area[0] / on_page[0],
                        area[1] / on_page[1],
                        area[2] / on_page[0],
                        area[3] / on_page[1],
                    ];
                    let (w, h) = ((area[2] - area[0]) as u16, (area[3] - area[1]) as u16);
                    self.close.next_id += 1;
                    let id = self.close.next_id;
                    self.close.asked = Some((id, sheet.clone(), on_page, area));
                    Loader::global().submit_prioritized(
                        Job::PdfPart {
                            doc,
                            id,
                            asset: name.to_owned(),
                            bytes: bytes.clone(),
                            index,
                            part: PdfPart {
                                area: unturned(shares, turns),
                                size: if turns % 2 == 1 { [h, w] } else { [w, h] },
                            },
                            color_mode,
                        },
                        0,
                    );
                }
            }
        }
        shown
    }

    /// The part asked for has been rendered.
    fn take_part(&mut self, ctx: &Context, doc: Uuid, now: u64) {
        let (done, _) = Loader::global().take_limited(
            |d| matches!(d, Done::PdfPart { doc: d2, .. } if *d2 == doc),
            1,
        );
        for d in done {
            let Done::PdfPart { id, image, .. } = d else {
                continue;
            };
            let Some((_, sheet, page, area)) = self.close.asked.take_if(|a| a.0 == id) else {
                continue;
            };
            let texture = image.and_then(|image| {
                safe_load_texture(
                    ctx,
                    format!("pdf-part-{}-{}", sheet.0, sheet.1),
                    image,
                    TextureOptions::LINEAR,
                )
            });
            let Some(texture) = texture else {
                let times = match self.close.failed.take() {
                    Some((s, times)) if s == sheet => times + 1,
                    _ => 1,
                };
                self.close.failed = Some((sheet, times));
                continue;
            };
            self.close.failed = None;
            let [w, h] = texture.resolution();
            let bytes = w * h * 4;
            add_global_pdf_bytes(bytes);
            if let Some(i) = self.close.parts.iter().position(|p| p.sheet == sheet) {
                sub_global_pdf_bytes(self.close.parts.swap_remove(i).bytes);
            }
            self.close.parts.push(Part {
                sheet,
                page,
                area,
                texture,
                bytes,
                used: now,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_grows_inside_the_page_and_turns_back_with_it() {
        let page = [1000.0, 2000.0];
        let part = grown([100.0, 900.0, 500.0, 1300.0], 0.3, page);
        assert_eq!(part, [0.0, 780.0, 620.0, 1420.0]);
        assert!(holds(&part, &[100.0, 900.0, 500.0, 1300.0]));
        assert!(!holds(&part, &[100.0, 900.0, 700.0, 1300.0]));
        // The top left corner of a page turned right was its bottom left corner.
        assert_eq!(unturned([0.0, 0.0, 0.25, 0.5], 1), [0.0, 0.75, 0.5, 1.0]);
        for turns in 0..4 {
            let there = unturned([0.1, 0.2, 0.4, 0.8], turns);
            let back = unturned(there, 4 - turns);
            for (a, b) in back.iter().zip([0.1, 0.2, 0.4, 0.8]) {
                assert!((a - b).abs() < 1e-9, "{turns}: {back:?}");
            }
        }
    }
}
