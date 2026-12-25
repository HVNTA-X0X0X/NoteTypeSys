use super::*;

#[test]
fn all_caps_job_uppercases_and_tracks_in_range() {
    let job = all_caps_job("Boarding Pass", 12.0, 0.08, Color32::WHITE, true);
    assert_eq!(job.text, "BOARDING PASS");
    let fmt = &job.sections[0].format;
    assert!((fmt.extra_letter_spacing - 12.0 * 0.08).abs() < 1e-4);

    let clamped = all_caps_job("hi", 10.0, 0.40, Color32::WHITE, false);
    let clamped_sp = clamped.sections[0].format.extra_letter_spacing;
    assert!((10.0 * 0.05..=10.0 * 0.12 + 1e-4).contains(&clamped_sp));
}
