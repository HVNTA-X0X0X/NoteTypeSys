//! Names for screen readers. Many controls are drawn by hand, so egui knows only where they are.
//! At the end of each pass every control without a name gets the text drawn on it, or its tooltip.
//!
//! Costs nothing until a screen reader asks for the tree. `NOTESYS_ACCESS=1` turns the tree on and
//! reports, once each, the controls that are still without a name.

use std::cell::RefCell;

use egui::accesskit::{Action, Rect as Bounds, Role};
use egui::{Context, Id, Rect, Response, Shape, Ui, WidgetRect, WidgetText};
use rustc_hash::FxHashMap;

thread_local! {
    /// Whether a screen reader had asked for the tree when the last pass ended.
    static ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TIPS: RefCell<FxHashMap<Id, String>> = RefCell::default();
    static ROWS: RefCell<Vec<(Rect, String)>> = const { RefCell::new(Vec::new()) };
}

/// What a control is called at most, in letters.
const LONGEST: usize = 200;

fn on(ctx: &Context) -> bool {
    ctx.accesskit_node_builder(egui::accesskit_root_id(), |_| ())
        .is_some()
}

/// Names a control that shows no text of its own, like a page of ink.
pub fn name(id: Id, text: impl FnOnce() -> String) {
    if ACTIVE.get() {
        TIPS.with(|t| t.borrow_mut().insert(id, text()));
    }
}

/// Names the switch or slider of a row after the row.
pub fn row(at: Rect, label: &str) {
    if ACTIVE.get() {
        ROWS.with(|r| r.borrow_mut().push((at, label.to_owned())));
    }
}

/// Says whether a switch is on.
pub fn switched(resp: &Response, is_on: bool) {
    if ACTIVE.get() {
        resp.ctx.accesskit_node_builder(resp.id, |n| {
            n.set_role(Role::Switch);
            n.set_toggled(is_on.into());
        });
    }
}

/// Tooltips that a screen reader can read as well.
pub trait Tip {
    fn tip(self, text: impl Into<WidgetText>) -> Self;
}

impl Tip for Response {
    fn tip(self, text: impl Into<WidgetText>) -> Self {
        let mut text = text.into();
        let own = crate::i18n::say(text.text());
        if own != text.text() {
            text = own.to_owned().into();
        }
        name(self.id, || text.text().to_owned());
        self.on_hover_text(text)
    }
}

pub struct Names;

impl egui::Plugin for Names {
    fn debug_name(&self) -> &'static str {
        "names for screen readers"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx();
        if check() {
            look_for_long_words(ctx);
        }
        ACTIVE.set(on(ctx));
        if ACTIVE.get() {
            let tips = TIPS.with(|t| std::mem::take(&mut *t.borrow_mut()));
            let rows = ROWS.with(|r| std::mem::take(&mut *r.borrow_mut()));
            fill(ctx, &tips, &rows);
        } else if check() {
            ctx.enable_accesskit();
        }
    }
}

fn check() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("NOTESYS_ACCESS").is_some())
}

/// For checking translations: writes down each text on screen once, with a mark on those that are
/// wider than their place.
fn look_for_long_words(ctx: &Context) {
    thread_local!(static SEEN: RefCell<std::collections::HashSet<String>> = RefCell::default());
    let layers: Vec<(egui::LayerId, Vec<Rect>)> = ctx.viewport(|v| {
        let all = v.this_pass.widgets.layers();
        all.map(|(id, w)| {
            let w = w.iter().filter(|w| w.sense.senses_click());
            (*id, w.map(|w| w.rect).collect())
        })
        .collect()
    });
    for (layer, places) in layers {
        let mut found = Vec::new();
        ctx.graphics(|g| {
            for s in g.get(layer).into_iter().flat_map(|l| l.all_entries()) {
                let from = found.len();
                texts(&s.shape, s.clip_rect, &mut found);
                for (r, t) in &mut found[from..] {
                    let c = s.clip_rect;
                    let cut = r.right() > c.right() + 1.5 || r.left() < c.left() - 1.5;
                    let place = places
                        .iter()
                        .filter(|p| p.contains(r.center()))
                        .min_by(|a, b| a.area().total_cmp(&b.area()));
                    let over = place
                        .is_some_and(|p| r.right() > p.right() + 1.0 || r.left() < p.left() - 1.0);
                    let mark = if cut {
                        "CUT"
                    } else if over {
                        "OVER"
                    } else {
                        "TEXT"
                    };
                    *t = format!("{mark}\t{}", t.replace('\n', "\\n"));
                }
            }
        });
        for (r, t) in found {
            if SEEN.with(|s| s.borrow_mut().insert(t.clone())) {
                eprintln!("SEEN\t{t}\t{:.0},{:.0}", r.min.x, r.min.y);
            }
        }
    }
}

fn texts(shape: &Shape, clip: Rect, out: &mut Vec<(Rect, String)>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| texts(s, clip, out)),
        Shape::Text(t) => {
            let rect = t.visual_bounding_rect();
            let text = t.galley.text().trim();
            if clip.intersects(rect) && text.chars().any(char::is_alphanumeric) {
                out.push((rect, text.to_owned()));
            }
        }
        _ => {}
    }
}

/// The words drawn on the control at `place`, but not those on a smaller control inside it.
fn drawn(place: Rect, inside: &[Rect], texts: &[(Rect, String)]) -> String {
    let mut out = String::new();
    for (at, text) in texts {
        let on_it = place.contains(at.center());
        if !on_it || inside.iter().any(|r| r.contains(at.center())) {
            continue;
        }
        if !out.is_empty() {
            out += ", ";
        }
        out.extend(
            text.chars()
                .take(LONGEST - out.chars().count().min(LONGEST)),
        );
    }
    out
}

fn fill(ctx: &Context, tips: &FxHashMap<Id, String>, rows: &[(Rect, String)]) {
    let layers: Vec<(egui::LayerId, Vec<WidgetRect>)> = ctx.viewport(|v| {
        v.this_pass
            .widgets
            .layers()
            .map(|(id, w)| {
                let w = w
                    .iter()
                    .filter(|w| w.sense.is_focusable() && w.interact_rect.is_positive());
                (*id, w.copied().collect())
            })
            .collect()
    });
    for (layer, widgets) in layers {
        let mut words = Vec::new();
        for w in &widgets {
            let named = ctx.has_accesskit_node(w.id)
                && ctx
                    .accesskit_node_builder(w.id, |n| {
                        let named = n.label().is_some() || n.value().is_some();
                        // egui knows the name of some controls, but not that they can be clicked.
                        if named && matches!(n.role(), Role::Unknown | Role::GenericContainer) {
                            n.set_role(Role::Button);
                        }
                        named || n.role() == Role::TextInput
                    })
                    .unwrap_or(true);
            if named {
                continue;
            }
            if words.is_empty() {
                ctx.graphics(|g| {
                    for s in g.get(layer).into_iter().flat_map(|l| l.all_entries()) {
                        texts(&s.shape, s.clip_rect, &mut words);
                    }
                });
            }
            // Text that can be selected is a control as well, but it names the one it is on.
            let is_label = |id| {
                ctx.has_accesskit_node(id)
                    && ctx.accesskit_node_builder(id, |n| n.role() == Role::Label) == Some(true)
            };
            let inside: Vec<Rect> = widgets
                .iter()
                .filter(|o| {
                    o.id != w.id
                        && o.rect.area() < w.rect.area() * 0.9
                        && w.rect.contains(o.rect.center())
                        && !is_label(o.id)
                })
                .map(|o| o.rect)
                .collect();
            let tip = tips.get(&w.id);
            let mut label = drawn(w.rect, &inside, &words);
            if label.is_empty() {
                let row = || rows.iter().find(|r| r.0.contains(w.rect.center()));
                label = tip
                    .or_else(|| row().map(|r| &r.1))
                    .cloned()
                    .unwrap_or_default();
            }
            if label.is_empty() {
                if check() {
                    report(w.rect);
                }
                continue;
            }
            ctx.accesskit_node_builder(w.id, |n| {
                if matches!(n.role(), Role::Unknown | Role::GenericContainer) {
                    n.set_role(Role::Button);
                }
                let r = w.rect;
                n.set_bounds(Bounds {
                    x0: r.min.x.into(),
                    y0: r.min.y.into(),
                    x1: r.max.x.into(),
                    y1: r.max.y.into(),
                });
                n.add_action(Action::Click);
                n.add_action(Action::Focus);
                if !w.enabled {
                    n.set_disabled();
                }
                if let Some(tip) = tip.filter(|t| **t != label) {
                    n.set_description(tip.clone());
                }
                n.set_label(label);
            });
        }
    }
}

fn report(at: Rect) {
    thread_local! {
        static SEEN: RefCell<std::collections::BTreeSet<String>> = RefCell::default();
    }
    let what = format!("{at:.0?}");
    if SEEN.with(|s| s.borrow_mut().insert(what.clone())) {
        eprintln!("NAMELESS {what}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawn_control_has_the_name_it_shows() {
        let ctx = Context::default();
        ctx.add_plugin(Names);
        ctx.enable_accesskit();
        let mut out = None;
        for _ in 0..4 {
            let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
                let size = egui::vec2(120.0, 30.0);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::click());
                let font = egui::FontId::proportional(13.0);
                let color = egui::Color32::BLACK;
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Biology",
                    font,
                    color,
                );
                let _ = ui
                    .allocate_exact_size(size, egui::Sense::click())
                    .1
                    .tip("Delete");
            });
            full.textures_delta.clear();
            out = full.platform_output.accesskit_update.take();
        }
        let names: Vec<String> = out
            .unwrap()
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::Button)
            .filter_map(|(_, n)| n.label().map(str::to_owned))
            .collect();
        assert!(names.contains(&"Biology".to_owned()), "{names:?}");
        assert!(names.contains(&"Delete".to_owned()), "{names:?}");
    }
}
