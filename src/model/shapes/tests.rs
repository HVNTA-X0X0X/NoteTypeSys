use super::*;

fn shape(kind: ShapeKind, points: &[(f32, f32)]) -> VectorShape {
    VectorShape::simple(
        kind,
        points.to_vec(),
        super::super::ink::RgbaColor::rgb(0, 0, 0),
        None,
        0.5,
    )
}

fn bounds(paths: &[Path]) -> ((f32, f32), (f32, f32)) {
    let all: Vec<_> = paths.iter().flat_map(|p| p.pts.iter()).collect();
    (
        (
            all.iter().map(|p| p.0).fold(f32::MAX, f32::min),
            all.iter().map(|p| p.1).fold(f32::MAX, f32::min),
        ),
        (
            all.iter().map(|p| p.0).fold(f32::MIN, f32::max),
            all.iter().map(|p| p.1).fold(f32::MIN, f32::max),
        ),
    )
}

#[test]
fn every_kind_produces_an_outline_inside_its_control_box() {
    let cases = [
        (ShapeKind::Line, vec![(10.0, 10.0), (50.0, 30.0)]),
        (ShapeKind::Arrow, vec![(10.0, 10.0), (50.0, 30.0)]),
        (ShapeKind::DoubleArrow, vec![(10.0, 10.0), (50.0, 30.0)]),
        (ShapeKind::Rectangle, vec![(10.0, 10.0), (50.0, 30.0)]),
        (ShapeKind::Circle, vec![(10.0, 10.0), (40.0, 40.0)]),
        (ShapeKind::Ellipse, vec![(10.0, 10.0), (50.0, 30.0)]),
        (
            ShapeKind::Triangle,
            vec![(30.0, 10.0), (50.0, 40.0), (10.0, 40.0)],
        ),
        (
            ShapeKind::Polygon,
            vec![
                (10.0, 10.0),
                (40.0, 10.0),
                (50.0, 30.0),
                (25.0, 45.0),
                (5.0, 30.0),
            ],
        ),
        (
            ShapeKind::Arc,
            vec![(10.0, 30.0), (30.0, 10.0), (50.0, 30.0)],
        ),
        (
            ShapeKind::SpeechBubble,
            vec![(10.0, 10.0), (60.0, 35.0), (22.0, 50.0)],
        ),
    ];
    for (kind, pts) in cases {
        let paths = outline(&shape(kind, &pts));
        assert!(!paths.is_empty(), "{kind:?} draws something");
        let ((x0, y0), (x1, y1)) = bounds(&paths);
        let (lo, hi) = (
            pts.iter().map(|p| p.0).fold(f32::MAX, f32::min),
            pts.iter().map(|p| p.0).fold(f32::MIN, f32::max),
        );
        assert!(
            x0 >= lo - 12.0 && x1 <= hi + 12.0,
            "{kind:?} x range {x0}..{x1}"
        );
        assert!(y1 > y0 && x1 > x0, "{kind:?} has extent");
    }
    assert!(
        outline(&shape(ShapeKind::Line, &[(1.0, 1.0)])).is_empty(),
        "too few points draws nothing"
    );
}

#[test]
fn arrows_have_one_or_two_heads_and_a_shaft() {
    let n = |k| outline(&shape(k, &[(0.0, 0.0), (40.0, 0.0)])).len();
    assert_eq!(
        (
            n(ShapeKind::Line),
            n(ShapeKind::Arrow),
            n(ShapeKind::DoubleArrow)
        ),
        (1, 2, 3)
    );
    // Both heads of a double arrow point outward: their tips are the endpoints.
    let d = outline(&shape(ShapeKind::DoubleArrow, &[(0.0, 0.0), (40.0, 0.0)]));
    assert_eq!(d[1].pts[1], (40.0, 0.0));
    assert_eq!(d[2].pts[1], (0.0, 0.0));
}

#[test]
fn an_arc_passes_through_its_three_points_and_bulges_toward_the_middle_one() {
    let s = shape(ShapeKind::Arc, &[(0.0, 0.0), (20.0, -10.0), (40.0, 0.0)]);
    let pts = &outline(&s)[0].pts;
    assert!((pts[0].0 - 0.0).abs() < 1e-3 && (pts.last().unwrap().0 - 40.0).abs() < 1e-3);
    let top = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    assert!(
        (top - -10.0).abs() < 0.2,
        "the highest point reaches the middle handle: {top}"
    );
    // The other way round bulges the other way.
    let down = &outline(&shape(
        ShapeKind::Arc,
        &[(0.0, 0.0), (20.0, 10.0), (40.0, 0.0)],
    ))[0]
        .pts;
    assert!(down.iter().map(|p| p.1).fold(f32::MIN, f32::max) > 9.8);
    // Collinear points degrade to a straight segment instead of NaNs.
    let flat = &outline(&shape(
        ShapeKind::Arc,
        &[(0.0, 0.0), (20.0, 0.0), (40.0, 0.0)],
    ))[0]
        .pts;
    assert!(flat.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
}

#[test]
fn circle_through_three_points_is_exact() {
    let ((cx, cy), r) = circle_through((10.0, 0.0), (0.0, 10.0), (-10.0, 0.0)).unwrap();
    assert!(cx.abs() < 1e-4 && cy.abs() < 1e-4 && (r - 10.0).abs() < 1e-4);
    assert!(circle_through((0.0, 0.0), (1.0, 1.0), (2.0, 2.0)).is_none());
}

#[test]
fn a_spline_passes_through_its_points_and_closes_on_itself() {
    let pts = [(10.0, 10.0), (30.0, 12.0), (32.0, 13.0), (50.0, 40.0)];
    let curve = spline_curve(&pts);
    for p in pts {
        assert!(
            curve.iter().any(|c| (c.0 - p.0).hypot(c.1 - p.1) < 1e-3),
            "{p:?} is not on the curve"
        );
    }
    // Smooth: no sharp turn between neighbouring pieces.
    for w in curve.windows(3) {
        let (a, b) = (
            (w[1].0 - w[0].0, w[1].1 - w[0].1),
            (w[2].0 - w[1].0, w[2].1 - w[1].1),
        );
        let cos = (a.0 * b.0 + a.1 * b.1) / (a.0.hypot(a.1) * b.0.hypot(b.1));
        assert!(cos > 0.8, "kink of cos {cos}");
    }
    let ring = [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (0.0, 10.0),
        (0.0, 0.0),
    ];
    let shape = VectorShape::simple(ShapeKind::Spline, ring.to_vec(), ink(), None, 0.5);
    let paths = outline(&shape);
    assert!(paths.len() == 1 && paths[0].closed && paths[0].fill);
    // The curve bulges past its points, and the bounds know it.
    assert!(shape.aabb().min_y < -1.6);
    assert_eq!(spline_curve(&[(1.0, 1.0), (2.0, 2.0)]).len(), 2);
}

fn ink() -> crate::model::ink::RgbaColor {
    crate::model::ink::RgbaColor::rgb(0, 0, 0)
}

fn filled_area(poly: &[(f32, f32)]) -> f32 {
    fill_outline(poly)
        .iter()
        .map(|[a, b, c, d]| ((b.0 - a.0) + (c.0 - d.0)) * 0.5 * (d.1 - a.1))
        .sum()
}

#[test]
fn a_freehand_loop_fills_once_even_where_it_crosses_itself() {
    let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
    assert!((filled_area(&square) - 100.0).abs() < 1e-3);
    // Traced twice: still one square.
    let twice: Vec<_> = square.iter().chain(&square).copied().collect();
    assert!((filled_area(&twice) - 100.0).abs() < 1e-3);
    // A bow tie is two triangles that meet in the middle.
    let bow = [(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)];
    assert!((filled_area(&bow) - 50.0).abs() < 1e-3);
    assert!(fill_outline(&[(0.0, 0.0), (1.0, 1.0)]).is_empty());
    assert!(fill_outline(&[(0.0, 0.0), (f32::NAN, 1.0), (2.0, 0.0)]).is_empty());
    // A dense scribble stays bounded.
    let scribble: Vec<_> = (0..400)
        .map(|i| {
            let t = i as f32 * 2.4;
            (50.0 + 40.0 * t.cos(), 50.0 + 40.0 * (t * 1.3).sin())
        })
        .collect();
    assert!(fill_outline(&scribble).len() < 60_000);
}

#[test]
fn triangulation_covers_a_concave_outline_exactly() {
    // An L shape (concave) has area 3 and needs 4 triangles.
    let l = [
        (0.0, 0.0),
        (2.0, 0.0),
        (2.0, 1.0),
        (1.0, 1.0),
        (1.0, 2.0),
        (0.0, 2.0),
    ];
    let tris = triangulate(&l);
    assert_eq!(tris.len(), 4);
    let area: f32 = tris
        .iter()
        .map(|t| {
            let (a, b, c) = (l[t[0]], l[t[1]], l[t[2]]);
            ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs() * 0.5
        })
        .sum();
    assert!((area - 3.0).abs() < 1e-4, "{area}");
    // Either winding works, and the speech bubble (concave at the tail) fills fully.
    let rev: Vec<_> = l.iter().rev().copied().collect();
    assert_eq!(triangulate(&rev).len(), 4);
    let bubble = &outline(&shape(
        ShapeKind::SpeechBubble,
        &[(0.0, 0.0), (40.0, 20.0), (10.0, 32.0)],
    ))[0]
        .pts;
    assert_eq!(triangulate(bubble).len(), bubble.len() - 2);
    assert!(triangulate(&[(0.0, 0.0), (1.0, 1.0)]).is_empty());
    let collinear = triangulate(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 0.0)]);
    let _ = collinear; // must terminate
}

#[test]
fn pulling_a_lines_midpoint_curves_it_and_a_polygons_adds_a_vertex() {
    let mut line = shape(ShapeKind::Line, &[(0.0, 0.0), (40.0, 0.0)]);
    let hs = handles(&line);
    assert_eq!(hs.len(), 3);
    let HandleRole::Mid(i) = hs[2].role else {
        panic!()
    };
    let role = begin_mid_drag(&mut line, i).unwrap();
    drag_handle(
        &mut line,
        Handle {
            pos: (20.0, 0.0),
            role,
        },
        (20.0, -8.0),
        false,
    );
    assert_eq!(line.kind, ShapeKind::Arc);
    assert_eq!(line.points[1], (20.0, -8.0));
    assert_eq!(
        (line.points[0], line.points[2]),
        ((0.0, 0.0), (40.0, 0.0)),
        "the ends stay put"
    );

    let mut tri = shape(ShapeKind::Triangle, &[(0.0, 0.0), (10.0, 0.0), (5.0, 8.0)]);
    let role = begin_mid_drag(&mut tri, 0).unwrap();
    assert_eq!(tri.points.len(), 4);
    assert_eq!(tri.kind, ShapeKind::Polygon);
    drag_handle(
        &mut tri,
        Handle {
            pos: (5.0, 0.0),
            role,
        },
        (5.0, -4.0),
        false,
    );
    assert_eq!(tri.points[1], (5.0, -4.0));
    assert!(
        begin_mid_drag(
            &mut shape(ShapeKind::Rectangle, &[(0.0, 0.0), (1.0, 1.0)]),
            0
        )
        .is_none()
    );
}

#[test]
fn dragging_a_box_corner_resizes_and_a_locked_drag_keeps_proportions() {
    let mut r = shape(ShapeKind::Rectangle, &[(0.0, 0.0), (40.0, 20.0)]);
    let br = handles(&r)
        .into_iter()
        .find(|h| h.pos == (40.0, 20.0))
        .unwrap();
    drag_handle(&mut r, br, (60.0, 20.0), false);
    assert_eq!(r.points, vec![(0.0, 0.0), (60.0, 20.0)]);
    let mut r = shape(ShapeKind::Rectangle, &[(0.0, 0.0), (40.0, 20.0)]);
    drag_handle(&mut r, br, (80.0, 22.0), true);
    let (w, h) = (r.points[1].0 - r.points[0].0, r.points[1].1 - r.points[0].1);
    assert!((w / h - 2.0).abs() < 1e-3, "aspect kept: {w}x{h}");
    // An edge midpoint moves one edge only.
    let mut r = shape(ShapeKind::Rectangle, &[(0.0, 0.0), (40.0, 20.0)]);
    let right = handles(&r)
        .into_iter()
        .find(|h| h.pos == (40.0, 10.0))
        .unwrap();
    drag_handle(&mut r, right, (55.0, 99.0), false);
    assert_eq!(r.points, vec![(0.0, 0.0), (55.0, 20.0)]);
    // A box cannot be dragged inside out.
    let edge = handles(&r)
        .into_iter()
        .find(|h| h.pos == (55.0, 10.0))
        .unwrap();
    drag_handle(&mut r, edge, (-30.0, 0.0), false);
    assert!(r.points[1].0 > r.points[0].0);
    // Circles stay round when a corner is dragged.
    let mut c = shape(ShapeKind::Circle, &[(0.0, 0.0), (20.0, 20.0)]);
    let corner = handles(&c)
        .into_iter()
        .find(|h| h.pos == (20.0, 20.0))
        .unwrap();
    drag_handle(&mut c, corner, (50.0, 30.0), false);
    let (w, h) = (c.points[1].0 - c.points[0].0, c.points[1].1 - c.points[0].1);
    assert!((w - h).abs() < 1e-3);
}

#[test]
fn a_drag_keeps_hold_of_its_handle_as_the_shape_changes_under_it() {
    // Dragging a box corner over many frames: each frame the corner has moved, but the drag
    // still holds the same one.
    let mut r = shape(ShapeKind::Rectangle, &[(0.0, 0.0), (40.0, 20.0)]);
    let k = handles(&r)
        .iter()
        .position(|h| h.pos == (40.0, 20.0))
        .unwrap();
    let t = begin_drag(&mut r, k).unwrap();
    for step in 1..=5 {
        apply_drag(
            &mut r,
            t,
            (40.0 + step as f32 * 5.0, 20.0 + step as f32 * 2.0),
            false,
        );
    }
    assert_eq!(r.points, vec![(0.0, 0.0), (65.0, 30.0)]);
    // A line's midpoint turns into a curve and the same drag keeps pulling it.
    let mut l = shape(ShapeKind::Line, &[(0.0, 0.0), (40.0, 0.0)]);
    let mid_k = handles(&l)
        .iter()
        .position(|h| matches!(h.role, HandleRole::Mid(_)))
        .unwrap();
    let t = begin_drag(&mut l, mid_k).unwrap();
    assert_eq!(l.kind, ShapeKind::Arc);
    apply_drag(&mut l, t, (20.0, -5.0), false);
    apply_drag(&mut l, t, (20.0, -12.0), false);
    assert_eq!(l.points[1], (20.0, -12.0));
    // Polygons gain exactly one vertex however many frames the drag lasts.
    let mut p = shape(ShapeKind::Polygon, &[(0.0, 0.0), (10.0, 0.0), (5.0, 8.0)]);
    let mid_k = handles(&p)
        .iter()
        .position(|h| h.role == HandleRole::Mid(1))
        .unwrap();
    let t = begin_drag(&mut p, mid_k).unwrap();
    for y in [2.0, 4.0, 6.0] {
        apply_drag(&mut p, t, (9.0, y), false);
    }
    assert_eq!(p.points.len(), 4);
    assert_eq!(p.points[2], (9.0, 6.0));
    // Nothing to drag at a bad index.
    assert!(begin_drag(&mut p, 99).is_none());
}

#[test]
fn shift_snaps_line_ends_to_fifteen_degrees_and_keeps_box_proportions() {
    let mut l = shape(ShapeKind::Line, &[(0.0, 0.0), (30.0, 0.0)]);
    let t = begin_drag(&mut l, 1).unwrap();
    apply_drag(&mut l, t, (30.0, 9.0), true); // about 16.7 degrees
    let (dx, dy) = (l.points[1].0, l.points[1].1);
    assert!(
        ((dy.atan2(dx)).to_degrees() - 15.0).abs() < 0.01,
        "{dx},{dy}"
    );
    assert!(
        (dx.hypot(dy) - 30.0_f32.hypot(9.0)).abs() < 0.01,
        "length is kept"
    );
    // Dragging the start end snaps around the fixed far end.
    let mut l = shape(ShapeKind::Arrow, &[(0.0, 0.0), (30.0, 0.0)]);
    let t = begin_drag(&mut l, 0).unwrap();
    apply_drag(&mut l, t, (-20.0, 1.0), true);
    assert!((l.points[0].1).abs() < 0.01, "snapped back to horizontal");
    // Boxes: shift keeps the aspect ratio.
    let mut b = shape(ShapeKind::Ellipse, &[(0.0, 0.0), (40.0, 20.0)]);
    let k = handles(&b)
        .iter()
        .position(|h| h.pos == (40.0, 20.0))
        .unwrap();
    let t = begin_drag(&mut b, k).unwrap();
    apply_drag(&mut b, t, (100.0, 25.0), true);
    let (w, h) = (b.points[1].0 - b.points[0].0, b.points[1].1 - b.points[0].1);
    assert!((w / h - 2.0).abs() < 1e-3);
}

#[test]
fn angles_snap_to_the_chosen_step() {
    let deg = |d: f32| d.to_radians();
    assert!((snap_angle(deg(14.0), 15.0, true) - deg(15.0)).abs() < 1e-5);
    assert!((snap_angle(deg(41.0), 45.0, true) - deg(45.0)).abs() < 1e-5);
    assert!((snap_angle(deg(100.0), 90.0, true) - deg(90.0)).abs() < 1e-5);
    assert_eq!(snap_angle(deg(33.0), 15.0, false), deg(33.0));
    assert!((snap_angle(deg(-44.0), 45.0, true) - deg(-45.0)).abs() < 1e-5);
}

fn polygon(n: usize, r: f32, start_deg: f32, jitter: f32) -> Vec<(f32, f32)> {
    (0..n)
        .map(|i| {
            let a = (start_deg + 360.0 * i as f32 / n as f32).to_radians();
            let j = 1.0 + jitter * (((i * 7 + 3) % 5) as f32 - 2.0) / 2.0;
            (50.0 + r * j * a.cos(), 50.0 + r * j * a.sin())
        })
        .collect()
}

#[test]
fn wobbly_pentagons_and_hexagons_become_regular_and_upright() {
    for n in [5usize, 6] {
        let drawn = polygon(n, 20.0, -80.0, 0.18);
        let reg = regularize_polygon(&drawn).unwrap_or_else(|| panic!("{n}-gon accepted"));
        assert_eq!(reg.len(), n);
        let (cx, cy) = (
            reg.iter().map(|p| p.0).sum::<f32>() / n as f32,
            reg.iter().map(|p| p.1).sum::<f32>() / n as f32,
        );
        assert!(
            (cx - 50.0).abs() < 3.0 && (cy - 50.0).abs() < 3.0,
            "stays where it was drawn"
        );
        let r0 = (reg[0].0 - cx).hypot(reg[0].1 - cy);
        for p in &reg {
            assert!(
                ((p.0 - cx).hypot(p.1 - cy) - r0).abs() < 0.05,
                "equal radii"
            );
        }
        // Within 12 degrees of upright snaps to exactly upright.
        assert!(
            (reg[0].0 - cx).abs() < 0.05 && reg[0].1 < cy,
            "{n}-gon points up: {:?}",
            reg[0]
        );
    }
}

#[test]
fn lopsided_polygons_are_left_alone() {
    // Four vertices on one side and one far away: not a regular pentagon.
    let uneven = [
        (0.0, 0.0),
        (10.0, 0.0),
        (20.0, 0.0),
        (30.0, 2.0),
        (15.0, 40.0),
    ];
    assert!(regularize_polygon(&uneven).is_none());
    assert!(
        regularize_polygon(&polygon(4, 20.0, 0.0, 0.0)).is_none(),
        "only 5 to 8 sided"
    );
    assert!(
        regularize_polygon(&polygon(5, 0.2, 0.0, 0.0)).is_none(),
        "tiny shapes are left alone"
    );
}

#[test]
fn clean_arcs_are_recognised_with_their_sweep_and_straight_or_circular_strokes_are_not() {
    let arc: Vec<(f32, f32)> = (0..30)
        .map(|i| {
            let t = (200.0 + 120.0 * i as f32 / 29.0).to_radians();
            (30.0 + 25.0 * t.cos(), 40.0 + 25.0 * t.sin())
        })
        .collect();
    let [a, m, c] = recognize_arc(&arc).expect("a 120 degree arc");
    assert!(
        (a.0 - arc[0].0).hypot(a.1 - arc[0].1) < 0.3
            && (c.0 - arc[29].0).hypot(c.1 - arc[29].1) < 0.3
    );
    // The middle point lies on the circle halfway round.
    let mid_t = (260.0_f32).to_radians();
    assert!((m.0 - (30.0 + 25.0 * mid_t.cos())).hypot(m.1 - (40.0 + 25.0 * mid_t.sin())) < 0.5);
    // A near-straight stroke has too small a sweep; a full circle too large.
    let straight: Vec<(f32, f32)> = (0..20)
        .map(|i| (i as f32 * 2.0, (i as f32 * 0.01)))
        .collect();
    assert!(recognize_arc(&straight).is_none());
    let full: Vec<(f32, f32)> = (0..40)
        .map(|i| {
            let t = (i as f32 * 9.0).to_radians();
            (30.0 + 20.0 * t.cos(), 30.0 + 20.0 * t.sin())
        })
        .collect();
    assert!(recognize_arc(&full).is_none());
    // A wobbly stroke is not an arc.
    let wobble: Vec<(f32, f32)> = (0..30)
        .map(|i| (i as f32 * 2.0, if i % 2 == 0 { 0.0 } else { 6.0 }))
        .collect();
    assert!(recognize_arc(&wobble).is_none());
}

#[test]
fn a_stroke_is_fitted_with_the_right_number_of_sides_whatever_corner_detection_says() {
    let trace = |poly: &[(f32, f32)], wobble: f32| -> Vec<(f32, f32)> {
        let mut out = Vec::new();
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            for k in 0..16 {
                let t = k as f32 / 16.0;
                let w = wobble * ((i * 16 + k) as f32 * 1.9).sin();
                out.push((a.0 + (b.0 - a.0) * t + w, a.1 + (b.1 - a.1) * t - w));
            }
        }
        out.push(poly[0]);
        out
    };
    for n in [5usize, 6, 7, 8] {
        let ideal: Vec<(f32, f32)> = (0..n)
            .map(|i| {
                let a = (-80.0 + 360.0 * i as f32 / n as f32).to_radians();
                (60.0 + 25.0 * a.cos(), 60.0 + 25.0 * a.sin())
            })
            .collect();
        let fit =
            fit_regular_polygon(&trace(&ideal, 0.4)).unwrap_or_else(|| panic!("{n}-gon accepted"));
        assert_eq!(fit.len(), n, "{n} sides");
        let (cx, cy) = (
            fit.iter().map(|p| p.0).sum::<f32>() / n as f32,
            fit.iter().map(|p| p.1).sum::<f32>() / n as f32,
        );
        assert!(
            (cx - 60.0).abs() < 1.5 && (cy - 60.0).abs() < 1.5,
            "centred where drawn: {cx},{cy}"
        );
    }
    // Circles, squares and triangles are not 5-8-gons.
    let circle: Vec<(f32, f32)> = (0..=60)
        .map(|i| {
            let t = (i as f32 * 6.0).to_radians();
            (60.0 + 25.0 * t.cos(), 60.0 + 25.0 * t.sin())
        })
        .collect();
    assert!(fit_regular_polygon(&circle).is_none());
    assert!(
        fit_regular_polygon(&trace(
            &[(10.0, 10.0), (70.0, 10.0), (70.0, 60.0), (10.0, 60.0)],
            0.3
        ))
        .is_none()
    );
    assert!(fit_regular_polygon(&trace(&[(40.0, 10.0), (75.0, 60.0), (5.0, 60.0)], 0.3)).is_none());
    assert!(fit_regular_polygon(&[(0.0, 0.0), (1.0, 1.0)]).is_none());
}

#[test]
fn circle_fit_recovers_centre_and_radius() {
    let pts: Vec<(f32, f32)> = (0..24)
        .map(|i| {
            let t = (i as f32 * 15.0).to_radians();
            (12.0 + 7.0 * t.cos(), -3.0 + 7.0 * t.sin())
        })
        .collect();
    let ((cx, cy), r, rms) = fit_circle(&pts).unwrap();
    assert!(
        (cx - 12.0).abs() < 1e-2 && (cy + 3.0).abs() < 1e-2 && (r - 7.0).abs() < 1e-2 && rms < 1e-2
    );
    assert!(fit_circle(&[(0.0, 0.0), (1.0, 1.0)]).is_none());
}
