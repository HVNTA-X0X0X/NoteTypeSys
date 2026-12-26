use super::*;
use egui::{TouchDeviceId, TouchId};

fn touch(id: u64, phase: TouchPhase, x: f32, y: f32, force: Option<f32>) -> Event {
    Event::Touch {
        device_id: TouchDeviceId(0),
        id: TouchId(id),
        phase,
        pos: Pos2::new(x, y),
        force,
    }
}
const OK: fn(Pos2) -> bool = |_| true;
fn cfg(finger: bool) -> InputConfig {
    InputConfig::basic(finger, 0.65, true, 8.0)
}

#[test]
fn a_pen_touch_is_not_a_finger_so_strict_palm_rejection_cannot_block_it() {
    let mut t = InputTracker::default();
    t.process(
        &[touch(1, TouchPhase::Start, 10.0, 10.0, Some(0.6))],
        1.0,
        0.016,
        cfg(false),
        &OK,
    );
    assert!(
        !t.finger_down(),
        "a stylus contact (touch with force) is not a finger"
    );
    t.process(
        &[touch(1, TouchPhase::End, 10.0, 10.0, Some(0.0))],
        1.1,
        0.016,
        cfg(false),
        &OK,
    );
    t.process(
        &[touch(2, TouchPhase::Start, 50.0, 50.0, None)],
        2.0,
        0.016,
        cfg(false),
        &OK,
    );
    assert!(t.finger_down(), "a bare touch is a finger");
}

#[test]
fn pen_draws_instantly_with_every_sample_and_pressure() {
    let mut t = InputTracker::default();
    let ev = vec![
        touch(1, TouchPhase::Start, 10.0, 10.0, Some(0.2)),
        touch(1, TouchPhase::Move, 12.0, 11.0, Some(0.5)),
        touch(1, TouchPhase::Move, 14.0, 12.0, Some(0.8)),
    ];
    let o = t.process(&ev, 1.0, 0.016, cfg(false), &OK);
    let g = o.gesture.unwrap();
    assert_eq!(g.kind, PointerKind::Pen);
    assert!(g.started);
    assert_eq!(g.points.len(), 3);
    assert_eq!(g.points[2].pressure, Some(0.8));
    let o = t.process(
        &[touch(1, TouchPhase::End, 15.0, 12.0, Some(0.0))],
        1.016,
        0.016,
        cfg(false),
        &OK,
    );
    assert!(o.gesture.unwrap().ended);
}

#[test]
fn two_finger_pinch_never_draws_even_when_fingers_may_draw() {
    let mut t = InputTracker::default();
    let o = t.process(
        &[touch(1, TouchPhase::Start, 10.0, 10.0, None)],
        1.0,
        0.016,
        cfg(true),
        &OK,
    );
    assert!(
        o.gesture.is_none(),
        "finger stroke must wait out the commit delay"
    );
    let ev = vec![
        touch(2, TouchPhase::Start, 50.0, 10.0, None),
        touch(1, TouchPhase::Move, 5.0, 10.0, None),
        touch(2, TouchPhase::Move, 60.0, 10.0, None),
    ];
    let o = t.process(&ev, 1.03, 0.016, cfg(true), &OK);
    assert!(o.gesture.is_none());
    let o = t.process(
        &[touch(1, TouchPhase::Move, 4.0, 10.0, None)],
        1.2,
        0.016,
        cfg(true),
        &OK,
    );
    assert!(o.gesture.is_none());
    t.process(
        &[
            touch(1, TouchPhase::End, 4.0, 10.0, None),
            touch(2, TouchPhase::End, 60.0, 10.0, None),
        ],
        1.3,
        0.016,
        cfg(true),
        &OK,
    );
    assert!(!t.is_multi_touch());
}

#[test]
fn strict_mode_finger_only_pans() {
    let mut t = InputTracker::default();
    t.process(
        &[touch(1, TouchPhase::Start, 10.0, 10.0, None)],
        1.0,
        0.016,
        cfg(false),
        &OK,
    );
    let o = t.process(
        &[touch(1, TouchPhase::Move, 10.0, 30.0, None)],
        1.016,
        0.016,
        cfg(false),
        &OK,
    );
    assert!(o.gesture.is_none());
    assert!((o.pan.y - 20.0).abs() < 1e-3);
}

#[test]
fn palm_is_ignored_while_pen_is_down() {
    let mut t = InputTracker::default();
    t.process(
        &[touch(1, TouchPhase::Start, 10.0, 10.0, Some(0.5))],
        1.0,
        0.016,
        cfg(true),
        &OK,
    );
    let o = t.process(
        &[
            touch(2, TouchPhase::Start, 200.0, 200.0, None),
            touch(2, TouchPhase::Move, 210.0, 220.0, None),
            touch(1, TouchPhase::Move, 20.0, 10.0, Some(0.6)),
        ],
        1.016,
        0.016,
        cfg(true),
        &OK,
    );
    let g = o.gesture.unwrap();
    assert!(!g.cancelled);
    assert_eq!(g.points.len(), 1);
    assert_eq!(o.pan, Vec2::ZERO);
}

#[test]
fn two_strokes_in_one_slow_frame_both_stay_whole() {
    let button = |x: f32, pressed| Event::PointerButton {
        pos: Pos2::new(x, 0.0),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let to = |x: f32| Event::PointerMoved(Pos2::new(x, 0.0));
    let mut events = vec![
        button(0.0, true),
        to(5.0),
        button(9.0, false),
        to(20.0),
        button(20.0, true),
        to(25.0),
        button(29.0, false),
        button(40.0, true),
        to(45.0),
    ];
    let mut t = InputTracker::default();
    let mut strokes = Vec::new();
    while !events.is_empty() {
        let rest = second_stroke(&events).map_or(Vec::new(), |at| events.split_off(at));
        let g = t.process(&events, 1.0, 0.1, cfg(false), &OK).gesture;
        let g = g.unwrap();
        let xs: Vec<f32> = g.points.iter().map(|p| p.pos.x).collect();
        strokes.push((g.started, g.ended, xs));
        events = rest;
    }
    assert_eq!(
        strokes,
        [
            (true, true, vec![0.0, 5.0, 9.0]),
            (true, true, vec![20.0, 25.0, 29.0]),
            (true, false, vec![40.0, 45.0]),
        ]
    );
}

#[test]
fn mouse_draws_without_drag_threshold() {
    let mut t = InputTracker::default();
    let ev = vec![
        Event::PointerMoved(Pos2::new(5.0, 5.0)),
        Event::PointerButton {
            pos: Pos2::new(5.0, 5.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        },
        Event::PointerMoved(Pos2::new(6.0, 5.0)),
        Event::PointerMoved(Pos2::new(7.0, 5.0)),
    ];
    let g = t.process(&ev, 1.0, 0.016, cfg(false), &OK).gesture.unwrap();
    assert_eq!(g.kind, PointerKind::Mouse);
    assert_eq!(g.points.len(), 3);
}

#[test]
fn finger_right_after_pen_lift_is_a_palm() {
    let mut t = InputTracker::default();
    t.process(
        &[touch(1, TouchPhase::Start, 10.0, 10.0, Some(0.5))],
        1.0,
        0.016,
        cfg(true),
        &OK,
    );
    t.process(
        &[touch(1, TouchPhase::End, 12.0, 10.0, Some(0.0))],
        1.1,
        0.016,
        cfg(true),
        &OK,
    );
    t.process(
        &[touch(2, TouchPhase::Start, 300.0, 300.0, None)],
        1.2,
        0.016,
        cfg(true),
        &OK,
    );
    let o = t.process(
        &[touch(2, TouchPhase::Move, 310.0, 320.0, None)],
        1.4,
        0.016,
        cfg(true),
        &OK,
    );
    assert!(o.gesture.is_none());
    // After the window a finger is a finger again.
    t.process(
        &[touch(2, TouchPhase::End, 310.0, 320.0, None)],
        1.5,
        0.016,
        cfg(true),
        &OK,
    );
    t.process(
        &[touch(3, TouchPhase::Start, 50.0, 50.0, None)],
        2.5,
        0.016,
        cfg(true),
        &OK,
    );
    let o = t.process(&[], 2.6, 0.016, cfg(true), &OK);
    assert!(o.gesture.is_some());
}

#[test]
fn two_and_three_finger_taps_report_count() {
    let mut t = InputTracker::default();
    t.process(
        &[
            touch(1, TouchPhase::Start, 10.0, 10.0, None),
            touch(2, TouchPhase::Start, 60.0, 10.0, None),
        ],
        1.0,
        0.016,
        cfg(false),
        &OK,
    );
    let o = t.process(
        &[
            touch(1, TouchPhase::End, 10.0, 10.0, None),
            touch(2, TouchPhase::End, 60.0, 10.0, None),
        ],
        1.1,
        0.016,
        cfg(false),
        &OK,
    );
    assert_eq!(o.tap_fingers, 2);
    t.process(
        &[
            touch(1, TouchPhase::Start, 10.0, 10.0, None),
            touch(2, TouchPhase::Start, 60.0, 10.0, None),
            touch(3, TouchPhase::Start, 110.0, 10.0, None),
        ],
        2.0,
        0.016,
        cfg(false),
        &OK,
    );
    let o = t.process(
        &[
            touch(1, TouchPhase::End, 10.0, 10.0, None),
            touch(2, TouchPhase::End, 60.0, 10.0, None),
            touch(3, TouchPhase::End, 110.0, 10.0, None),
        ],
        2.1,
        0.016,
        cfg(false),
        &OK,
    );
    assert_eq!(o.tap_fingers, 3);
}

#[test]
fn pressure_curves_shape_response() {
    assert!(
        map_pressure(0.25, PressureCurve::Soft, true)
            > map_pressure(0.25, PressureCurve::Linear, true)
    );
    assert!(
        map_pressure(0.25, PressureCurve::Firm, true)
            < map_pressure(0.25, PressureCurve::Linear, true)
    );
    assert_eq!(map_pressure(0.9, PressureCurve::Linear, false), 0.5);
}

#[test]
fn palm_cannot_pan_or_pinch_while_pen_is_down() {
    let mut t = InputTracker::default();
    t.process(
        &[touch(1, TouchPhase::Start, 10.0, 10.0, Some(0.4))],
        1.0,
        0.016,
        cfg(false),
        &OK,
    );
    // two palm contacts land and drag
    let ev = vec![
        touch(2, TouchPhase::Start, 300.0, 300.0, None),
        touch(3, TouchPhase::Start, 340.0, 320.0, None),
        touch(2, TouchPhase::Move, 300.0, 380.0, None),
        touch(3, TouchPhase::Move, 340.0, 400.0, None),
        touch(1, TouchPhase::Move, 20.0, 10.0, Some(0.5)),
    ];
    let o = t.process(&ev, 1.016, 0.016, cfg(false), &OK);
    assert_eq!(o.pan, Vec2::ZERO);
    assert!(o.pinch.is_none());
    assert!(o.gesture.is_some_and(|g| !g.cancelled));
}

#[test]
fn mouse_hover_counts_as_pen_proximity_for_palm_window() {
    let mut t = InputTracker::default();
    // pen that reports as a mouse: hover moves, then the hand lands
    t.process(
        &[Event::PointerMoved(Pos2::new(5.0, 5.0))],
        1.0,
        0.016,
        cfg(false),
        &OK,
    );
    t.process(
        &[touch(9, TouchPhase::Start, 200.0, 200.0, None)],
        1.2,
        0.016,
        cfg(false),
        &OK,
    );
    let o = t.process(
        &[touch(9, TouchPhase::Move, 200.0, 260.0, None)],
        1.25,
        0.016,
        cfg(false),
        &OK,
    );
    assert_eq!(
        o.pan,
        Vec2::ZERO,
        "palm landing during pen hover must not scroll"
    );
}

#[test]
fn finger_pan_needs_hysteresis_and_can_be_disabled() {
    let mut t = InputTracker::default();
    t.process(
        &[touch(1, TouchPhase::Start, 10.0, 10.0, None)],
        5.0,
        0.016,
        cfg(false),
        &OK,
    );
    let o = t.process(
        &[touch(1, TouchPhase::Move, 10.0, 14.0, None)],
        5.016,
        0.016,
        cfg(false),
        &OK,
    );
    assert_eq!(o.pan, Vec2::ZERO, "4 px jitter is not a pan");
    let o = t.process(
        &[touch(1, TouchPhase::Move, 10.0, 30.0, None)],
        5.032,
        0.016,
        cfg(false),
        &OK,
    );
    assert!(
        (o.pan.y - 20.0).abs() < 1e-3,
        "no lost distance once the pan begins: {:?}",
        o.pan
    );
    let mut off = cfg(false);
    off.finger_pans = false;
    let mut t2 = InputTracker::default();
    t2.process(
        &[touch(1, TouchPhase::Start, 10.0, 10.0, None)],
        6.0,
        0.016,
        off,
        &OK,
    );
    let o = t2.process(
        &[touch(1, TouchPhase::Move, 10.0, 90.0, None)],
        6.016,
        0.016,
        off,
        &OK,
    );
    assert_eq!(o.pan, Vec2::ZERO);
}

#[test]
fn own_pinch_reports_zoom_and_whole_hand_is_ignored() {
    let mut t = InputTracker::default();
    t.process(
        &[
            touch(1, TouchPhase::Start, 100.0, 100.0, None),
            touch(2, TouchPhase::Start, 200.0, 100.0, None),
        ],
        8.0,
        0.016,
        cfg(false),
        &OK,
    );
    t.process(&[], 8.016, 0.016, cfg(false), &OK);
    let o = t.process(
        &[
            touch(1, TouchPhase::Move, 80.0, 100.0, None),
            touch(2, TouchPhase::Move, 220.0, 100.0, None),
        ],
        8.032,
        0.016,
        cfg(false),
        &OK,
    );
    let p = o.pinch.expect("pinch");
    assert!(p.zoom > 1.3, "{}", p.zoom);
    let mut h = InputTracker::default();
    let ev: Vec<Event> = (0..5)
        .map(|i| touch(i, TouchPhase::Start, 50.0 + i as f32 * 30.0, 50.0, None))
        .collect();
    let o = h.process(&ev, 9.0, 0.016, cfg(true), &OK);
    assert!(o.gesture.is_none() && o.pinch.is_none());
}

// ---- native pen end to end ------------------------------------------------------------

mod native {
    use super::*;
    use crate::engine::pen::{
        self, PalmMode, PenConfig, PenPacket, PenPhysical, PenSession, PressureResponse,
    };

    fn pk(t: f64, x: f32, y: f32, raw: u32, contact: bool, tilt: [f32; 2]) -> PenPacket {
        PenPacket {
            pointer_id: 9,
            pos_px: [x, y],
            pressure_raw: raw,
            pressure_max: 4095,
            tilt_deg: tilt,
            rotation_deg: 0.0,
            time_ms: t,
            physical: PenPhysical {
                in_range: true,
                in_contact: contact,
                ..Default::default()
            },
        }
    }

    fn frame(
        tr: &mut InputTracker,
        session: &mut PenSession,
        packets: &[PenPacket],
        now: f64,
    ) -> FrameOutput {
        let (points, _) = session.ingest(packets, now, 1.0);
        let cfg = cfg(session);
        let (native, hover_t) = pen::points_to_events(&points);
        if let Some(t) = hover_t {
            tr.note_pen_presence(t);
        }
        let (events, meta): (Vec<_>, Vec<_>) = native.into_iter().unzip();
        tr.process_with_meta(&events, &meta, now, 1.0 / 60.0, cfg, &|_| true)
    }

    fn cfg(session: &PenSession) -> InputConfig {
        InputConfig {
            palm: PalmMode::Strict,
            pen_in_range: session.in_range,
            pen_in_contact: session.in_contact,
            ..InputConfig::basic(false, 0.65, true, 8.0)
        }
    }

    #[test]
    fn every_coalesced_report_reaches_the_stroke_with_its_tilt_and_pressure() {
        let mut s = PenSession::new(PenConfig::default(), PressureResponse::default());
        let mut tr = InputTracker::default();
        // Eight reports in one frame (a 240 Hz pen at 30 fps), each leaning a bit more.
        let packets: Vec<PenPacket> = (0..8)
            .map(|i| {
                pk(
                    1000.0 + i as f64 * 4.0,
                    100.0 + i as f32 * 5.0,
                    80.0,
                    500 * (i + 1),
                    true,
                    [i as f32 * 5.0, -(i as f32)],
                )
            })
            .collect();
        let out = frame(&mut tr, &mut s, &packets, 5.0);
        let g = out.gesture.expect("a gesture");
        assert!(g.started && !g.ended);
        assert_eq!(g.points.len(), 8, "no report is dropped or merged");
        assert!(
            g.points.windows(2).all(|w| w[0].t < w[1].t),
            "hardware order and time are kept"
        );
        assert_eq!(g.points[3].tilt, [15.0, -3.0], "tilt rides on each sample");
        assert!(
            (g.points[7].pressure.unwrap() - 4000.0 / 4095.0).abs() < 1e-5,
            "raw pressure goes through unchanged"
        );
        assert_eq!(g.kind, PointerKind::Pen);
    }

    #[test]
    fn hover_makes_no_ink_but_the_pen_lift_ends_the_stroke() {
        let mut s = PenSession::new(PenConfig::default(), PressureResponse::default());
        let mut tr = InputTracker::default();
        let out = frame(
            &mut tr,
            &mut s,
            &[
                pk(0.0, 50.0, 50.0, 0, false, [0.0; 2]),
                pk(4.0, 52.0, 50.0, 0, false, [0.0; 2]),
            ],
            1.0,
        );
        assert!(out.gesture.is_none(), "hovering never draws");
        let out = frame(
            &mut tr,
            &mut s,
            &[
                pk(8.0, 54.0, 50.0, 900, true, [0.0; 2]),
                pk(12.0, 60.0, 50.0, 1200, true, [0.0; 2]),
            ],
            1.02,
        );
        assert!(out.gesture.as_ref().is_some_and(|g| g.started));
        let out = frame(
            &mut tr,
            &mut s,
            &[pk(16.0, 64.0, 50.0, 0, false, [0.0; 2])],
            1.04,
        );
        assert!(
            out.gesture.is_some_and(|g| g.ended),
            "lifting the pen ends the stroke"
        );
    }

    fn finger(id: u64, phase: TouchPhase, x: f32, y: f32) -> Event {
        Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos: Pos2::new(x, y),
            force: None,
        }
    }

    #[test]
    fn a_lone_finger_beside_a_hovering_pen_is_a_palm_but_two_together_pinch() {
        let mut s = PenSession::new(PenConfig::default(), PressureResponse::default());
        let mut tr = InputTracker::default();
        frame(
            &mut tr,
            &mut s,
            &[pk(0.0, 10.0, 10.0, 0, false, [0.0; 2])],
            1.0,
        );
        assert!(s.in_range && !s.in_contact);
        let c = cfg(&s);
        // One finger lands and drags: ignored, so it neither draws nor pans.
        let ev = [
            finger(1, TouchPhase::Start, 300.0, 300.0),
            finger(1, TouchPhase::Move, 340.0, 340.0),
        ];
        let out = tr.process(&ev, 1.1, 1.0 / 60.0, c, &|_| true);
        assert!(
            out.gesture.is_none() && out.pan == Vec2::ZERO,
            "a single finger beside the pen does nothing"
        );
        tr.process(
            &[finger(1, TouchPhase::End, 340.0, 340.0)],
            1.2,
            1.0 / 60.0,
            c,
            &|_| true,
        );

        // Two fingers landing together: a pinch gets through.
        let mut tr = InputTracker::default();
        tr.process(
            &[
                finger(1, TouchPhase::Start, 200.0, 300.0),
                finger(2, TouchPhase::Start, 300.0, 300.0),
            ],
            2.0,
            1.0 / 60.0,
            c,
            &|_| true,
        );
        assert!(
            tr.is_multi_touch(),
            "two fingers together form a multi-touch gesture"
        );
        let out = tr.process(
            &[
                finger(1, TouchPhase::Move, 180.0, 300.0),
                finger(2, TouchPhase::Move, 320.0, 300.0),
            ],
            2.02,
            1.0 / 60.0,
            c,
            &|_| true,
        );
        assert!(out.pinch.is_some_and(|p| p.zoom > 1.0), "and it zooms");
    }

    #[test]
    fn touch_is_ignored_entirely_while_the_nib_is_down() {
        let mut s = PenSession::new(PenConfig::default(), PressureResponse::default());
        let mut tr = InputTracker::default();
        frame(
            &mut tr,
            &mut s,
            &[pk(0.0, 10.0, 10.0, 800, true, [0.0; 2])],
            1.0,
        );
        assert!(s.in_contact);
        let c = cfg(&s);
        tr.process(
            &[
                finger(1, TouchPhase::Start, 200.0, 300.0),
                finger(2, TouchPhase::Start, 300.0, 300.0),
            ],
            1.01,
            1.0 / 60.0,
            c,
            &|_| true,
        );
        assert!(
            !tr.is_multi_touch(),
            "not even two fingers pinch while writing"
        );
    }

    #[test]
    fn with_palm_rejection_off_touch_behaves_as_before() {
        let mut s = PenSession::new(
            PenConfig {
                palm: PalmMode::Off,
                ..Default::default()
            },
            PressureResponse::default(),
        );
        let mut tr = InputTracker::default();
        frame(
            &mut tr,
            &mut s,
            &[pk(0.0, 10.0, 10.0, 0, false, [0.0; 2])],
            1.0,
        );
        let c = InputConfig {
            palm: PalmMode::Off,
            pen_in_range: true,
            ..InputConfig::basic(false, 0.0, true, 8.0)
        };
        let out = tr.process(
            &[
                finger(1, TouchPhase::Start, 300.0, 300.0),
                finger(1, TouchPhase::Move, 380.0, 300.0),
            ],
            2.0,
            1.0 / 60.0,
            c,
            &|_| true,
        );
        assert!(
            out.pan.length() > 0.0 || out.gesture.is_some(),
            "touch still works when rejection is off"
        );
    }

    #[test]
    fn duplicate_egui_pen_events_are_filtered_out() {
        let ids: std::collections::HashSet<u64> = [9u64].into_iter().collect();
        let pen_touch = Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(9),
            phase: TouchPhase::Move,
            pos: Pos2::ZERO,
            force: Some(0.5),
        };
        let finger_touch = finger(4, TouchPhase::Move, 0.0, 0.0);
        assert!(pen::is_pen_duplicate(&pen_touch, &ids, false));
        assert!(
            !pen::is_pen_duplicate(&finger_touch, &ids, true),
            "real fingers are kept"
        );
        assert!(
            pen::is_pen_duplicate(&Event::PointerMoved(Pos2::ZERO), &ids, true),
            "mouse copy dropped while the pen is near"
        );
        assert!(
            !pen::is_pen_duplicate(&Event::PointerMoved(Pos2::ZERO), &ids, false),
            "a real mouse works when the pen is away"
        );
    }

    #[test]
    fn mid_touch_palm_swell_cancels_pan_and_rolls_back_viewport() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static SWOLLEN: AtomicBool = AtomicBool::new(false);
        fn dyn_info(id: u64) -> Option<crate::engine::pen_types::TouchContactInfo> {
            if id != 42 {
                return None;
            }
            let big = SWOLLEN.load(Ordering::Relaxed);
            Some(crate::engine::pen_types::TouchContactInfo {
                width_mm: if big { 24.0 } else { 8.0 },
                height_mm: if big { 22.0 } else { 8.0 },
                confident: true,
                canceled: false,
            })
        }
        SWOLLEN.store(false, Ordering::Relaxed);
        let mut tr = InputTracker::default();
        let c = InputConfig {
            contact_info: dyn_info,
            palm: PalmMode::Strict,
            ..InputConfig::basic(false, 0.65, true, 4.0)
        };
        let o1 = tr.process(
            &[
                finger(42, TouchPhase::Start, 100.0, 100.0),
                finger(42, TouchPhase::Move, 112.0, 100.0),
            ],
            1.0,
            0.016,
            c,
            &|_| true,
        );
        assert!(o1.finger_gesture_started && o1.pan.x > 0.0);
        SWOLLEN.store(true, Ordering::Relaxed);
        let o2 = tr.process(
            &[finger(42, TouchPhase::Move, 125.0, 100.0)],
            1.08,
            0.016,
            c,
            &|_| true,
        );
        assert!(o2.palm_rollback_viewport && o2.pan == Vec2::ZERO);
    }

    #[test]
    fn palm_first_landing_before_pen_rolls_back_viewport() {
        let mut tr = InputTracker::default();
        let c = InputConfig {
            palm: PalmMode::Strict,
            ..InputConfig::basic(false, 0.65, true, 4.0)
        };
        let o1 = tr.process(
            &[
                finger(10, TouchPhase::Start, 200.0, 200.0),
                finger(10, TouchPhase::Move, 220.0, 205.0),
            ],
            2.0,
            0.016,
            c,
            &|_| true,
        );
        assert!(o1.finger_gesture_started && o1.pan.length() > 0.0);
        tr.note_pen_presence(2.12);
        let o2 = tr.process(&[], 2.12, 0.016, c, &|_| true);
        assert!(o2.palm_rollback_viewport);
    }

    #[test]
    fn tilt_palm_cone_rejects_writing_hand_but_allows_other_hand_pinch() {
        let pen_pos = Pos2::new(400.0, 300.0);
        let mut tr = InputTracker::default();
        let c = InputConfig {
            palm: PalmMode::Strict,
            pen_in_range: true,
            pen_in_contact: false,
            pen_pos: Some(pen_pos),
            pen_tilt_deg: [25.0, 25.0],
            writing_hand: crate::engine::pen_types::WritingHand::Right,
            ..InputConfig::basic(false, 0.65, true, 8.0)
        };
        tr.process(
            &[
                finger(1, TouchPhase::Start, 500.0, 410.0),
                finger(2, TouchPhase::Start, 560.0, 460.0),
            ],
            3.0,
            0.016,
            c,
            &|_| true,
        );
        assert!(!tr.is_multi_touch());
        let mut tr2 = InputTracker::default();
        tr2.process(
            &[
                finger(3, TouchPhase::Start, 120.0, 220.0),
                finger(4, TouchPhase::Start, 220.0, 220.0),
            ],
            3.0,
            0.016,
            c,
            &|_| true,
        );
        assert!(tr2.is_multi_touch());
    }
}
