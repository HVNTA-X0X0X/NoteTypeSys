use super::*;

fn physical(contact: bool, barrel: bool, eraser: bool) -> PenPhysical {
    PenPhysical {
        in_range: true,
        in_contact: contact,
        barrel,
        eraser_flag: eraser,
        ..Default::default()
    }
}

fn packet(t_ms: f64, x: f32, y: f32, raw: u32, ph: PenPhysical) -> PenPacket {
    PenPacket {
        pointer_id: 7,
        pos_px: [x, y],
        pressure_raw: raw,
        pressure_max: 4095,
        tilt_deg: [10.0, -5.0],
        rotation_deg: 0.0,
        time_ms: t_ms,
        physical: ph,
    }
}

// ---- flags ---------------------------------------------------------------------------

#[test]
fn pointer_flags_decode_to_named_states() {
    let hover = parse_pointer_flags(POINTER_FLAG_INRANGE, PEN_FLAG_ERASER | PEN_FLAG_INVERTED);
    assert!(hover.in_range && !hover.in_contact && hover.eraser_flag && hover.inverted);
    assert_eq!(parse_pointer_flags(0, 0), PenPhysical::default());
    assert!(parse_pointer_flags(POINTER_FLAG_SECONDBUTTON, 0).second_button);
    assert!(parse_pointer_flags(POINTER_FLAG_THIRDBUTTON, 0).third_button);
}

// ---- pressure ------------------------------------------------------------------------

#[test]
fn a_4096_level_pen_resolves_every_level() {
    assert_eq!(pressure_levels(4095), AES_PRESSURE_LEVELS);
    let mut seen = std::collections::BTreeSet::new();
    for raw in 0..=4095u32 {
        seen.insert((pressure_norm(raw, 4095) * 1_000_000.0) as u32);
    }
    assert_eq!(
        seen.len(),
        4096,
        "each raw level maps to its own normalised value"
    );
    assert_eq!(pressure_norm(0, 4095), 0.0);
    assert_eq!(pressure_norm(4095, 4095), 1.0);
    assert_eq!(pressure_norm(9999, 4095), 1.0, "out of range clamps");
    assert_eq!(pressure_norm(5, 0), 0.0, "unknown maximum is safe");
    // The 1024-level Windows fallback normalises to the same range.
    assert!((pressure_norm(512, 1024) - 0.5).abs() < 1e-6);
}

#[test]
fn every_curve_keeps_its_endpoints_and_stays_monotonic() {
    for curve in [
        PressureCurve::Linear,
        PressureCurve::Soft,
        PressureCurve::Firm,
        PressureCurve::Exponential,
        PressureCurve::Custom,
    ] {
        let r = PressureResponse {
            curve,
            ..Default::default()
        };
        assert!(r.apply(0.0).abs() < 1e-3, "{curve:?} starts at 0");
        assert!((r.apply(1.0) - 1.0).abs() < 1e-3, "{curve:?} ends at 1");
        let mut prev = 0.0;
        for v in r.sample(100) {
            assert!(v + 1e-4 >= prev, "{curve:?} monotonic");
            prev = v;
        }
    }
}

#[test]
fn soft_is_above_linear_and_firm_below() {
    let at = |c| {
        PressureResponse {
            curve: c,
            ..Default::default()
        }
        .apply(0.3)
    };
    assert!(at(PressureCurve::Soft) > at(PressureCurve::Linear));
    assert!(at(PressureCurve::Firm) < at(PressureCurve::Linear));
}

#[test]
fn custom_bezier_follows_its_control_points() {
    // The identity easing is a straight line.
    for x in [0.0, 0.25, 0.5, 0.9, 1.0] {
        assert!((bezier_ease([1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0], x) - x).abs() < 1e-3);
    }
    // Pulling the first control point up makes light pressure respond strongly...
    let boosted = bezier_ease([0.1, 0.9, 0.7, 1.0], 0.2);
    // ...and pulling it down makes light pressure respond weakly.
    let damped = bezier_ease([0.5, 0.0, 0.9, 0.3], 0.2);
    assert!(boosted > 0.5 && damped < 0.1, "{boosted} {damped}");
    // Control points outside 0..=1 cannot break it.
    assert!(bezier_ease([-5.0, 9.0, 5.0, -9.0], 0.5).is_finite());
    let r = PressureResponse {
        curve: PressureCurve::Custom,
        bezier: [0.1, 0.9, 0.7, 1.0],
        enabled: true,
    };
    assert!(r.apply(0.2) > 0.5);
}

#[test]
fn disabled_pressure_is_a_constant() {
    let r = PressureResponse {
        enabled: false,
        ..Default::default()
    };
    assert_eq!(r.apply(0.0), 0.5);
    assert_eq!(r.apply(1.0), 0.5);
}

// ---- prediction ----------------------------------------------------------------------

fn tr(x: f32, y: f32, t: f64) -> Track {
    Track {
        pos: [x, y],
        t_ms: t,
    }
}

#[test]
fn prediction_extends_steady_motion() {
    let h = [tr(0.0, 0.0, 0.0), tr(4.0, 0.0, 4.0), tr(8.0, 0.0, 8.0)];
    let p = predict(&h, 8.0).unwrap();
    assert!(
        p[0] > 8.0 && p[0] <= 8.0 + 8.0 * 1.5 * 1.0,
        "leads the pen: {p:?}"
    );
    assert!(p[1].abs() < 1e-4);
}

#[test]
fn prediction_never_overshoots_wildly() {
    let h = [tr(0.0, 0.0, 0.0), tr(1.0, 0.0, 4.0), tr(40.0, 0.0, 8.0)];
    let p = predict(&h, 20.0).unwrap();
    assert!(
        p[0] - 40.0 <= 39.0 * 1.5 + 1e-3,
        "capped by recent travel: {p:?}"
    );
}

#[test]
fn prediction_declines_when_it_cannot_be_trusted() {
    assert!(predict(&[], 8.0).is_none());
    assert!(predict(&[tr(0.0, 0.0, 0.0)], 8.0).is_none());
    assert!(
        predict(&[tr(0.0, 0.0, 0.0), tr(1.0, 0.0, 100.0)], 8.0).is_none(),
        "stale gap"
    );
    assert!(
        predict(&[tr(0.0, 0.0, 0.0), tr(1.0, 0.0, 4.0)], 0.0).is_none(),
        "off"
    );
    // A hard reversal predicts nothing.
    assert!(
        predict(
            &[tr(0.0, 0.0, 0.0), tr(10.0, 0.0, 4.0), tr(5.0, 0.0, 8.0)],
            8.0
        )
        .is_none()
    );
    // Stationary pen stays put.
    let p = predict(
        &[tr(3.0, 3.0, 0.0), tr(3.0, 3.0, 4.0), tr(3.0, 3.0, 8.0)],
        8.0,
    )
    .unwrap();
    assert_eq!(p, [3.0, 3.0]);
}

// ---- barrel buttons ------------------------------------------------------------------

fn run(t: &mut BarrelTracker, script: &[(f64, PenPhysical)]) -> Vec<(f64, BarrelEvent)> {
    let mut out = Vec::new();
    for (now, p) in script {
        for e in t.update(*now, p) {
            out.push((*now, e));
        }
    }
    out
}

#[test]
fn lower_button_is_an_immediate_momentary_eraser_while_touching_or_hovering() {
    for contact in [false, true] {
        let mut t = BarrelTracker::new(BarrelConfig::default());
        let ev = run(
            &mut t,
            &[
                (0.0, physical(contact, false, false)),
                (10.0, physical(contact, true, false)),
                (500.0, physical(contact, true, false)),
                (510.0, physical(contact, false, false)),
            ],
        );
        assert_eq!(
            ev,
            vec![
                (10.0, BarrelEvent::Begin(PenAction::MomentaryPointEraser)),
                (510.0, BarrelEvent::End(PenAction::MomentaryPointEraser))
            ],
            "contact={contact}"
        );
    }
}

/// The old "hold = lasso, click = radial" binding, to exercise the hold/click machinery.
fn lasso_cfg() -> BarrelConfig {
    let mut c = BarrelConfig::default();
    c.buttons[1] = ButtonBinding {
        hold: PenAction::SmartLasso,
        click: PenAction::QuickToolRadial,
        double: PenAction::Disabled,
    };
    c
}

#[test]
fn default_barrel_buttons_are_both_erasers_and_never_a_lasso() {
    let c = BarrelConfig::default();
    for b in c.buttons {
        assert!(
            matches!(
                b.hold,
                PenAction::MomentaryPointEraser | PenAction::MomentaryStrokeEraser
            ),
            "{:?}",
            b.hold
        );
        assert_eq!(b.click, PenAction::Disabled, "a tap must not switch tools");
    }
    assert_ne!(c.eraser_end, PenAction::SmartLasso);
    // A press on either button erases at once.
    for physical_down in [physical(false, true, false), physical(false, false, true)] {
        let mut t = BarrelTracker::new(BarrelConfig::default());
        let ev = run(&mut t, &[(0.0, physical_down)]);
        assert!(
            matches!(
                ev.as_slice(),
                [(
                    _,
                    BarrelEvent::Begin(
                        PenAction::MomentaryPointEraser | PenAction::MomentaryStrokeEraser
                    )
                )]
            ),
            "{ev:?}"
        );
    }
    // The same signal on both buttons (a single-button pen) still never produces a lasso.
    let mut t = BarrelTracker::new(BarrelConfig::default());
    let ev = run(&mut t, &[(0.0, physical(false, true, true))]);
    assert!(
        ev.iter()
            .all(|(_, e)| !matches!(e, BarrelEvent::Begin(PenAction::SmartLasso))),
        "{ev:?}"
    );
}

#[test]
fn upper_button_hold_is_a_lasso_and_a_quick_press_is_the_radial_menu() {
    // Hold past the delay.
    let mut t = BarrelTracker::new(lasso_cfg());
    let mut ev = run(
        &mut t,
        &[
            (0.0, physical(false, false, true)),
            (100.0, physical(false, false, true)),
        ],
    );
    assert!(ev.is_empty(), "nothing before the hold delay");
    ev.extend(t.tick(250.0).into_iter().map(|e| (250.0, e)));
    assert_eq!(ev, vec![(250.0, BarrelEvent::Begin(PenAction::SmartLasso))]);
    assert_eq!(
        run(&mut t, &[(600.0, physical(false, false, false))]),
        vec![(600.0, BarrelEvent::End(PenAction::SmartLasso))]
    );

    // Quick press while hovering.
    let mut t = BarrelTracker::new(lasso_cfg());
    let ev = run(
        &mut t,
        &[
            (0.0, physical(false, false, true)),
            (120.0, physical(false, false, false)),
        ],
    );
    assert_eq!(
        ev,
        vec![(120.0, BarrelEvent::Fire(PenAction::QuickToolRadial))]
    );
}

#[test]
fn a_click_mid_stroke_does_not_fire() {
    let mut t = BarrelTracker::new(lasso_cfg());
    let ev = run(
        &mut t,
        &[
            (0.0, physical(true, false, true)),
            (100.0, physical(true, false, false)),
        ],
    );
    assert!(
        ev.is_empty(),
        "click_requires_hover keeps strokes safe: {ev:?}"
    );
    let mut cfg = lasso_cfg();
    cfg.click_requires_hover = false;
    let mut t = BarrelTracker::new(cfg);
    let ev = run(
        &mut t,
        &[
            (0.0, physical(true, false, true)),
            (100.0, physical(true, false, false)),
        ],
    );
    assert_eq!(
        ev,
        vec![(100.0, BarrelEvent::Fire(PenAction::QuickToolRadial))]
    );
}

#[test]
fn double_click_fires_once_and_a_lone_click_waits_out_the_window() {
    let mut cfg = BarrelConfig::default();
    cfg.buttons[0] = ButtonBinding {
        hold: PenAction::Disabled,
        click: PenAction::ToggleLastTool,
        double: PenAction::Undo,
    };
    let mut t = BarrelTracker::new(cfg);
    let ev = run(
        &mut t,
        &[
            (0.0, physical(false, true, false)),
            (50.0, physical(false, false, false)),
            (150.0, physical(false, true, false)),
            (200.0, physical(false, false, false)),
        ],
    );
    assert_eq!(
        ev,
        vec![(200.0, BarrelEvent::Fire(PenAction::Undo))],
        "double fires, the single is swallowed"
    );
    assert!(
        t.tick(1000.0).is_empty(),
        "no stray single click afterwards"
    );

    let mut t = BarrelTracker::new(cfg);
    let mut ev = run(
        &mut t,
        &[
            (0.0, physical(false, true, false)),
            (50.0, physical(false, false, false)),
        ],
    );
    assert!(
        ev.is_empty(),
        "single click is held back for the double-click window"
    );
    ev.extend(t.tick(500.0).into_iter().map(|e| (500.0, e)));
    assert_eq!(
        ev,
        vec![(500.0, BarrelEvent::Fire(PenAction::ToggleLastTool))]
    );
}

#[test]
fn buttons_are_remappable_to_any_source() {
    let cfg = BarrelConfig {
        sources: [ButtonSource::SecondButton, ButtonSource::ThirdButton],
        ..Default::default()
    };
    let mut t = BarrelTracker::new(cfg);
    let right = PenPhysical {
        in_range: true,
        second_button: true,
        ..Default::default()
    };
    assert_eq!(
        run(&mut t, &[(0.0, right)]),
        vec![(0.0, BarrelEvent::Begin(PenAction::MomentaryPointEraser))]
    );
    // The old source no longer does anything.
    let mut t = BarrelTracker::new(cfg);
    assert!(run(&mut t, &[(0.0, physical(false, true, false))]).is_empty());
}

#[test]
fn the_eraser_end_and_leaving_range_clean_up() {
    let mut t = BarrelTracker::new(BarrelConfig::default());
    let inv = PenPhysical {
        in_range: true,
        inverted: true,
        ..Default::default()
    };
    let ev = run(
        &mut t,
        &[
            (0.0, inv),
            (
                50.0,
                PenPhysical {
                    in_range: true,
                    ..Default::default()
                },
            ),
        ],
    );
    assert_eq!(
        ev,
        vec![
            (0.0, BarrelEvent::Begin(PenAction::MomentaryStrokeEraser)),
            (50.0, BarrelEvent::End(PenAction::MomentaryStrokeEraser))
        ]
    );
    // Holding the eraser button then walking away must not leave the eraser stuck on.
    let mut t = BarrelTracker::new(BarrelConfig::default());
    run(&mut t, &[(0.0, physical(false, true, false))]);
    assert_eq!(
        t.release_all(),
        vec![BarrelEvent::End(PenAction::MomentaryPointEraser)]
    );
    assert!(!t.is_down(0));
}

#[test]
fn disabling_the_eraser_end_leaves_it_to_the_system() {
    let cfg = BarrelConfig {
        eraser_end: PenAction::Disabled,
        ..Default::default()
    };
    let mut t = BarrelTracker::new(cfg);
    let inv = PenPhysical {
        in_range: true,
        inverted: true,
        ..Default::default()
    };
    assert!(run(&mut t, &[(0.0, inv)]).is_empty());
}

// ---- palm ----------------------------------------------------------------------------

#[test]
fn contact_size_separates_fingers_from_palms() {
    assert!(!is_palm_contact(9.0, 11.0));
    assert!(is_palm_contact(12.0, 22.0));
    assert!(is_palm_contact(30.0, 30.0));
}

#[test]
fn strict_rejection_blocks_single_touches_near_the_pen_but_allows_a_pinch() {
    use PalmMode::*;
    // Pen touching: nothing gets through, not even two fingers.
    assert!(reject_new_finger(Strict, true, true, None, 1));
    // Pen hovering: a lone finger is a hand, but a second finger arriving together is a pinch.
    assert!(reject_new_finger(Strict, true, false, None, 0));
    assert!(!reject_new_finger(Strict, true, false, None, 1));
    // Pen gone: touch is normal.
    assert!(!reject_new_finger(Strict, false, false, None, 0));
    // Contact mode ignores touch only while the nib is down.
    assert!(!reject_new_finger(Contact, true, false, None, 0));
    assert!(reject_new_finger(Contact, true, true, None, 0));
    // Off lets everything through, even big contacts.
    assert!(!reject_new_finger(Off, true, true, Some((30.0, 30.0)), 0));
    // A palm-sized contact is rejected even with no pen around.
    assert!(reject_new_finger(
        Strict,
        false,
        false,
        Some((25.0, 25.0)),
        3
    ));
}

// ---- session -------------------------------------------------------------------------

#[test]
fn session_converts_coalesced_packets_to_ordered_points() {
    let mut s = PenSession::new(PenConfig::default(), PressureResponse::default());
    let packets: Vec<PenPacket> = (0..8)
        .map(|i| {
            packet(
                1000.0 + i as f64 * 4.0,
                200.0 + i as f32 * 3.0,
                100.0,
                1000 + i * 400,
                physical(true, false, false),
            )
        })
        .collect();
    let (pts, _) = s.ingest(&packets, 10.0, 2.0);
    assert_eq!(pts.len(), 8, "every coalesced packet becomes a point");
    assert_eq!(pts[0].phase, PenPhase::Down);
    assert!(pts[1..].iter().all(|p| p.phase == PenPhase::Move));
    // Physical pixels become logical points.
    assert_eq!(pts[0].pos, Pos2::new(100.0, 50.0));
    // Timestamps are ordered and end at "now".
    assert!(pts.windows(2).all(|w| w[0].t < w[1].t));
    assert!((pts.last().unwrap().t - 10.0).abs() < 1e-9);
    // 4 ms apart is a 250 Hz digitizer.
    assert!(
        (s.telemetry.report_rate_hz() - 250.0).abs() < 1.0,
        "{}",
        s.telemetry.report_rate_hz()
    );
    assert_eq!(s.telemetry.last_batch, 8);
    assert!(s.in_contact && s.in_range && s.native_seen);
    // Pressure is carried at full resolution and tilt passes through.
    assert!((pts[1].pressure_raw - 1400.0 / 4095.0).abs() < 1e-6);
    assert_eq!(pts[0].tilt_deg, [10.0, -5.0]);
}

#[test]
fn session_tracks_hover_down_up_and_leave() {
    let mut s = PenSession::new(PenConfig::default(), PressureResponse::default());
    let (p, _) = s.ingest(
        &[packet(0.0, 10.0, 10.0, 0, physical(false, false, false))],
        1.0,
        1.0,
    );
    assert_eq!(p[0].phase, PenPhase::Hover);
    assert!(
        s.in_range && !s.in_contact && s.suppress_touch(),
        "strict mode suppresses touch while hovering"
    );
    let (p, _) = s.ingest(
        &[packet(10.0, 11.0, 10.0, 800, physical(true, false, false))],
        1.01,
        1.0,
    );
    assert_eq!(p[0].phase, PenPhase::Down);
    let (p, _) = s.ingest(
        &[packet(20.0, 12.0, 10.0, 0, physical(false, false, false))],
        1.02,
        1.0,
    );
    assert_eq!(p[0].phase, PenPhase::Up);
    let gone = PenPhysical::default();
    let (_, ev) = s.ingest(&[packet(30.0, 12.0, 10.0, 0, gone)], 1.03, 1.0);
    assert!(!s.in_range && !s.suppress_touch());
    assert!(ev.is_empty());
}

#[test]
fn a_pen_that_goes_quiet_is_treated_as_gone_and_releases_its_buttons() {
    let mut s = PenSession::new(PenConfig::default(), PressureResponse::default());
    let (_, ev) = s.ingest(
        &[packet(0.0, 1.0, 1.0, 0, physical(false, true, false))],
        1.0,
        1.0,
    );
    assert_eq!(
        ev,
        vec![BarrelEvent::Begin(PenAction::MomentaryPointEraser)]
    );
    let (_, ev) = s.ingest(&[], 2.0, 1.0);
    assert!(!s.in_range);
    assert_eq!(
        ev,
        vec![BarrelEvent::End(PenAction::MomentaryPointEraser)],
        "the eraser is never left stuck on"
    );
    let (_, _) = s.ingest(&[], 5.0, 1.0);
    assert!(
        !s.native_seen,
        "native stream considered dormant after a few seconds"
    );
}

#[test]
fn hold_timers_run_on_the_hardware_clock_even_with_no_new_packets() {
    let pc = PenConfig {
        barrel: lasso_cfg(),
        ..Default::default()
    };
    let mut s = PenSession::new(pc, PressureResponse::default());
    // Hardware clock far from the egui clock: 9,000,000 ms vs 1 s.
    let (_, ev) = s.ingest(
        &[packet(
            9_000_000.0,
            1.0,
            1.0,
            0,
            physical(false, false, true),
        )],
        1.0,
        1.0,
    );
    assert!(ev.is_empty(), "pressed just now: no hold yet");
    // 300 ms later by the egui clock, a frame with no packets: the hold delay has elapsed.
    let (_, ev) = s.ingest(&[], 1.3, 1.0);
    assert_eq!(ev, vec![BarrelEvent::Begin(PenAction::SmartLasso)]);
}

#[test]
fn session_applies_the_pressure_curve_and_tracks_the_highest_level_seen() {
    let r = PressureResponse {
        curve: PressureCurve::Firm,
        ..Default::default()
    };
    let mut s = PenSession::new(PenConfig::default(), r);
    let (pts, _) = s.ingest(
        &[
            packet(0.0, 0.0, 0.0, 2048, physical(true, false, false)),
            packet(4.0, 1.0, 0.0, 4095, physical(true, false, false)),
        ],
        1.0,
        1.0,
    );
    assert!((pts[0].pressure - (2048.0 / 4095.0f32).powi(2)).abs() < 1e-5);
    assert_eq!(s.telemetry.max_seen, 4095);
}

#[test]
fn session_predicts_ahead_of_a_moving_pen() {
    let mut s = PenSession::new(PenConfig::default(), PressureResponse::default());
    let packets: Vec<PenPacket> = (0..4)
        .map(|i| {
            packet(
                i as f64 * 4.0,
                100.0 + i as f32 * 6.0,
                50.0,
                2000,
                physical(true, false, false),
            )
        })
        .collect();
    s.ingest(&packets, 1.0, 1.0);
    let p = s.predicted().unwrap();
    assert!(p.x > 118.0, "{p:?}");
    let mut off = PenSession::new(
        PenConfig {
            predict_ms: 0.0,
            ..Default::default()
        },
        PressureResponse::default(),
    );
    off.ingest(&packets, 1.0, 1.0);
    assert!(off.predicted().is_none());
}
