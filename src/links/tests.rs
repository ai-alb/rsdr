use super::*;
use crate::doc::{LineShape, Style};

fn made(id: u64, shape: Shape, from: (f64, f64), to: (f64, f64)) -> Element {
    let style = Style { width: 4.0, ..Style::default() };
    Element { id, shape, from: from.into(), to: to.into(), mid: Vec::new(), angle: 0.0, style, seed: id, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() }
}

fn near(a: Point, b: (f64, f64)) -> bool {
    a.distance(b.into()) < 0.01
}

fn list(shape: Shape) -> Vec<Arc<Element>> {
    [made(1, shape, (0.0, 0.0), (100.0, 100.0)), made(2, shape, (300.0, 0.0), (400.0, 100.0)), made(3, Shape::Arrow, (110.0, 50.0), (290.0, 50.0))].map(Arc::new).into()
}

#[test]
fn ends_stop_outside_the_outline_and_follow() {
    for shape in [Shape::Rectangle, Shape::Ellipse, Shape::Diamond] {
        let mut d = list(shape);
        let mut line = Element::clone(&d[2]);
        line.bind = [1, 2].map(|id| Some(Bind { id, fx: 0.0, fy: 0.0, inside: false, fixed: false }));
        d[2] = Arc::new(line);
        assert!(update(&mut d));
        // 5 of space and 2 of line width
        assert!(near(d[2].from, (107.0, 50.0)) && near(d[2].to, (293.0, 50.0)), "{shape:?} {:?} {:?}", d[2].from, d[2].to);
        assert!(!update(&mut d), "settled");
        d[1] = Arc::new(made(2, shape, (0.0, 300.0), (100.0, 400.0)));
        assert!(update(&mut d));
        assert!(near(d[2].from, (50.0, 107.0)) && near(d[2].to, (50.0, 293.0)), "{shape:?} {:?}", d[2]);
    }
}

#[test]
fn a_side_middle_snaps_and_turns_with_its_shape() {
    let shape = made(1, Shape::Rectangle, (0.0, 0.0), (100.0, 40.0));
    let from = Point::new(500.0, 20.0);
    let bind = bind_at(&shape, Point::new(110.0, 24.0), from, 1.0);
    assert_eq!((bind.fx, bind.fy, bind.inside), (1.0, 0.0, false));
    let mut turned = shape.clone();
    turned.angle = std::f64::consts::FRAC_PI_2;
    assert!(near(end(&turned, bind, Point::new(50.0, 500.0), 8.0), (50.0, 78.0)));
    let big = made(1, Shape::Rectangle, (0.0, 0.0), (100.0, 100.0));
    let held = bind_at(&big, Point::new(20.0, 30.0), from, 1.0);
    assert_eq!((held.fx, held.fy, held.inside), (-0.6, -0.4, true));
    assert!(near(end(&big, held, from, 8.0), (20.0, 30.0)));
}

#[test]
fn an_end_outside_aims_at_a_diagonal() {
    let shape = made(1, Shape::Ellipse, (0.0, 0.0), (200.0, 200.0));
    // level with a line 40 above the middle: the upright centre line is met
    let bind = bind_at(&shape, Point::new(195.0, 60.0), Point::new(500.0, 60.0), 1.0);
    assert!(!bind.inside && bind.fx.abs() < 1e-9 && (bind.fy + 0.4).abs() < 1e-9, "{bind:?}");
}

#[test]
fn both_ends_slide_round_as_a_box_circles_a_text() {
    let text = made(2, Shape::Text, (0.0, 0.0), (60.0, 20.0));
    let mut line = made(3, Shape::Arrow, (0.0, 0.0), (1.0, 1.0));
    line.bind = [Some(Bind { id: 1, fx: 1.0, fy: 0.0, inside: false, fixed: false }), Some(Bind { id: 2, fx: 0.0, fy: 0.0, inside: false, fixed: false })];
    // the box on the right of, left of, below and above the text
    for (x, y) in [(200.0, -30.0), (-200.0, -30.0), (-10.0, 150.0), (-10.0, -250.0)] {
        let shape = made(1, Shape::Rectangle, (x, y), (x + 80.0, y + 80.0));
        let mut d: Vec<Arc<Element>> = [shape, text.clone(), line.clone()].map(Arc::new).into();
        update(&mut d);
        let (from, to) = (d[2].from, d[2].to);
        assert!(!inside(&d[0], from) && !inside(&d[1], to), "{x} {y}: {from:?} {to:?}");
        // each end is on the side that faces the other element
        assert!(from.distance(d[1].rect().center()) < d[0].rect().center().distance(d[1].rect().center()), "{x} {y}: {from:?}");
        assert!(to.distance(d[0].rect().center()) < d[1].rect().center().distance(d[0].rect().center()), "{x} {y}: {to:?}");
    }
}

#[test]
fn a_text_takes_ends_but_its_box_goes_first() {
    let text = made(2, Shape::Text, (20.0, 40.0), (80.0, 60.0));
    let alone = [Arc::new(text.clone())];
    assert_eq!(target(&alone, Point::new(90.0, 50.0), 1.0, false).map(|e| e.id), Some(2));
    let boxed = [made(1, Shape::Rectangle, (0.0, 0.0), (100.0, 100.0)), text.clone()].map(Arc::new);
    assert_eq!(target(&boxed, Point::new(50.0, 50.0), 1.0, false).map(|e| e.id), Some(1));
    let beside = [made(1, Shape::Rectangle, (90.0, 0.0), (190.0, 100.0)), text].map(Arc::new);
    assert_eq!(target(&beside, Point::new(78.0, 50.0), 1.0, false).map(|e| e.id), Some(2));
}

#[test]
fn ends_dropped_on_an_edge_or_a_text_slide() {
    let shape = |x: f64, y: f64| made(1, Shape::Rectangle, (x, y), (x + 100.0, y + 100.0));
    let text = made(2, Shape::Text, (200.0, 40.0), (300.0, 64.0));
    // start dropped on the right edge of the box, end on the letters
    let mut line = made(3, Shape::Arrow, (100.0, 50.0), (205.0, 55.0));
    let start = bind_at(&shape(0.0, 0.0), line.from, line.to, 1.0);
    let finish = bind_at(&text, line.to, line.from, 1.0);
    assert!(start.inside && finish.inside);
    line.bind = [Some(start), Some(finish)];
    // the box moved to the other side of the text
    let mut d: Vec<Arc<Element>> = [shape(400.0, 0.0), text, line].map(Arc::new).into();
    update(&mut d);
    let (from, to) = (d[2].from, d[2].to);
    assert!(from.x < 400.0 && to.x > 300.0, "{from:?} {to:?}");
}

#[test]
fn a_line_drawn_out_of_a_shape_starts_at_its_outline() {
    let mut d = list(Shape::Rectangle);
    d[2] = Arc::new(made(3, Shape::Arrow, (50.0, 50.0), (200.0, 50.0)));
    attach(&mut d, 3, [true, true], 1.0, false, false);
    assert!(!d[2].bind[0].is_some_and(|b| b.inside));
    assert!(near(d[2].from, (107.0, 50.0)) && near(d[2].to, (200.0, 50.0)), "{:?}", d[2]);
}

#[test]
fn gone_shapes_let_go_and_one_shape_is_not_both_ends() {
    let mut d = list(Shape::Rectangle);
    attach(&mut d, 3, [true, true], 1.0, false, false);
    d.remove(0);
    assert!(update(&mut d));
    assert!(d[1].bind[0].is_none() && d[1].bind[1].is_some());
    let mut d = list(Shape::Rectangle);
    d[2] = Arc::new(made(3, Shape::Arrow, (20.0, 20.0), (80.0, 80.0)));
    attach(&mut d, 3, [true, true], 1.0, false, false);
    assert_eq!(d[2].bind, [None; 2]);
}

#[test]
fn copies_stay_linked_among_themselves() {
    let mut d = list(Shape::Rectangle);
    attach(&mut d, 3, [true, true], 1.0, false, false);
    let mut copies: Vec<Element> = [&d[1], &d[2]].map(|e| Element::clone(e)).into();
    let mut next = 10;
    renumber(&mut copies, &mut next);
    assert_eq!((copies[0].id, copies[1].id, next), (10, 11, 12));
    assert_eq!(copies[1].bind.map(|b| b.map(|b| b.id)), [None, Some(10)]);
}

fn elbow(id: u64, from: (f64, f64), to: (f64, f64)) -> Element {
    let mut line = made(id, Shape::Arrow, from, to);
    line.style.line = LineShape::Elbow;
    line
}

fn square(points: &[Point]) -> bool {
    points.windows(2).all(|w| (w[0].x - w[1].x).abs() < 0.02 || (w[0].y - w[1].y).abs() < 0.02)
}

#[test]
fn a_free_elbow_arrow_turns_at_right_angles() {
    let mut d = vec![Arc::new(elbow(1, (0.0, 0.0), (200.0, 100.0)))];
    assert!(update(&mut d));
    let points = d[0].points();
    assert!(points.len() > 2 && square(&points), "{points:?}");
    assert!(near(points[0], (0.0, 0.0)) && near(points[points.len() - 1], (200.0, 100.0)));
    assert!(!update(&mut d), "settled");
}

#[test]
fn an_elbow_arrow_joins_facing_sides_without_crossing() {
    let mut d: Vec<Arc<Element>> = [made(1, Shape::Rectangle, (0.0, 0.0), (100.0, 100.0)), made(2, Shape::Rectangle, (300.0, 200.0), (400.0, 300.0))].map(Arc::new).into();
    d.push(Arc::new(elbow(3, (50.0, 50.0), (350.0, 250.0))));
    attach(&mut d, 3, [true, true], 1.0, false, false);
    let points = d[2].points();
    assert!(square(&points), "{points:?}");
    assert!(near(points[0], (107.0, 50.0)) && near(points[points.len() - 1], (293.0, 250.0)), "{points:?}");
    assert!(!update(&mut d), "settled");
}

#[test]
fn elbow_routes_stay_square_wherever_the_shapes_are() {
    let mut seed = 7u64;
    let mut next = |limit: f64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((seed >> 33) as f64 / f64::from(u32::MAX >> 1)) * limit
    };
    let (mut blocked, mut crossed) = (0, 0);
    for round in 0..4000 {
        let kind = [Shape::Rectangle, Shape::Ellipse, Shape::Diamond][round % 3];
        let mut boxed = |id| {
            let at = (next(600.0), next(600.0));
            let mut e = made(id, kind, at, (at.0 + 20.0 + next(150.0), at.1 + 20.0 + next(150.0)));
            if round % 5 == 0 {
                e.angle = next(6.28);
            }
            e
        };
        let (a, b) = (boxed(1), boxed(2));
        let apart = !crate::geom::bounds(&a).inflate(50.0, 50.0).overlaps(crate::geom::bounds(&b));
        let (start, finish) = (a.turn() * a.rect().center(), b.turn() * b.rect().center());
        let mut d: Vec<Arc<Element>> = [a, b, elbow(3, (start.x, start.y), (finish.x, finish.y))].map(Arc::new).into();
        // any side, not only the one facing the other shape
        let mut line = Element::clone(&d[2]);
        let mut spot = |id| Some(Bind { id, fx: next(2.0) - 1.0, fy: next(2.0) - 1.0, inside: false, fixed: false });
        line.bind = [spot(1), spot(2)];
        d[2] = Arc::new(line);
        update(&mut d);
        let points = d[2].points();
        assert!(square(&points), "round {round}: {points:?}");
        assert!(points.len() < 12 && points.iter().all(|p| p.x.is_finite() && p.y.is_finite()), "round {round}: {points:?}");
        assert!(!update(&mut d), "round {round} did not settle");
        if apart {
            blocked += 1;
            let through = [&d[0], &d[1]].iter().any(|s| {
                let core = crate::geom::bounds(s).inflate(-1.0, -1.0);
                s.angle == 0.0 && s.shape == Shape::Rectangle && points.windows(2).any(|w| w[0].x.min(w[1].x) < core.x1 && w[0].x.max(w[1].x) > core.x0 && w[0].y.min(w[1].y) < core.y1 && w[0].y.max(w[1].y) > core.y0)
            });
            crossed += usize::from(through);
        }
    }
    assert_eq!(crossed, 0, "of {blocked}");
}

#[test]
fn pinned_elbow_arrows_stay_square_and_settle() {
    let mut seed = 11u64;
    let mut next = |limit: f64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((seed >> 33) as f64 / f64::from(u32::MAX >> 1)) * limit
    };
    for round in 0..4000 {
        let mut boxed = |id| {
            let at = (next(600.0), next(600.0));
            made(id, Shape::Rectangle, at, (at.0 + 20.0 + next(150.0), at.1 + 20.0 + next(150.0)))
        };
        let (a, b) = (boxed(1), boxed(2));
        let (start, finish) = (a.rect().center(), b.rect().center());
        let mut d: Vec<Arc<Element>> = [a, b, elbow(3, (start.x, start.y), (finish.x, finish.y))].map(Arc::new).into();
        attach(&mut d, 3, [true, true], 1.0, false, false);
        let points = d[2].points();
        let i = round % (points.len() - 1);
        let (p, q) = (points[i], points[i + 1]);
        let by = next(200.0) - 100.0;
        let across = if (p.y - q.y).abs() < (p.x - q.x).abs() { Vec2::new(0.0, by) } else { Vec2::new(by, 0.0) };
        let mut line = Element::clone(&d[2]);
        line.pins = vec![[p + across, q + across]];
        d[2] = Arc::new(line);
        update(&mut d);
        let points = d[2].points();
        assert!(square(&points), "round {round}: {points:?}");
        assert!(points.len() <= 8 && points.iter().all(|p| p.x.is_finite() && p.y.is_finite()), "round {round}: {points:?}");
        assert!(!update(&mut d), "round {round} did not settle: {points:?} then {:?}", d[2].points());
    }
}
