use super::*;

/// Runs a few frames with these events in the first, and says if the menu shows.
fn frames(
    ctx: &egui::Context,
    time: &mut f64,
    events: Vec<egui::Event>,
    chosen: &mut bool,
) -> bool {
    let mut events = Some(events);
    let mut shown = false;
    for _ in 0..40 {
        *time += 1.0 / 60.0;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(600.0))),
            time: Some(*time),
            events: events.take().unwrap_or_default(),
            ..Default::default()
        };
        shown = false;
        let mut out = ctx.run_ui(raw, |ui| {
            let thing = Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::splat(100.0));
            let thing = ui.interact(thing, egui::Id::unique("thing"), Sense::click());
            clean_context_menu(&thing, "menu", |ui| {
                shown = true;
                if ui.button("Do it").clicked() {
                    *chosen = true;
                    ui.close();
                }
            });
        });
        out.textures_delta.clear();
    }
    shown
}

#[test]
fn a_context_menu_stays_until_something_is_chosen() {
    let click = |at: Pos2, button| {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![egui::Event::PointerMoved(at), press(true), press(false)]
    };
    let ctx = egui::Context::default();
    let (mut time, mut chosen) = (0.0, false);
    assert!(!frames(&ctx, &mut time, Vec::new(), &mut chosen));
    let at = Pos2::new(60.0, 60.0);
    assert!(frames(
        &ctx,
        &mut time,
        click(at, egui::PointerButton::Secondary),
        &mut chosen
    ));
    assert!(frames(&ctx, &mut time, Vec::new(), &mut chosen));
    let item = at + Vec2::new(24.0, 14.0);
    let after = frames(
        &ctx,
        &mut time,
        click(item, egui::PointerButton::Primary),
        &mut chosen,
    );
    assert!(chosen && !after);
}
