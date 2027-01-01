//! Custom window chrome: drag region, minimize / maximize / close buttons and edge resizing,
//! replacing the native Windows title bar so it matches the app's own design.

use crate::ui::spoken::Tip as _;
use egui::{
    Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, ViewportCommand,
    viewport::ResizeDirection,
};

use super::theme::*;

fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// True when the window is in borderless fullscreen mode (`F11` / `Alt+Enter`).
pub fn is_fullscreen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

/// Toggle borderless fullscreen mode cleanly (restoring rounded corners on exit).
pub fn toggle_fullscreen(ctx: &egui::Context) {
    let next = !is_fullscreen(ctx);
    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(next));
}

/// True when the top chrome bar should be shown in borderless fullscreen
/// (hides edge-to-edge until the cursor enters the top 6 px, stays revealed down to 44 px).
pub fn fullscreen_chrome_revealed(ctx: &egui::Context) -> bool {
    if !is_fullscreen(ctx) {
        return true;
    }
    let id = Id::unique("notesys_fs_chrome_reveal");
    let was_open = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let hover_y = ctx.input(|i| i.pointer.hover_pos().map(|p| p.y));
    let top = ctx.content_rect().top();
    let now_open = match hover_y {
        Some(y) if y <= top + 6.0 => true,
        Some(y) if was_open && y <= top + 46.0 => true,
        _ => false,
    };
    if now_open != was_open {
        ctx.data_mut(|d| d.insert_temp(id, now_open));
    }
    now_open
}

fn toggle_maximize(ctx: &egui::Context) {
    if is_fullscreen(ctx) {
        toggle_fullscreen(ctx);
    } else {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ctx)));
    }
}

#[derive(Clone, Copy)]
enum ModalPointerAction {
    Move,
    Resize,
}

const TOP_RESIZE_STRIP_PX: f32 = 3.0;

pub(crate) fn primary_button_down(ctx: &egui::Context) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    // SAFETY: Win32 GetAsyncKeyState / DwmSetWindowAttribute called with valid HWND and 4-byte i32 attribute buffer.
    let mouse_down = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) < 0 };
    mouse_down || (super::motion::touch(ctx) && ctx.input(|i| i.pointer.primary_down()))
}

pub(crate) fn restore_arrow_cursor(ctx: &egui::Context) {
    ctx.set_cursor_icon(CursorIcon::Default);
    // SAFETY: Win32 GetAsyncKeyState / DwmSetWindowAttribute called with valid HWND and 4-byte i32 attribute buffer.
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IDC_ARROW, LoadCursorW, SetCursor};
        let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        if !arrow.is_null() {
            SetCursor(arrow);
        }
    }
}

fn begin_modal_pointer_action(
    ctx: &egui::Context,
    action: ModalPointerAction,
    command: ViewportCommand,
) {
    ctx.data_mut(|d| d.insert_temp(modal_pointer_id(), action));
    ctx.request_repaint_after(std::time::Duration::from_millis(16));
    ctx.send_viewport_cmd(command);
}

fn modal_pointer_id() -> Id {
    Id::unique("notesys_modal_pointer")
}

/// The main window, for asking Windows about it outside eframe's callbacks.
static WINDOW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Where the mouse is inside the window right now. egui's own position stands still while another
/// program drags something over the window.
pub fn cursor_in_window(ctx: &egui::Context) -> Option<Pos2> {
    use windows_sys::Win32::Foundation::{HWND, POINT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let hwnd = WINDOW.load(std::sync::atomic::Ordering::Relaxed);
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: both calls only write to `at`, and a stale window handle makes them fail, not misbehave.
    let ok = hwnd != 0
        && unsafe { GetCursorPos(&mut at) != 0 && ScreenToClient(hwnd as HWND, &mut at) != 0 };
    ok.then(|| Pos2::new(at.x as f32, at.y as f32) / ctx.pixels_per_point())
}

pub fn apply_window_style(frame: &eframe::Frame, dark: bool, fullscreen: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;

    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = handle.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    WINDOW.store(handle.hwnd.get(), std::sync::atomic::Ordering::Relaxed);
    let set = |attribute, value: i32| {
        // SAFETY: Win32 DwmSetWindowAttribute called with valid HWND and 4-byte i32 attribute buffer.
        unsafe { DwmSetWindowAttribute(hwnd, attribute, (&value as *const i32).cast(), 4) };
    };
    set(20, dark as i32); // DWMWA_USE_IMMERSIVE_DARK_MODE
    // Borderless fullscreen disables Windows 11 rounded corners (`DWMWCP_DONOTROUND = 1`) for true edge-to-edge coverage.
    set(33, if fullscreen { 1 } else { 2 });
    set(38, 1); // DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE
}

/// Make the whole of `rect` a window drag handle. Call *before* adding widgets inside it so
/// buttons and tabs placed afterwards keep priority over the drag area.
pub fn drag_region(ui: &mut Ui, rect: Rect) {
    let r = ui.interact(
        rect,
        ui.scope_id()
            .with("window_drag_region")
            .with(rect.min.x as i32),
        Sense::click_and_drag(),
    );
    if r.double_clicked() {
        toggle_maximize(ui.ctx());
    } else if r.drag_started_by(egui::PointerButton::Primary) {
        begin_modal_pointer_action(
            ui.ctx(),
            ModalPointerAction::Move,
            ViewportCommand::StartDrag,
        );
    }
}

/// The free parts of the row at the top of the window move it. Call it before what else is there.
pub fn drag_top_row(ui: &mut Ui) {
    let window = ui.ctx().content_rect();
    let row = window.with_max_y(window.top() + super::floating::TOP);
    drag_region(ui, row);
}

enum Glyph {
    Minimize,
    Maximize,
    Restore,
    Fullscreen,
    ExitFullscreen,
    Close,
}

fn caption_button(
    ui: &mut Ui,
    glyph: Glyph,
    danger: bool,
    tip: &str,
    fg_override: Option<Color32>,
) -> egui::Response {
    // Native Windows 11 Fluent caption button proportions (46x32, sharp hover fill, 1px strokes)
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(46.0, 32.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tip));
    let resp = resp.tip(tip);
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let hov = super::motion::hover_fade(ui.ctx(), resp.id.with("cap_hov"), hovered);
    if hov > 0.01 {
        let fill = if danger {
            Color32::from_rgb(196, 43, 28) // Windows 11 Fluent close red (#C42B1C)
        } else if fg_override.is_some() || is_dark() {
            Color32::from_white_alpha(24)
        } else {
            Color32::from_black_alpha(14)
        };
        ui.painter()
            .rect_filled(rect, 0.0, fill.gamma_multiply(hov));
    }
    let base_col = fg_override.unwrap_or_else(text_primary);
    let col = if danger {
        base_col.lerp_to_gamma(Color32::WHITE, hov)
    } else {
        base_col
    };
    let st = Stroke::new(1.0_f32, col);
    let c = rect.center();
    let p = ui.painter();
    match glyph {
        Glyph::Minimize => {
            p.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], st);
        }
        Glyph::Maximize => {
            p.rect_stroke(
                Rect::from_center_size(c, Vec2::splat(10.0)),
                0.0,
                st,
                egui::StrokeKind::Middle,
            );
        }
        Glyph::Restore => {
            p.rect_stroke(
                Rect::from_center_size(c + Vec2::new(-1.0, 1.5), Vec2::splat(8.0)),
                0.0,
                st,
                egui::StrokeKind::Middle,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - 1.0, c.y - 4.5),
                    Pos2::new(c.x + 5.0, c.y - 4.5),
                ],
                st,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + 5.0, c.y - 4.5),
                    Pos2::new(c.x + 5.0, c.y + 1.5),
                ],
                st,
            );
        }
        Glyph::Fullscreen => {
            // Crisp four-corner outward bracket icon for Borderless Fullscreen
            for (dx, dy) in [(-5.0_f32, -4.0_f32), (5.0, -4.0), (-5.0, 4.0), (5.0, 4.0)] {
                let corner = Pos2::new(c.x + dx, c.y + dy);
                p.line_segment(
                    [corner, Pos2::new(corner.x - dx.signum() * 3.0, corner.y)],
                    st,
                );
                p.line_segment(
                    [corner, Pos2::new(corner.x, corner.y - dy.signum() * 2.5)],
                    st,
                );
            }
        }
        Glyph::ExitFullscreen => {
            // Inward corner brackets to exit Borderless Fullscreen
            for (dx, dy) in [(-2.0_f32, -1.5_f32), (2.0, -1.5), (-2.0, 1.5), (2.0, 1.5)] {
                let corner = Pos2::new(c.x + dx, c.y + dy);
                p.line_segment(
                    [corner, Pos2::new(corner.x + dx.signum() * 3.0, corner.y)],
                    st,
                );
                p.line_segment(
                    [corner, Pos2::new(corner.x, corner.y + dy.signum() * 2.5)],
                    st,
                );
            }
        }
        Glyph::Close => {
            p.line_segment(
                [
                    Pos2::new(c.x - 4.5, c.y - 4.5),
                    Pos2::new(c.x + 4.5, c.y + 4.5),
                ],
                st,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + 4.5, c.y - 4.5),
                    Pos2::new(c.x - 4.5, c.y + 4.5),
                ],
                st,
            );
        }
    }
    resp
}

/// Minimize / maximize-restore / close, laid out for a right-to-left row (close is rightmost).
pub fn window_controls(ui: &mut Ui) {
    window_controls_inner(ui, None);
}

/// Same window controls for dark/navy chrome such as the GoodNotes editor tab bar.
pub fn window_controls_on_dark(ui: &mut Ui) {
    window_controls_inner(ui, Some(tab_bar_icon_fg()));
}

fn window_controls_inner(ui: &mut Ui, fg: Option<Color32>) {
    let ctx = ui.ctx().clone();
    if caption_button(ui, Glyph::Close, true, crate::i18n::say("Close"), fg).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    let fs = is_fullscreen(&ctx);
    let (fg_glyph, fs_tip) = if fs {
        (
            Glyph::ExitFullscreen,
            crate::i18n::say("Exit Borderless Fullscreen (F11 / Alt+Enter)"),
        )
    } else {
        (
            Glyph::Fullscreen,
            crate::i18n::say("Borderless Fullscreen (F11 / Alt+Enter)"),
        )
    };
    if caption_button(ui, fg_glyph, false, fs_tip, fg).clicked() {
        toggle_fullscreen(&ctx);
    }
    let max = is_maximized(&ctx);
    let (g, tip) = if max {
        (Glyph::Restore, "Restore")
    } else {
        (Glyph::Maximize, crate::i18n::say("Maximize"))
    };
    if caption_button(ui, g, false, tip, fg).clicked() {
        toggle_maximize(&ctx);
    }
    if caption_button(ui, Glyph::Minimize, false, crate::i18n::say("Minimize"), fg).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

/// Exact screen-space rectangle of the titlebar brand emblem on the library screen.
/// Shared with `ui::splash` so the splash emblem lands on the exact pixel with zero jump.
pub fn library_emblem_rect(screen: Rect) -> Rect {
    // `library_titlebar` is 32 pt tall with `inner_margin(Margin::symmetric(8, 0))`, so
    // `bar.left() == screen.left() + 8.0`, placing the emblem center at `screen.left() + 28.0`.
    if super::floating::on() {
        // In the first row of the sidebar, above the icons of its other rows.
        let center = Pos2::new(
            screen.left() + 40.0,
            screen.top() + 0.5 * super::floating::TOP,
        );
        let center = if crate::i18n::is_rtl() {
            // The sidebar is on the other side, below the window's own buttons.
            Pos2::new(screen.right() - 40.0, center.y + super::floating::TOP)
        } else {
            center
        };
        return Rect::from_center_size(center, Vec2::splat(22.0));
    }
    let center = Pos2::new(screen.left() + 28.0, screen.top() + 16.0);
    Rect::from_center_size(center, Vec2::splat(18.0))
}

/// Slim title strip for the library screen (the workspace puts the controls in its tab bar).
pub fn show_library_titlebar(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if !fullscreen_chrome_revealed(&ctx) {
        return;
    }
    let screen = ctx.content_rect();
    if super::floating::on() {
        drag_top_row(ui);
        let width = super::floating::window_buttons(ui, screen.top());
        let row = screen.with_max_y(screen.top() + super::floating::TOP);
        super::floating::on_top(
            ui,
            "window_buttons",
            row.with_min_x(row.max.x - width),
            |ui| {
                let layout = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(layout, |ui| {
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.x = 0.0;
                    window_controls(ui);
                });
            },
        );
        return;
    }
    let look = (bg_library_sidebar(), Stroke::NONE);
    super::floating::top_bar(
        ui,
        "library_titlebar",
        32.0,
        look,
        egui::Margin::symmetric(8, 0),
        |ui| {
            let bar = ui.max_rect();
            drag_region(ui, bar);
            ui.scope_builder(UiBuilder::new().max_rect(bar), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    window_controls(ui);
                });
            });
            // Brand mark on the left (exact shared rect with splash landing)
            let p = ui.painter();
            let emblem_rect = library_emblem_rect(screen);
            ctx.data_mut(|d| d.insert_temp(Id::unique("titlebar_emblem_rect"), emblem_rect));
            let c = emblem_rect.center();
            crate::brand::paint_emblem(p, emblem_rect, crate::ui::theme::accent_color());
            p.text(
                Pos2::new(c.x + 16.0, c.y),
                egui::Align2::LEFT_CENTER,
                crate::brand::APP_NAME,
                egui::FontId::new(12.5, semibold_family()),
                text_primary().gamma_multiply(0.85),
            );
            p.hline(
                bar.left()..=bar.right(),
                bar.bottom() - 0.5,
                Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.65)),
            );
        },
    );
}

/// Edge / corner resizing for the undecorated window.
pub fn handle_window_resize(ctx: &egui::Context, interactive_hot: bool) {
    let active = ctx
        .data(|d| d.get_temp::<ModalPointerAction>(modal_pointer_id()))
        .is_some();
    if active {
        if primary_button_down(ctx) && ctx.input(|i| i.focused) {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            return;
        }
        ctx.data_mut(|d| d.remove::<ModalPointerAction>(modal_pointer_id()));
        restore_arrow_cursor(ctx);
        // Windows can consume the button-up event in its modal move/resize loop.
        return;
    }
    if interactive_hot || is_maximized(ctx) || is_fullscreen(ctx) {
        return;
    }
    let screen = ctx.content_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let m = 6.0;
    let l = pos.x < screen.left() + m;
    let r = pos.x > screen.right() - m;
    let t = pos.y < screen.top() + TOP_RESIZE_STRIP_PX;
    let b = pos.y > screen.bottom() - m;
    let dir = match (l, r, t, b) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (_, true, true, _) => Some(ResizeDirection::NorthEast),
        (true, _, _, true) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        (true, ..) => Some(ResizeDirection::West),
        (_, true, ..) => Some(ResizeDirection::East),
        (_, _, true, _) => Some(ResizeDirection::North),
        (_, _, _, true) => Some(ResizeDirection::South),
        _ => None,
    };
    if let Some(d) = dir {
        ctx.set_cursor_icon(match d {
            ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
            ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
            ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
            _ => CursorIcon::ResizeNeSw,
        });
        if ctx.input(|i| i.pointer.primary_pressed()) {
            begin_modal_pointer_action(
                ctx,
                ModalPointerAction::Resize,
                ViewportCommand::BeginResize(d),
            );
        }
    }
}
