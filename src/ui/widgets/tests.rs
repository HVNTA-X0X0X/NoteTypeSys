use super::*;

#[test]
fn liquid_switch_and_slider_work_across_material_modes() {
    let _lock = crate::appearance::TEST_LOCK.lock().unwrap();
    let prev = crate::appearance::get();
    let ctx = egui::Context::default();
    crate::ui::theme::apply_theme(&ctx);
    let mut on = false;
    let mut val = 0.5_f32;
    let mut log_val = 1.2_f32;

    for mode in [
        crate::appearance::Material::Glass,
        crate::appearance::Material::Clear,
        crate::appearance::Material::Standard,
    ] {
        crate::appearance::update(|a| a.material = mode);
        ctx.run_ui(Default::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                switch(ui, &mut on);
                toggle(ui, &mut on, "Smooth ink");
                ui.add(
                    LiquidSlider::new(&mut val, 0.0..=1.0)
                        .suffix("%")
                        .fixed_decimals(0),
                );
                ui.add(
                    LiquidSlider::new(&mut log_val, 0.15..=6.0)
                        .logarithmic(true)
                        .show_value(false),
                );
            });
        })
        .textures_delta
        .clear();
    }
    crate::appearance::set(prev);
}
