//! Portable cubic/quadratic Bezier vector paths, analytical GPU triangle
//! tessellation, stroke expansion, constructive Booleans, and SVG `d` codec.

#![forbid(unsafe_code)]

pub mod boolean;
pub mod path;
pub mod stroke;
pub mod svg;
pub mod tess;

pub use boolean::{BoolOp, boolean_op};
pub use path::{
    ATTR_NAME, Anchor, FillRule, HandleMode, PROP_KEY, STROKE_PROP_KEY, Subpath, VectorError,
    VectorPath,
};
pub use stroke::{Arrowhead, LineCap, LineJoin, StrokeStyle, outline_stroke, tessellate_stroke};
pub use svg::{parse_svg_d, to_svg_d, to_svg_markup};
pub use tess::{DEFAULT_TOLERANCE, Mesh, Vertex, flatten_subpath, tessellate_fill};

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use proptest::prelude::*;

    use super::*;

    fn approx_eq(a: f32, b: f32, eps: f32) {
        assert!(
            (a - b).abs() <= eps,
            "expected {a} ~= {b} within {eps} (diff = {})",
            (a - b).abs()
        );
    }

    #[test]
    fn constants_match_spec() {
        assert_eq!(PROP_KEY, "prop:path");
        assert_eq!(ATTR_NAME, "data-path");
        assert_eq!(STROKE_PROP_KEY, "prop:stroke-style");
    }

    #[test]
    fn builtin_shapes_have_valid_bounds_and_tessellation() {
        let rect = VectorPath::rect(100.0, 60.0, 0.0);
        let b = rect.bounds().unwrap();
        approx_eq(b[0], 0.0, 1e-3);
        approx_eq(b[1], 0.0, 1e-3);
        approx_eq(b[2], 100.0, 1e-3);
        approx_eq(b[3], 60.0, 1e-3);
        approx_eq(tessellate_fill(&rect, 0.25).area(), 6000.0, 1.0);

        let rrect = VectorPath::rect(100.0, 60.0, 12.0);
        let expected_rrect_area = 6000.0 - (4.0 - PI) * 144.0;
        approx_eq(
            tessellate_fill(&rrect, 0.1).area(),
            expected_rrect_area,
            3.0,
        );

        let ellipse = VectorPath::ellipse(80.0, 50.0);
        let eb = ellipse.bounds().unwrap();
        approx_eq(eb[0], 0.0, 1e-2);
        approx_eq(eb[1], 0.0, 1e-2);
        approx_eq(eb[2], 80.0, 1e-2);
        approx_eq(eb[3], 50.0, 1e-2);
        approx_eq(tessellate_fill(&ellipse, 0.1).area(), PI * 40.0 * 25.0, 5.0);

        let hex = VectorPath::polygon(6, 100.0, 100.0);
        let expected_hex = 1.5 * 3.0_f32.sqrt() * 50.0 * 50.0;
        approx_eq(tessellate_fill(&hex, 0.25).area(), expected_hex, 2.0);

        let star = VectorPath::star(5, 100.0, 100.0, 0.4);
        assert!(tessellate_fill(&star, 0.25).area() > 1500.0);

        let heart = VectorPath::heart(100.0, 100.0);
        let hb = heart.bounds().unwrap();
        assert!(hb[0] >= -1.0 && hb[1] >= -1.0 && hb[2] <= 102.0 && hb[3] <= 102.0);
        assert!(tessellate_fill(&heart, 0.25).area() > 3000.0);

        let wave = VectorPath::wave(120.0, 40.0);
        assert!(!wave.subpaths[0].closed);
        let wb = wave.bounds().unwrap();
        approx_eq(wb[0], 0.0, 1e-2);
        approx_eq(wb[2], 120.0, 1e-2);
        assert!(tessellate_stroke(&wave, &StrokeStyle::default(), 0.25).area() > 100.0);
    }

    #[test]
    fn editing_primitives_and_handle_modes() {
        let mut p = VectorPath::rect(40.0, 20.0, 0.0);
        p.translate(10.0, -5.0);
        let b = p.bounds().unwrap();
        approx_eq(b[0], 10.0, 1e-4);
        approx_eq(b[1], -5.0, 1e-4);

        p.scale(2.0, 3.0);
        let b2 = p.bounds().unwrap();
        approx_eq(b2[0], 20.0, 1e-4);
        approx_eq(b2[1], -15.0, 1e-4);
        approx_eq(b2[2], 80.0, 1e-4);
        approx_eq(b2[3], 60.0, 1e-4);

        assert!(p.move_anchor(0, 1, [120.0, -15.0]));
        assert!(!p.move_anchor(3, 0, [0.0, 0.0]));

        // Toggle smooth on corner -> Mirrored with symmetric handles
        assert!(p.toggle_smooth(0, 0));
        let a0 = p.subpaths[0].anchors[0];
        assert_eq!(a0.mode, HandleMode::Mirrored);
        let ho = a0.handle_out.unwrap();
        let hi = a0.handle_in.unwrap();
        approx_eq(hi[0], -ho[0], 1e-5);
        approx_eq(hi[1], -ho[1], 1e-5);

        // Moving handle in Mirrored mode mirrors opposite
        assert!(p.move_handle(0, 0, true, [12.0, -6.0]));
        assert_eq!(p.subpaths[0].anchors[0].handle_out, Some([12.0, -6.0]));
        assert_eq!(p.subpaths[0].anchors[0].handle_in, Some([-12.0, 6.0]));

        // Asymmetric mode preserves opposite handle length while aligning direction
        p.subpaths[0].anchors[0].mode = HandleMode::Asymmetric;
        p.subpaths[0].anchors[0].handle_in = Some([-20.0, 0.0]);
        assert!(p.move_handle(0, 0, true, [0.0, 10.0]));
        let hi_asym = p.subpaths[0].anchors[0].handle_in.unwrap();
        approx_eq(hi_asym[0], 0.0, 1e-4);
        approx_eq(hi_asym[1], -20.0, 1e-4);

        // Disconnected mode leaves opposite untouched
        p.subpaths[0].anchors[0].mode = HandleMode::Disconnected;
        assert!(p.move_handle(0, 0, true, [5.0, 5.0]));
        let hi_disc = p.subpaths[0].anchors[0].handle_in.unwrap();
        approx_eq(hi_disc[0], 0.0, 1e-4);
        approx_eq(hi_disc[1], -20.0, 1e-4);

        // Toggle back to sharp Corner clears handles
        assert!(p.toggle_smooth(0, 0));
        assert_eq!(p.subpaths[0].anchors[0].mode, HandleMode::Corner);
        assert_eq!(p.subpaths[0].anchors[0].handle_in, None);
        assert_eq!(p.subpaths[0].anchors[0].handle_out, None);

        // Insert & remove anchor
        assert!(p.insert_anchor(0, 2, Anchor::corner([50.0, 50.0])));
        assert_eq!(p.subpaths[0].anchors.len(), 5);
        assert!(p.remove_anchor(0, 2));
        assert_eq!(p.subpaths[0].anchors.len(), 4);
        assert!(!p.remove_anchor(0, 99));
    }

    #[test]
    fn json_encode_decode_round_trip() {
        let paths = [
            VectorPath::rect(100.0, 50.0, 8.0),
            VectorPath::ellipse(64.0, 64.0),
            VectorPath::star(5, 80.0, 80.0, 0.45),
            VectorPath::wave(120.0, 30.0),
            VectorPath::heart(90.0, 90.0),
        ];
        for path in paths {
            let encoded = path.encode();
            let decoded = VectorPath::decode(&encoded).expect("decode must succeed");
            assert_eq!(decoded, path);
        }
        assert!(VectorPath::decode("not json").is_err());

        let style = StrokeStyle {
            width: 3.5,
            cap: LineCap::Square,
            join: LineJoin::Miter,
            miter_limit: 6.0,
            dash: vec![8.0, 4.0],
            dash_offset: 2.0,
            start_arrow: Arrowhead::Circle,
            end_arrow: Arrowhead::Triangle,
        };
        let s_enc = style.encode();
        let s_dec = StrokeStyle::decode(&s_enc).expect("stroke decode must succeed");
        assert_eq!(s_dec, style);
        assert!(
            StrokeStyle::decode(r#"{"width":-5,"cap":"Round","join":"Round","miter_limit":4}"#)
                .is_err()
        );
    }

    #[test]
    fn svg_d_commands_and_round_trip() {
        // Test M/m, L/l, H/h, V/v, C/c, S/s, Q/q, T/t, Z/z and compact syntax
        // 100x100 square minus 50x50 bottom-right corner triangle = 8750
        let d = "M0 0H100V50L50 100h-50v-50Z";
        let p = parse_svg_d(d).expect("valid polygon path");
        assert_eq!(p.subpaths.len(), 1);
        assert!(p.subpaths[0].closed);
        approx_eq(tessellate_fill(&p, 0.25).area(), 8750.0, 1.0);

        // Quadratic Q + smooth T degree elevation accuracy
        let qd = "M0 0Q50 100 100 0T200 0";
        let qp = parse_svg_d(qd).expect("valid quad path");
        assert_eq!(qp.subpaths[0].anchors.len(), 3);
        let a0 = &qp.subpaths[0].anchors[0];
        let a1 = &qp.subpaths[0].anchors[1];
        // At t=0.5, quadratic (0,0)-(50,100)-(100,0) evaluates to (50, 50)
        let mid = crate::path::eval_cubic(
            a0.pos,
            a0.abs_handle_out().unwrap(),
            a1.abs_handle_in().unwrap(),
            a1.pos,
            0.5,
        );
        approx_eq(mid[0], 50.0, 1e-4);
        approx_eq(mid[1], 50.0, 1e-4);

        // Cubic C + smooth S reflection + compact negative sign without space
        let cd = "M10-20C20 0 40 0 50-20S80-40 90-20";
        let cp = parse_svg_d(cd).expect("valid cubic path");
        assert_eq!(cp.subpaths[0].anchors.len(), 3);
        assert_eq!(cp.subpaths[0].anchors[0].pos, [10.0, -20.0]);
        assert_eq!(cp.subpaths[0].anchors[1].mode, HandleMode::Mirrored);

        // Round-trip all built-in shapes through SVG d
        for shape in [
            VectorPath::rect(80.0, 40.0, 0.0),
            VectorPath::rect(80.0, 40.0, 10.0),
            VectorPath::ellipse(60.0, 40.0),
            VectorPath::polygon(5, 80.0, 80.0),
            VectorPath::star(5, 80.0, 80.0, 0.4),
            VectorPath::wave(100.0, 30.0),
            VectorPath::heart(100.0, 100.0),
        ] {
            let s = to_svg_d(&shape);
            let parsed = parse_svg_d(&s).expect("round-trip parse must succeed");
            assert_eq!(parsed.subpaths.len(), shape.subpaths.len());
            assert_eq!(parsed.subpaths[0].closed, shape.subpaths[0].closed);
            assert_eq!(
                parsed.subpaths[0].anchors.len(),
                shape.subpaths[0].anchors.len()
            );
            for (a, b) in parsed.subpaths[0]
                .anchors
                .iter()
                .zip(shape.subpaths[0].anchors.iter())
            {
                approx_eq(a.pos[0], b.pos[0], 1e-3);
                approx_eq(a.pos[1], b.pos[1], 1e-3);
            }
        }

        // Markup emitter
        let markup = to_svg_markup(
            &VectorPath::rect(20.0, 10.0, 0.0),
            "#ff0000",
            Some(("#000000", 2.0)),
        );
        assert!(markup.starts_with("<svg "));
        assert!(markup.contains(r##"fill="#ff0000""##));
        assert!(markup.contains(r##"stroke="#000000""##));
        assert!(markup.ends_with("</svg>"));

        // Malformed inputs return Err and never panic
        for bad in [
            "L10 20",
            "M10",
            "M0 0 X 10 20",
            "M0 0 C 1 2 3",
            "M0 0 L 1e 2",
            "M0 0 Z 10 20",
            "Z",
        ] {
            assert!(parse_svg_d(bad).is_err(), "expected error for '{bad}'");
        }
    }

    #[test]
    fn tessellate_concave_holes_corner_radius_and_degenerate() {
        // Concave L-shape: 100x100 minus 60x60 = 6400
        let l_shape = VectorPath {
            subpaths: vec![Subpath::new(
                vec![
                    Anchor::corner([0.0, 0.0]),
                    Anchor::corner([100.0, 0.0]),
                    Anchor::corner([100.0, 40.0]),
                    Anchor::corner([40.0, 40.0]),
                    Anchor::corner([40.0, 100.0]),
                    Anchor::corner([0.0, 100.0]),
                ],
                true,
            )],
            fill_rule: FillRule::NonZero,
        };
        let mesh = tessellate_fill(&l_shape, 0.25);
        approx_eq(mesh.area(), 6400.0, 1.0);
        for v in &mesh.vertices {
            assert!((0.0..=1.0).contains(&v.uv[0]));
            assert!((0.0..=1.0).contains(&v.uv[1]));
        }

        // Reversed winding gives exact same area
        let mut l_rev = l_shape.clone();
        l_rev.subpaths[0].anchors.reverse();
        approx_eq(tessellate_fill(&l_rev, 0.25).area(), 6400.0, 1.0);

        // Square with two side-by-side holes (EvenOdd): 10000 - 400 - 400 = 9200
        let outer = Subpath::new(
            vec![
                Anchor::corner([0.0, 0.0]),
                Anchor::corner([100.0, 0.0]),
                Anchor::corner([100.0, 100.0]),
                Anchor::corner([0.0, 100.0]),
            ],
            true,
        );
        let hole1 = Subpath::new(
            vec![
                Anchor::corner([15.0, 40.0]),
                Anchor::corner([35.0, 40.0]),
                Anchor::corner([35.0, 60.0]),
                Anchor::corner([15.0, 60.0]),
            ],
            true,
        );
        let hole2 = Subpath::new(
            vec![
                Anchor::corner([65.0, 40.0]),
                Anchor::corner([85.0, 40.0]),
                Anchor::corner([85.0, 60.0]),
                Anchor::corner([65.0, 60.0]),
            ],
            true,
        );
        let multi_hole = VectorPath {
            subpaths: vec![outer, hole1, hole2],
            fill_rule: FillRule::EvenOdd,
        };
        approx_eq(tessellate_fill(&multi_hole, 0.25).area(), 9200.0, 1.5);

        // Per-vertex corner_radius on sharp rectangle
        let rounded_verts = VectorPath {
            subpaths: vec![Subpath::new(
                vec![
                    Anchor::rounded([0.0, 0.0], 10.0),
                    Anchor::rounded([100.0, 0.0], 10.0),
                    Anchor::rounded([100.0, 100.0], 10.0),
                    Anchor::rounded([0.0, 100.0], 10.0),
                ],
                true,
            )],
            fill_rule: FillRule::NonZero,
        };
        let expected_rounded = 10000.0 - (4.0 - PI) * 100.0;
        approx_eq(
            tessellate_fill(&rounded_verts, 0.1).area(),
            expected_rounded,
            3.0,
        );

        // Degenerate paths never panic
        assert!(tessellate_fill(&VectorPath::new(), 0.5).indices.is_empty());
        let collinear = VectorPath {
            subpaths: vec![Subpath::new(
                vec![
                    Anchor::corner([0.0, 0.0]),
                    Anchor::corner([50.0, 0.0]),
                    Anchor::corner([100.0, 0.0]),
                ],
                true,
            )],
            fill_rule: FillRule::NonZero,
        };
        assert!(tessellate_fill(&collinear, 0.5).indices.is_empty());
    }

    #[test]
    fn stroke_caps_joins_dashes_arrowheads_and_outline() {
        let line = VectorPath {
            subpaths: vec![Subpath::new(
                vec![Anchor::corner([0.0, 0.0]), Anchor::corner([100.0, 0.0])],
                false,
            )],
            fill_rule: FillRule::NonZero,
        };

        let butt = StrokeStyle {
            width: 10.0,
            cap: LineCap::Butt,
            ..StrokeStyle::default()
        };
        approx_eq(tessellate_stroke(&line, &butt, 0.2).area(), 1000.0, 1.0);
        let butt_outline = outline_stroke(&line, &butt, 0.2);
        approx_eq(tessellate_fill(&butt_outline, 0.2).area(), 1000.0, 1.0);

        let square = StrokeStyle {
            width: 10.0,
            cap: LineCap::Square,
            ..StrokeStyle::default()
        };
        approx_eq(tessellate_stroke(&line, &square, 0.2).area(), 1100.0, 1.0);

        let round = StrokeStyle {
            width: 10.0,
            cap: LineCap::Round,
            ..StrokeStyle::default()
        };
        let expected_round = 1000.0 + PI * 25.0;
        approx_eq(
            tessellate_stroke(&line, &round, 0.1).area(),
            expected_round,
            4.0,
        );
        let round_outline = outline_stroke(&line, &round, 0.1);
        approx_eq(
            tessellate_fill(&round_outline, 0.1).area(),
            expected_round,
            4.0,
        );

        // Dashed stroke: 10 on, 10 off over length 100 -> 5 dashes * 10 * 10 = 500
        let dashed = StrokeStyle {
            width: 10.0,
            cap: LineCap::Butt,
            dash: vec![10.0, 10.0],
            dash_offset: 0.0,
            ..StrokeStyle::default()
        };
        approx_eq(tessellate_stroke(&line, &dashed, 0.2).area(), 500.0, 1.0);
        let dashed_outline = outline_stroke(&line, &dashed, 0.2);
        assert_eq!(dashed_outline.subpaths.len(), 5);

        // Arrowheads add geometry cleanly for every arrowhead kind
        let base_area = tessellate_stroke(&line, &butt, 0.2).area();
        for arrow in [
            Arrowhead::Triangle,
            Arrowhead::Open,
            Arrowhead::Circle,
            Arrowhead::Diamond,
        ] {
            let styled = StrokeStyle {
                width: 4.0,
                cap: LineCap::Butt,
                start_arrow: arrow,
                end_arrow: arrow,
                ..StrokeStyle::default()
            };
            let m = tessellate_stroke(&line, &styled, 0.2);
            let o = outline_stroke(&line, &styled, 0.2);
            assert!(m.area() > 400.0, "arrow {arrow:?} should add area");
            assert!(
                tessellate_fill(&o, 0.2).area() > 400.0,
                "outline arrow {arrow:?} should add area"
            );
            assert!(base_area > 0.0);
        }

        // Closed square outline stroke creates outer + inner ring matching stroke area
        let sq = VectorPath::rect(100.0, 100.0, 0.0);
        let miter = StrokeStyle {
            width: 10.0,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            ..StrokeStyle::default()
        };
        let sq_outline = outline_stroke(&sq, &miter, 0.2);
        assert_eq!(sq_outline.subpaths.len(), 2);
        // Outer 110x110 = 12100, inner 90x90 = 8100 -> ring = 4000
        approx_eq(tessellate_fill(&sq_outline, 0.2).area(), 4000.0, 2.0);
    }

    #[test]
    fn boolean_ops_exact_areas_and_identities() {
        // 1. Overlapping squares: [0..100]^2 and [50..150]^2
        // Area A = 10000, B = 10000, Intersect = 2500, Union = 17500, Subtract = 7500, Exclude = 15000
        let a = VectorPath::rect(100.0, 100.0, 0.0);
        let mut b = VectorPath::rect(100.0, 100.0, 0.0);
        b.translate(50.0, 50.0);

        let u = boolean_op(&a, &b, BoolOp::Union, 0.25);
        let i = boolean_op(&a, &b, BoolOp::Intersect, 0.25);
        let s = boolean_op(&a, &b, BoolOp::Subtract, 0.25);
        let x = boolean_op(&a, &b, BoolOp::Exclude, 0.25);

        approx_eq(tessellate_fill(&u, 0.25).area(), 17500.0, 2.0);
        approx_eq(tessellate_fill(&i, 0.25).area(), 2500.0, 2.0);
        approx_eq(tessellate_fill(&s, 0.25).area(), 7500.0, 2.0);
        approx_eq(tessellate_fill(&x, 0.25).area(), 15000.0, 2.0);

        // 2. Overlapping circles: verify algebraic area identities
        let c1 = VectorPath::ellipse(100.0, 100.0);
        let mut c2 = VectorPath::ellipse(100.0, 100.0);
        c2.translate(40.0, 0.0);
        let area_c1 = tessellate_fill(&c1, 0.2).area();
        let area_c2 = tessellate_fill(&c2, 0.2).area();
        let cu = tessellate_fill(&boolean_op(&c1, &c2, BoolOp::Union, 0.2), 0.2).area();
        let ci = tessellate_fill(&boolean_op(&c1, &c2, BoolOp::Intersect, 0.2), 0.2).area();
        let cs = tessellate_fill(&boolean_op(&c1, &c2, BoolOp::Subtract, 0.2), 0.2).area();
        let cx = tessellate_fill(&boolean_op(&c1, &c2, BoolOp::Exclude, 0.2), 0.2).area();

        approx_eq(cu, area_c1 + area_c2 - ci, 15.0);
        approx_eq(cs, area_c1 - ci, 15.0);
        approx_eq(cx, cu - ci, 15.0);

        // 3. Disjoint squares
        let mut d2 = VectorPath::rect(40.0, 40.0, 0.0);
        d2.translate(200.0, 0.0);
        approx_eq(
            tessellate_fill(&boolean_op(&a, &d2, BoolOp::Union, 0.25), 0.25).area(),
            11600.0,
            2.0,
        );
        approx_eq(
            tessellate_fill(&boolean_op(&a, &d2, BoolOp::Intersect, 0.25), 0.25).area(),
            0.0,
            1e-3,
        );
        approx_eq(
            tessellate_fill(&boolean_op(&a, &d2, BoolOp::Subtract, 0.25), 0.25).area(),
            10000.0,
            2.0,
        );
        approx_eq(
            tessellate_fill(&boolean_op(&a, &d2, BoolOp::Exclude, 0.25), 0.25).area(),
            11600.0,
            2.0,
        );

        // 4. Concentric ring subtraction: 100x100 minus centered 40x40 = 8400
        let mut inner = VectorPath::rect(40.0, 40.0, 0.0);
        inner.translate(30.0, 30.0);
        let ring = boolean_op(&a, &inner, BoolOp::Subtract, 0.25);
        assert_eq!(ring.subpaths.len(), 2);
        approx_eq(tessellate_fill(&ring, 0.25).area(), 8400.0, 2.0);
        // Also works identically under EvenOdd
        let mut ring_eo = ring.clone();
        ring_eo.fill_rule = FillRule::EvenOdd;
        approx_eq(tessellate_fill(&ring_eo, 0.25).area(), 8400.0, 2.0);

        // 5. Identical shapes
        approx_eq(
            tessellate_fill(&boolean_op(&a, &a, BoolOp::Subtract, 0.25), 0.25).area(),
            0.0,
            1e-3,
        );
        approx_eq(
            tessellate_fill(&boolean_op(&a, &a, BoolOp::Exclude, 0.25), 0.25).area(),
            0.0,
            1e-3,
        );
        approx_eq(
            tessellate_fill(&boolean_op(&a, &a, BoolOp::Union, 0.25), 0.25).area(),
            10000.0,
            2.0,
        );
        // 6. Overlapping rects sharing a collinear edge and pinch corner
        let mut r1 = VectorPath::rect(56.0, 16.0, 0.0);
        r1.translate(0.0, 8.0);
        let r2 = VectorPath::rect(10.0, 10.0, 0.0);
        approx_eq(
            tessellate_fill(&boolean_op(&r1, &r2, BoolOp::Exclude, 0.25), 0.25).area(),
            956.0,
            1.5,
        );
    }

    proptest! {
        #[test]
        fn prop_parse_svg_d_never_panics(input in ".*") {
            let _ = parse_svg_d(&input);
        }

        #[test]
        fn prop_json_and_svg_round_trip(
            pts in prop::collection::vec((-200i16..200i16, -200i16..200i16), 2..8),
            closed in any::<bool>(),
        ) {
            let anchors: Vec<Anchor> = pts
                .iter()
                .map(|&(x, y)| Anchor::corner([f32::from(x), f32::from(y)]))
                .collect();
            let path = VectorPath {
                subpaths: vec![Subpath::new(anchors, closed)],
                fill_rule: FillRule::NonZero,
            };

            let json = path.encode();
            let from_json = VectorPath::decode(&json).expect("json round-trip");
            prop_assert_eq!(&from_json, &path);

            let d = to_svg_d(&path);
            let from_svg = parse_svg_d(&d).expect("svg round-trip");
            prop_assert_eq!(from_svg.subpaths.len(), 1);
            prop_assert_eq!(from_svg.subpaths[0].closed, closed);
        }

        #[test]
        fn prop_boolean_rect_area_identities(
            ax in -50i16..50i16,
            ay in -50i16..50i16,
            aw in 10i16..80i16,
            ah in 10i16..80i16,
            bx in -50i16..50i16,
            by in -50i16..50i16,
            bw in 10i16..80i16,
            bh in 10i16..80i16,
        ) {
            let mut a = VectorPath::rect(f32::from(aw), f32::from(ah), 0.0);
            a.translate(f32::from(ax), f32::from(ay));
            let mut b = VectorPath::rect(f32::from(bw), f32::from(bh), 0.0);
            b.translate(f32::from(bx), f32::from(by));

            let area_a = f32::from(aw) * f32::from(ah);
            let area_b = f32::from(bw) * f32::from(bh);
            let ix0 = ax.max(bx);
            let iy0 = ay.max(by);
            let ix1 = (ax + aw).min(bx + bw);
            let iy1 = (ay + ah).min(by + bh);
            let expected_i = f32::from((ix1 - ix0).max(0)) * f32::from((iy1 - iy0).max(0));

            let u = tessellate_fill(&boolean_op(&a, &b, BoolOp::Union, 0.25), 0.25).area();
            let i = tessellate_fill(&boolean_op(&a, &b, BoolOp::Intersect, 0.25), 0.25).area();
            let s = tessellate_fill(&boolean_op(&a, &b, BoolOp::Subtract, 0.25), 0.25).area();
            let x = tessellate_fill(&boolean_op(&a, &b, BoolOp::Exclude, 0.25), 0.25).area();

            prop_assert!((i - expected_i).abs() <= 1.5, "i={i} expected={expected_i}");
            prop_assert!((u - (area_a + area_b - expected_i)).abs() <= 2.0, "u={u}");
            prop_assert!((s - (area_a - expected_i)).abs() <= 2.0, "s={s}");
            prop_assert!((x - (area_a + area_b - 2.0 * expected_i)).abs() <= 2.5, "x={x}");
        }
    }
}
