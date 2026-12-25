use super::*;
use crate::doc::{Fill, Style};
use vello_common::kurbo::Vec2;

fn drawing(boxes: &[(Shape, [f64; 4], f64)]) -> Document {
    let mut d = Document::default();
    for (i, &(shape, [x0, y0, x1, y1], angle)) in boxes.iter().enumerate() {
        let id = i as u64 + 1;
        let style = Style { fill: Fill::Solid, ..Style::default() };
        d.add(Element { id, shape, from: Point::new(x0, y0), to: Point::new(x1, y1), mid: Vec::new(), angle, style, seed: id, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() });
    }
    d
}

fn drag(s: &mut Selection, d: &mut Document, from: (f64, f64), to: (f64, f64), shift: bool) -> bool {
    s.press(d, from.into(), shift, 1.0);
    let changed = s.drag(d, to.into(), shift, 1.0);
    s.release();
    changed
}

fn near(a: Point, b: Point) -> bool {
    (a - b).hypot() < 1e-9
}

#[test]
fn click_move_and_marquee() {
    let mut d = drawing(&[(Shape::Rectangle, [0.0, 0.0, 100.0, 100.0], 0.0), (Shape::Ellipse, [300.0, 0.0, 400.0, 100.0], 0.0)]);
    let mut s = Selection::default();
    assert!(!drag(&mut s, &mut d, (50.0, 50.0), (51.0, 50.0), false));
    assert_eq!(s.len(), 1);
    assert!(drag(&mut s, &mut d, (50.0, 50.0), (60.0, 80.0), false));
    assert_eq!(d.elements[0].from, Point::new(10.0, 30.0));
    // a marquee takes only what is wholly inside
    drag(&mut s, &mut d, (-50.0, -50.0), (350.0, 200.0), false);
    assert_eq!(s.len(), 1);
    drag(&mut s, &mut d, (-50.0, -50.0), (450.0, 200.0), false);
    assert_eq!(s.len(), 2);
    // a click on one of several selects just that one
    drag(&mut s, &mut d, (60.0, 80.0), (60.0, 80.0), false);
    assert_eq!(s.len(), 1);
    drag(&mut s, &mut d, (-200.0, -200.0), (-200.0, -200.0), false);
    assert!(s.is_empty());
}

#[test]
fn a_corner_drag_keeps_the_opposite_corner() {
    for angle in [0.0, 0.7] {
        let mut d = drawing(&[(Shape::Rectangle, [0.0, 0.0, 100.0, 50.0], angle)]);
        let mut s = Selection::default();
        s.only(1);
        let anchor = d.elements[0].turn() * Point::new(0.0, 0.0);
        let (_, corner) = s.handles(&d, 1.0)[3];
        assert!(drag(&mut s, &mut d, corner.into(), (corner + Vec2::new(40.0, 30.0)).into(), false), "{angle}");
        let e = &d.elements[0];
        assert!(near(e.turn() * e.rect().origin(), anchor), "{angle}");
        assert_eq!(e.angle, angle);
    }
}

#[test]
fn turning_and_cancelling() {
    let mut d = drawing(&[(Shape::Rectangle, [0.0, 0.0, 100.0, 50.0], 0.0), (Shape::Line, [200.0, 0.0, 300.0, 50.0], 0.0)]);
    let mut s = Selection::default();
    s.all(&d);
    assert!(s.rotate(&mut d, PI));
    assert!(near(d.elements[0].rect().center(), Point::new(250.0, 25.0)));
    assert!(near(d.elements[1].from, Point::new(100.0, 50.0)));
    assert!(s.rotate(&mut d, PI));
    assert_eq!(d.elements[0].angle, 0.0);
    let before = d.elements.clone();
    s.press(&d, Point::new(50.0, 25.0), false, 1.0);
    assert!(s.drag(&mut d, Point::new(90.0, 90.0), false, 1.0));
    assert!(s.cancel(&mut d) && *before == *d.elements);
}

#[test]
fn a_line_has_end_handles_and_ovals_become_circles() {
    let mut d = drawing(&[(Shape::Line, [0.0, 0.0, 100.0, 0.0], 0.0), (Shape::Ellipse, [200.0, 0.0, 300.0, 50.0], 0.0)]);
    let mut s = Selection::default();
    s.only(1);
    assert!(s.frame(&d).is_none());
    assert!(drag(&mut s, &mut d, (100.0, 0.0), (100.0, 90.0), false));
    assert_eq!(d.elements[0].to, Point::new(100.0, 90.0));
    s.only(2);
    assert!(s.has_oval(&d) && s.make_circle(&mut d));
    assert_eq!(d.elements[1].rect(), Rect::new(212.5, -12.5, 287.5, 62.5));
    assert!(s.delete(&mut d) && d.elements.len() == 1 && s.is_empty());
}

#[test]
fn a_click_on_a_handle_changes_nothing() {
    let mut d = drawing(&[(Shape::Line, [0.0, 0.0, 100.0, 0.0], 0.0), (Shape::Rectangle, [0.0, 100.0, 100.0, 150.0], 0.7)]);
    let before = d.elements.clone();
    let mut s = Selection::default();
    for id in [1, 2] {
        s.only(id);
        for (_, p) in s.handles(&d, 1.0) {
            assert!(!drag(&mut s, &mut d, (p.x + 4.0, p.y), (p.x + 5.0, p.y), false));
        }
    }
    assert_eq!(*before, *d.elements);
}

#[test]
fn a_line_gains_bends_and_loses_them() {
    let mut d = drawing(&[(Shape::Line, [0.0, 0.0, 100.0, 0.0], 0.0)]);
    let mut s = Selection::default();
    s.only(1);
    // a click on the middle does nothing
    assert!(!drag(&mut s, &mut d, (50.0, 0.0), (51.0, 0.0), false));
    assert!(drag(&mut s, &mut d, (50.0, 0.0), (50.0, 40.0), false));
    assert_eq!(d.elements[0].points(), [Point::new(0.0, 0.0), Point::new(50.0, 40.0), Point::new(100.0, 0.0)]);
    assert!(geom::hit(&d.elements[0], Point::new(25.0, 20.0), 1.0));
    assert_eq!(geom::bounds(&d.elements[0]), Rect::new(0.0, 0.0, 100.0, 40.0));
    // the bend moves with the rest, and drags on its own
    assert!(s.nudge(&mut d, Vec2::new(0.0, 10.0)));
    assert_eq!(d.elements[0].mid, [Point::new(50.0, 50.0)]);
    assert!(drag(&mut s, &mut d, (50.0, 50.0), (60.0, 70.0), false));
    assert_eq!(d.elements[0].mid, [Point::new(60.0, 70.0)]);
    assert!(!s.remove_node(&mut d, Point::new(30.0, 30.0), 1.0));
    assert!(s.remove_node(&mut d, Point::new(60.0, 70.0), 1.0));
    // the last two points stay
    assert!(d.elements[0].mid.is_empty() && !s.remove_node(&mut d, Point::new(0.0, 10.0), 1.0));
    assert!(drag(&mut s, &mut d, (50.0, 10.0), (50.0, 90.0), false));
    assert!(s.has_bends(&d) && s.straighten(&mut d) && !s.straighten(&mut d));
}

#[test]
fn arrows_follow_their_shapes_and_let_go_when_dragged_away() {
    let mut d = drawing(&[(Shape::Rectangle, [0.0, 0.0, 100.0, 100.0], 0.0), (Shape::Rectangle, [300.0, 0.0, 400.0, 100.0], 0.0), (Shape::Arrow, [150.0, 50.0, 250.0, 50.0], 0.0)]);
    let mut s = Selection::default();
    let ends = |d: &Document| d.elements[2].bind.map(|b| b.map(|b| b.id));
    // drag each end of the arrow onto a shape
    s.only(3);
    assert!(drag(&mut s, &mut d, (150.0, 50.0), (100.0, 50.0), false));
    s.only(3);
    assert!(drag(&mut s, &mut d, (250.0, 50.0), (300.0, 50.0), false));
    assert_eq!(ends(&d), [Some(1), Some(2)]);
    // a shape moved takes its end along
    let before = d.elements[2].to;
    assert!(drag(&mut s, &mut d, (400.0, 100.0), (400.0, 300.0), false));
    assert!(d.elements[2].to.y > before.y && ends(&d) == [Some(1), Some(2)]);
    // holding still changes nothing more
    s.press(&d, Point::new(350.0, 300.0), false, 1.0);
    assert!(s.drag(&mut d, Point::new(350.0, 320.0), false, 1.0));
    assert!(!s.drag(&mut d, Point::new(350.0, 320.0), false, 1.0));
    s.release();
    // the arrow moved on its own lets go of both
    s.only(3);
    assert!(s.nudge(&mut d, Vec2::new(0.0, 5.0)));
    assert_eq!(ends(&d), [None, None]);
}

#[test]
fn a_drag_snaps_to_other_shapes_only_when_asked() {
    let mut d = drawing(&[(Shape::Rectangle, [0.0, 0.0, 100.0, 100.0], 0.0), (Shape::Rectangle, [300.0, 300.0, 400.0, 400.0], 0.0)]);
    let mut s = Selection { snapping: true, ..Selection::default() };
    s.only(2);
    s.press(&d, Point::new(350.0, 400.0), false, 1.0);
    assert!(s.drag(&mut d, Point::new(53.0, 400.0), false, 1.0));
    assert_eq!(d.elements[1].from, Point::new(0.0, 300.0));
    assert!(!s.guides().is_empty());
    s.snapping = false;
    assert!(s.drag(&mut d, Point::new(53.0, 400.0), false, 1.0));
    assert_eq!(d.elements[1].from, Point::new(3.0, 300.0));
    assert!(s.guides().is_empty());
    s.release();
}

#[test]
fn a_dragged_end_slides_round_a_shape_before_the_release() {
    let base = Element { id: 1, shape: Shape::Rectangle, from: Point::new(200.0, 0.0), to: Point::new(300.0, 100.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: 1, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() };
    let line = Element { id: 2, shape: Shape::Arrow, from: Point::new(0.0, 50.0), to: Point::new(100.0, 50.0), ..base.clone() };
    let mut d = Document::default();
    d.add(base);
    d.add(line);
    let mut s = Selection::default();
    s.only(2);
    s.press(&d, Point::new(100.0, 50.0), false, 1.0);
    s.drag(&mut d, Point::new(190.0, 30.0), false, 1.0);
    let first = d.elements[1].to;
    // attached while still held: on the outline, not at the pointer
    assert_eq!(s.attaching(&d), [1]);
    assert!(first.x < 200.0);
    s.drag(&mut d, Point::new(190.0, 75.0), false, 1.0);
    let second = d.elements[1].to;
    assert!(second.x < 200.0 && second.y > first.y);
    // inside the shape the end stays at the pointer
    s.drag(&mut d, Point::new(230.0, 75.0), false, 1.0);
    assert!(d.elements[1].to == Point::new(230.0, 75.0) && d.elements[1].bind[1].is_some_and(|b| b.inside));
    s.drag(&mut d, Point::new(190.0, 75.0), false, 1.0);
    assert_eq!(links::preview(&d.elements[..1], &d.elements[1], 1.0, false, false, false).bind[1].map(|b| b.id), Some(1));
    // Ctrl or Alt: free, at the pointer
    s.free = true;
    s.drag(&mut d, Point::new(230.0, 75.0), false, 1.0);
    assert!(d.elements[1].bind[1].is_none() && d.elements[1].to == Point::new(230.0, 75.0));
    s.release();
}

fn square(points: &[Point]) -> bool {
    points.windows(2).all(|p| (p[0].x - p[1].x).abs() < 0.01 || (p[0].y - p[1].y).abs() < 0.01)
}

#[test]
fn a_dragged_piece_of_an_elbow_arrow_stays_until_released() {
    let style = Style { line: LineShape::Elbow, ..Style::default() };
    let mut line = Element { id: 1, shape: Shape::Arrow, from: Point::new(0.0, 0.0), to: Point::new(200.0, 100.0), mid: Vec::new(), angle: 0.0, style, seed: 1, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() };
    crate::elbow::lay(&mut line, [None, None]);
    let mut d = Document::default();
    d.add(line);
    let mut s = Selection::default();
    s.only(1);
    let free = d.elements[0].mid.clone();
    let (_, handle) = *s.handles(&d, 1.0).iter().find(|(h, _)| matches!(h, Handle::Mid(_))).unwrap();
    let route = d.elements[0].points();
    let piece = route.windows(2).find(|p| p[0].midpoint(p[1]) == handle).unwrap();
    let across = if crate::elbow::flat(piece[0], piece[1]) { Vec2::new(0.0, 40.0) } else { Vec2::new(40.0, 0.0) };
    s.press(&d, handle, false, 1.0);
    assert!(s.drag(&mut d, handle + across, false, 1.0));
    s.release();
    let held = d.elements[0].clone();
    assert!(held.pins.len() == 1 && square(&held.points()));
    assert!(held.from == Point::new(0.0, 0.0) && held.to == Point::new(200.0, 100.0));
    assert!(s.release_pin(&mut d, handle + across, 1.0));
    assert!(d.elements[0].pins.is_empty() && d.elements[0].mid == free);
}

#[test]
fn a_pin_whose_stretch_was_trimmed_off_can_still_be_released() {
    let style = Style { line: LineShape::Elbow, ..Style::default() };
    let mid = vec![Point::new(100.0, 0.0)];
    let pins = vec![[Point::new(130.0, 0.0), Point::new(180.0, 0.0)]];
    let line = Element { id: 1, shape: Shape::Arrow, from: Point::new(0.0, 0.0), to: Point::new(100.0, 100.0), mid, angle: 0.0, style, seed: 1, text: String::new(), bind: [None; 2], pins, picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() };
    let mut d = Document::default();
    d.add(line);
    let mut s = Selection::default();
    s.only(1);
    assert!(s.release_pin(&mut d, Point::new(50.0, 0.0), 1.0));
    assert!(d.elements[0].pins.is_empty());
}

#[test]
fn the_turn_handle_stays_on_the_top_edge() {
    let knob = |s: &Selection, d: &Document| s.handles(d, 1.0)[0];
    let out = 25.0 + Style::default().width / 2.0 + PAD + TURN_GAP;
    let centre = Point::new(50.0, 25.0);
    // upright above, a quarter round to the right, half round below
    for (angle, way) in [(0.0, Vec2::new(0.0, -1.0)), (PI / 2.0, Vec2::new(1.0, 0.0)), (PI, Vec2::new(0.0, 1.0))] {
        let d = drawing(&[(Shape::Rectangle, [0.0, 0.0, 100.0, 50.0], angle)]);
        let mut s = Selection::default();
        s.only(1);
        let (handle, at) = knob(&s, &d);
        assert!(handle == Handle::Turn && near(at, centre + way * out), "{angle} {at:?}");
    }
}

#[test]
fn a_key_turns_without_the_handle() {
    let mut d = drawing(&[(Shape::Rectangle, [0.0, 0.0, 100.0, 50.0], 0.0)]);
    let mut s = Selection::default();
    s.only(1);
    let centre = Point::new(50.0, 25.0);
    // pressed over the middle: nothing turns until the pointer is well away, and then from there
    s.turn_by_key(&d, centre, 1.0);
    assert!(s.keyed());
    assert!(!s.drag(&mut d, centre + Vec2::new(5.0, 0.0), false, 1.0));
    assert!(!s.drag(&mut d, centre + Vec2::new(100.0, 0.0), false, 1.0));
    assert!(s.drag(&mut d, centre + Vec2::new(0.0, 100.0), false, 1.0));
    assert!((d.elements[0].angle - PI / 2.0).abs() < 1e-9);
    assert!(s.release().is_some() && !s.keyed());
}

#[test]
fn handles_grow_with_a_frame_that_is_big_on_screen() {
    let d = drawing(&[(Shape::Rectangle, [0.0, 0.0, 100.0, 50.0], 0.0)]);
    let mut s = Selection::default();
    s.only(1);
    let f = s.frame(&d).unwrap();
    assert!(f.grow(1.0) == 1.0 && f.grow(100.0) == 2.0);
    // the handle stands twice as far off the edge, in screen points
    let top = s.handles(&d, 100.0)[0].1;
    assert!((top.y - (-Style::default().width / 2.0 - (PAD + 2.0 * TURN_GAP) / 100.0)).abs() < 1e-9, "{top:?}");
}

#[test]
fn a_locked_shape_is_left_alone() {
    let mut drawing = Document::default();
    let line = Element { id: 1, shape: Shape::Line, from: Point::ZERO, to: Point::new(10.0, 0.0), mid: Vec::new(), angle: 0.0, style: Style::default(), seed: 1, text: String::new(), bind: [None; 2], pins: Vec::new(), picture: None, mirror: [false; 2], link: String::new(), groups: Vec::new(), locked: false, note: None, crop: None, frame: None, outline: None, wrap: None, force: Vec::new() };
    drawing.add(line);
    let mut selection = Selection::default();
    selection.all(&drawing);
    assert!(selection.lock(&mut drawing) && selection.is_empty());
    selection.all(&drawing);
    assert!(selection.is_empty() && crate::geom::pick(&drawing.elements, Point::new(5.0, 0.0), 4.0).is_none());
    assert!(selection.unlock_all(&mut drawing) && selection.len() == 1);
}
