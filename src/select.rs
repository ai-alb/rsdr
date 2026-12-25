//! The selection and what a drag does to it: move, resize, turn, move a line's end, marquee.
//! All points are drawing coordinates; `zoom` turns screen distances into drawing distances.
//! No `egui` here, so it can be tested on its own.
//! Over 500 lines: a drag is one state machine (`press`, `drag`, `release`) and is kept in one place.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::PI;
use std::sync::Arc;

use vello_common::kurbo::{Affine, ParamCurve as _, Point, Rect};

use crate::doc::{Document, Element, LineShape, Shape};
use crate::geom;
use crate::history::Snapshot;
use crate::links;
use crate::snap::{self, Guide, Targets};

/// All in screen points: space between the shapes and the frame, height of the turn handle above
/// it, how close counts as on a handle or a shape, and movement that is still a click.
pub const PAD: f64 = 7.0;
pub const TURN_GAP: f64 = 26.0;
const HANDLE_REACH: f64 = 10.0;
const HIT_REACH: f64 = 6.0;
const CLICK: f64 = 3.0;
/// Shift turns in steps of this angle.
const ANGLE_STEP: f64 = PI / 12.0;
/// A resize never shrinks a selection to less than this part of its size.
const MIN_SCALE: f64 = 0.02;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Handle {
    Turn,
    /// Top left, top right, bottom right, bottom left.
    Corner(usize),
    /// The middle of a lone text's left (0) or right (1) side: dragged, it sets the width.
    Side(usize),
    /// A point of a single line or arrow: an end or a bend.
    Node(usize),
    /// A control point of a path in point mode, numbered along with its other points.
    Control(usize),
    /// The middle of its piece after point `.0`; dragged, it makes a new bend.
    Mid(usize),
}

/// The frame around the selection: an upright box, turned by `angle` about its centre.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Frame {
    pub rect: Rect,
    pub angle: f64,
}

impl Frame {
    fn turn(self) -> Affine {
        Affine::rotate_about(self.angle, self.rect.center())
    }

    /// The corners as drawn, `pad` drawing units outside the frame.
    pub fn corners(self, pad: f64) -> [Point; 4] {
        geom::corners(self.rect.inflate(pad, pad)).map(|p| self.turn() * p)
    }
}

enum Action {
    /// `click`: select only this one if the pointer is released without having moved.
    Move { click: Option<u64> },
    Resize { corner: usize, frame: Frame },
    Widen { side: usize },
    /// `knob`: where the handle was picked up. `by`: the angle turned so far.
    /// `from`: the pointer's angle at the start, not known while a key turn is near the middle.
    /// `keyed`: held by a key, not by the mouse button.
    Turn { centre: Point, from: Option<f64>, knob: Point, by: f64, keyed: bool },
    /// Resize about the middle, held by a key. `from`: the pointer's distance from it at the start.
    Grow { centre: Point, from: f64 },
    Node(usize),
    /// Point mode: the chosen points, dragged together. `click`: choose only this one if the
    /// pointer is released without having moved.
    Points { nodes: Vec<usize>, click: Option<usize> },
    /// Not a bend yet: it becomes one when the pointer moves.
    Bend(usize),
    /// A piece of an elbow arrow's route, pinned once it is dragged.
    Pin(PinDrag),
    Marquee { base: BTreeSet<u64> },
}

struct Gesture {
    action: Action,
    start: Point,
    at: Point,
    /// The pointer has left the spot it went down on, so this is a drag and not a click.
    moved: bool,
    /// The selected elements as they were when the button went down.
    original: Vec<Arc<Element>>,
    /// The whole drawing then, for undo and cancel.
    before: Snapshot,
    /// Gathered when the drag first snaps.
    targets: Option<Targets>,
}

#[derive(Default)]
pub struct Selection {
    ids: BTreeSet<u64>,
    gesture: Option<Gesture>,
    /// A dragged end is not to attach to a shape (Ctrl or Alt).
    pub free: bool,
    /// A dragged end stays on the very spot it is dropped.
    pub fixed: bool,
    /// A dragged end takes a text or picture itself, not the shape under it (`X` held).
    pub label: bool,
    /// Drags snap to other shapes.
    pub snapping: bool,
    /// What the drag under way lines up with.
    guides: Vec<Guide>,
    points: Option<points::Points>,
}

impl Selection {
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Whether the mouse button is held on the canvas with the Select tool.
    pub fn busy(&self) -> bool {
        self.gesture.is_some()
    }

    pub fn clear(&mut self) {
        self.ids.clear();
        self.points = None;
    }

    pub fn only(&mut self, id: u64) {
        self.points = None;
        self.ids = BTreeSet::from([id]);
    }

    pub fn choose(&mut self, ids: impl IntoIterator<Item = u64>) {
        self.ids = ids.into_iter().collect();
    }

    pub fn all(&mut self, drawing: &Document) {
        self.points = None;
        self.ids = drawing.elements.iter().filter(|e| !e.locked).map(|e| e.id).collect();
    }

    /// Forget elements that are gone (after undo or redo).
    pub fn prune(&mut self, drawing: &Document) {
        let alive: BTreeSet<u64> = drawing.elements.iter().filter(|e| !e.locked).map(|e| e.id).collect();
        self.ids.retain(|id| alive.contains(id));
    }

    /// The selected elements, in drawing order.
    pub fn elements<'a>(&'a self, drawing: &'a Document) -> impl Iterator<Item = &'a Arc<Element>> {
        drawing.elements.iter().filter(|e| self.ids.contains(&e.id))
    }

    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }

    /// The box of a marquee being dragged.
    pub fn marquee(&self) -> Option<Rect> {
        let g = self.gesture.as_ref()?;
        matches!(g.action, Action::Marquee { .. }).then(|| Rect::from_points(g.start, g.at))
    }

    /// The single selected line or arrow, which has end handles instead of a frame.
    fn single_line<'a>(&'a self, drawing: &'a Document) -> Option<&'a Arc<Element>> {
        (self.ids.len() == 1).then(|| self.elements(drawing).next()).flatten().filter(|e| e.shape.is_line())
    }

    /// The frame to draw. A single box shape has a frame that turns with it.
    pub fn frame(&self, drawing: &Document) -> Option<Frame> {
        if self.single_line(drawing).is_some() {
            return None;
        }
        if self.ids.len() == 1 {
            let e = self.elements(drawing).next()?;
            let half = e.margin();
            return Some(Frame { rect: e.extent().inflate(half, half), angle: e.angle });
        }
        let rect = self.elements(drawing).map(|e| geom::bounds(e).inflate(e.margin(), e.margin())).reduce(|a, b| a.union(b))?;
        Some(Frame { rect, angle: 0.0 })
    }

    /// The path in point mode.
    fn edited_path<'a>(&'a self, drawing: &'a Document) -> Option<&'a Arc<Element>> {
        self.point_mode(drawing).map(|(e, _)| e).filter(|e| e.shape == Shape::Path)
    }

    /// Of a path in point mode: the lines from its control points to the points they bend at.
    pub fn arms(&self, drawing: &Document) -> Vec<(Point, Point)> {
        self.edited_path(drawing).and_then(|e| curve::nodes(e)).map_or_else(Vec::new, |(_, arms)| arms)
    }

    /// Where the handles are.
    pub fn handles(&self, drawing: &Document, zoom: f64) -> Vec<(Handle, Point)> {
        // a path in point mode: its points instead of the frame's handles
        if let Some((nodes, _)) = self.edited_path(drawing).and_then(|e| curve::nodes(e)) {
            return nodes.into_iter().enumerate().map(|(i, n)| (if n.arm { Handle::Control(i) } else { Handle::Node(i) }, n.at)).collect();
        }
        if let Some(line) = self.single_line(drawing) {
            // points first, so they win over a middle lying under them
            let mut handles: Vec<(Handle, Point)> = line.points().into_iter().enumerate().map(|(i, p)| (Handle::Node(i), p)).collect();
            // an elbow arrow's corners are its route: the ends and the pieces can be taken hold of
            if line.style.line == LineShape::Elbow {
                handles.retain(|(h, _)| *h == Handle::Node(0) || *h == Handle::Node(line.mid.len() + 1));
                handles.extend(pins::pieces(line, zoom));
                return handles;
            }
            let pieces = line.line_path();
            handles.extend(pieces.segments().enumerate().map(|(i, s)| (Handle::Mid(i), s.eval(0.5))));
            return handles;
        }
        let Some(frame) = self.frame(drawing) else { return Vec::new() };
        let pad = PAD / zoom;
        // at the top of the frame, except while it is being turned: then it goes round
        let knob = match self.gesture.as_ref().map(|g| &g.action) {
            Some(&Action::Turn { centre, knob, by, .. }) => Affine::rotate_about(by, centre) * knob,
            _ => top_knob(frame, pad, TURN_GAP * frame.grow(zoom) / zoom),
        };
        let mut handles = vec![(Handle::Turn, knob)];
        handles.extend(frame.corners(pad).into_iter().enumerate().map(|(i, p)| (Handle::Corner(i), p)));
        if self.ids.len() == 1 && self.elements(drawing).any(|e| e.shape == Shape::Text) {
            let [a, b, c, d] = frame.corners(pad);
            handles.extend([(Handle::Side(0), a.midpoint(d)), (Handle::Side(1), b.midpoint(c))]);
        }
        handles
    }

    pub fn handle_at(&self, drawing: &Document, at: Point, zoom: f64) -> Option<Handle> {
        // the points of a path stay small however large it is
        let grown = self.frame(drawing).filter(|_| self.edited_path(drawing).is_none());
        let reach = HANDLE_REACH * grown.map_or(1.0, |f| f.grow(zoom));
        self.handles(drawing, zoom).into_iter().find(|(_, p)| (at - *p).hypot() * zoom <= reach).map(|(h, _)| h)
    }

    /// Whether a press at `at` would pick up a shape.
    pub fn over_shape(drawing: &Document, at: Point, zoom: f64) -> bool {
        geom::pick(&drawing.elements, at, HIT_REACH / zoom).is_some()
    }

    /// Whether `at` is inside the frame round the selection, where a drag moves all of it.
    /// Not for a frame shape alone: a marquee must be able to start inside it.
    pub fn in_frame(&self, drawing: &Document, at: Point) -> bool {
        let lone_frame = self.ids.len() == 1 && self.elements(drawing).any(|e| e.shape == Shape::Frame);
        !lone_frame && self.frame(drawing).is_some_and(|f| f.rect.contains(f.turn().inverse() * at))
    }

    /// The button went down at `at`.
    pub fn press(&mut self, drawing: &Document, at: Point, shift: bool, zoom: f64) {
        let handle = self.handle_at(drawing, at, zoom);
        if handle.is_none() {
            self.press_off_points(geom::pick(&drawing.elements, at, HIT_REACH / zoom));
        }
        let action = if let Some(handle) = handle {
            match handle {
                Handle::Node(i) | Handle::Control(i) if self.editing_points(drawing) => {
                    let path = self.edited_path(drawing).is_some();
                    let several = self.point_mode(drawing).is_some_and(|(_, chosen)| chosen.len() > 1 && chosen.contains(&i));
                    let nodes = self.press_point(i, shift);
                    match nodes.len() {
                        0 => return,
                        // one point alone attaches and snaps as it always does
                        1 if !path => Action::Node(i),
                        _ => Action::Points { nodes, click: (several && !shift).then_some(i) },
                    }
                }
                Handle::Node(i) => Action::Node(i),
                // only there in point mode
                Handle::Control(_) => return,
                Handle::Mid(i) => match self.single_line(drawing) {
                    Some(line) if line.style.line == LineShape::Elbow => match PinDrag::new(line, i) {
                        Some(pin) => Action::Pin(pin),
                        None => return,
                    },
                    _ => Action::Bend(i),
                },
                Handle::Side(side) => Action::Widen { side },
                Handle::Turn => {
                    let Some(f) = self.frame(drawing) else { return };
                    let centre = f.rect.center();
                    Action::Turn { centre, from: Some((at - centre).atan2()), knob: top_knob(f, PAD / zoom, TURN_GAP * f.grow(zoom) / zoom), by: 0.0, keyed: false }
                }
                Handle::Corner(corner) => match self.frame(drawing) {
                    // the frame of the geometry itself, so the opposite corner stays exactly put
                    Some(f) => Action::Resize { corner, frame: Frame { rect: self.tight(drawing).unwrap_or(f.rect), angle: f.angle } },
                    None => return,
                },
            }
        } else if let Some(id) = geom::pick(&drawing.elements, at, HIT_REACH / zoom) {
            let mut click = None;
            let group = members(&drawing.elements, id);
            if shift {
                if self.ids.contains(&id) {
                    self.ids.retain(|i| !group.contains(i));
                } else {
                    self.ids.extend(group);
                }
            } else if !self.ids.contains(&id) {
                self.only(id);
                self.ids = group;
            } else if self.ids.len() > group.len() {
                click = Some(id);
            }
            Action::Move { click }
        } else if !shift && self.in_frame(drawing, at) {
            Action::Move { click: None }
        } else {
            if !shift {
                self.ids.clear();
            }
            Action::Marquee { base: self.ids.clone() }
        };
        self.begin(drawing, action, at);
    }

    fn begin(&mut self, drawing: &Document, action: Action, at: Point) {
        let mut original: Vec<Arc<Element>> = self.elements(drawing).cloned().collect();
        // a frame carries what is in it
        if matches!(action, Action::Move { .. } | Action::Turn { .. }) {
            original.extend(contents::contents(drawing, &self.ids));
        }
        self.gesture = Some(Gesture { action, start: at, at, moved: false, original, before: drawing.elements.clone(), targets: None });
    }

    /// The box around the selected geometry, without line widths; upright for a single shape.
    fn tight(&self, drawing: &Document) -> Option<Rect> {
        if self.ids.len() == 1 {
            return self.elements(drawing).next().map(|e| e.extent());
        }
        geom::group(self.elements(drawing))
    }

    /// The pointer is at `at` with the button still down. `shift`: keep to an axis, keep
    /// proportions or turn in steps. Returns whether the drawing changed.
    pub fn drag(&mut self, drawing: &mut Document, at: Point, shift: bool, zoom: f64) -> bool {
        let Some(g) = &mut self.gesture else { return false };
        g.at = at;
        self.guides.clear();
        let start = g.start;
        // a click must not edit anything, however the handle was caught
        if !g.moved && !matches!(g.action, Action::Marquee { .. }) {
            if (at - start).hypot() * zoom < CLICK {
                return false;
            }
            g.moved = true;
        }
        if self.snapping && g.targets.is_none() && !matches!(g.action, Action::Marquee { .. }) {
            g.targets = Some(Targets::new(&drawing.elements, &self.ids));
        }
        let targets = g.targets.as_ref().filter(|_| self.snapping);
        match &mut g.action {
            Action::Move { .. } => {
                let mut by = at - start;
                let mut free = [true, true];
                if shift {
                    let level = by.x.abs() > by.y.abs();
                    free = [level, !level];
                    if level {
                        by.y = 0.0;
                    } else {
                        by.x = 0.0;
                    }
                }
                if let Some(targets) = targets {
                    let (more, guides) = snap::moved(targets, &g.original, by, free, zoom);
                    by += more;
                    self.guides = guides;
                }
                // what is dragged goes into the frame under the pointer, or out of its own
                let moving: BTreeSet<u64> = g.original.iter().map(|e| e.id).collect();
                let target = crate::frames::under(&drawing.elements, at, |id| moving.contains(&id));
                change(drawing, &g.original, |e| {
                    let mut new = moved_by(e, by);
                    if e.shape != Shape::Frame && !e.frame.is_some_and(|f| moving.contains(&f)) {
                        new.frame = target;
                    }
                    new
                })
            }
            Action::Resize { corner, frame } => {
                let (corner, frame) = (*corner, *frame);
                let back = frame.turn().inverse();
                let corners = geom::corners(frame.rect);
                let from = corners[corner];
                // `Alt`: the middle stays put instead of the opposite corner
                let anchor = if self.fixed { frame.rect.center() } else { corners[(corner + 2) % 4] };
                let mut to = from + (back * at - back * start);
                // a turned shape in a group can only be scaled evenly
                // pictures keep their proportions unless Shift frees them
                let pictures = g.original.iter().all(|e| e.shape == Shape::Image);
                let even = (shift != pictures) || (g.original.len() > 1 && g.original.iter().any(|e| e.angle != 0.0));
                // only where the corner can go to the spot: upright, free proportions
                if let Some(targets) = targets.filter(|_| !even && frame.angle == 0.0 && g.original.iter().all(|e| e.shape != Shape::Text)) {
                    (to, self.guides) = targets.snap_point(to, zoom);
                }
                // a side without length cannot be scaled
                let ratio = |to: f64, from: f64, anchor: f64| ((from - anchor).abs() > 1e-6).then(|| (to - anchor) / (from - anchor));
                let (x, y) = (ratio(to.x, from.x, anchor.x), ratio(to.y, from.y, anchor.y));
                let (mut sx, mut sy) = (x.unwrap_or(1.0), y.unwrap_or(1.0));
                if even {
                    let s = x.map_or(0.0, f64::abs).max(y.map_or(0.0, f64::abs));
                    let s = if x.is_none() && y.is_none() { 1.0 } else { s };
                    (sx, sy) = (s.copysign(sx), s.copysign(sy));
                }
                let at_least = |s: f64| if s.abs() < MIN_SCALE { MIN_SCALE.copysign(s) } else { s };
                let scale = Scale { anchor, x: at_least(sx), y: at_least(sy) };
                let single = g.original.len() == 1;
                change(drawing, &g.original, |e| if single { resized(e, scale) } else { scaled(e, scale) })
            }
            Action::Widen { side } => {
                let side = *side;
                change(drawing, &g.original, |e| widened(e, side, at - start))
            }
            Action::Turn { centre, from, by, keyed, .. } => {
                let centre = *centre;
                if *keyed && (at - centre).hypot() * zoom < TURN_DEAD {
                    return false;
                }
                let now = (at - centre).atan2();
                let mut angle = now - *from.get_or_insert(now);
                if shift {
                    // steps of the angle it ends up at, so that upright can always be reached
                    // the angle of what is chosen, not of what a frame brought along
                    let mine: Vec<_> = g.original.iter().filter(|e| self.ids.contains(&e.id)).cloned().collect();
                    let base = shared_angle(&mine);
                    angle = ((base + angle) / ANGLE_STEP).round() * ANGLE_STEP - base;
                }
                *by = angle;
                change(drawing, &g.original, |e| turned(e, centre, angle))
            }
            Action::Grow { centre, from } => {
                let (centre, from) = (*centre, *from);
                let mut factor = turn::grown(from, (at - centre).hypot(), zoom);
                if shift {
                    factor = ((factor * 10.0).round() / 10.0).max(0.1);
                }
                let scale = Scale { anchor: centre, x: factor.max(MIN_SCALE), y: factor.max(MIN_SCALE) };
                let single = g.original.len() == 1;
                change(drawing, &g.original, |e| if single { resized(e, scale) } else { scaled(e, scale) })
            }
            Action::Pin(pin) => {
                let pins = pin.moved(at - start);
                change(drawing, &g.original, |e| {
                    let mut new = e.clone();
                    new.pins = pins.clone();
                    new
                })
            }
            Action::Bend(piece) => {
                let piece = *piece;
                // put the new point in once, then it is dragged like any other
                let Some(line) = g.original.first_mut() else { return false };
                let Some(middle) = line.line_path().segments().nth(piece).map(|s| s.eval(0.5)) else { return false };
                let mut new = Element::clone(line);
                new.mid.insert(piece.min(new.mid.len()), middle);
                *line = Arc::new(new);
                g.action = Action::Node(piece + 1);
                if let Some(points) = &mut self.points {
                    points.chosen = BTreeSet::from([piece + 1]);
                }
                change(drawing, &g.original, |e| node_moved(e, piece + 1, at - start, shift))
            }
            Action::Points { nodes, .. } => {
                let by = at - start;
                change(drawing, &g.original, |e| points_moved(e, nodes, by))
            }
            Action::Node(node) => {
                let node = *node;
                let mut by = at - start;
                if let (Some(targets), false) = (targets, shift) {
                    if let Some(from) = g.original.first().and_then(|e| e.points().get(node).copied()) {
                        let (to, guides) = targets.snap_point(from + by, zoom);
                        by = to - from;
                        self.guides = guides;
                    }
                }
                // a dragged end attaches as it goes, so it slides round the shape under it
                let attach = g.original.first().filter(|_| !self.free).map(|line| (line.id, [node == 0, node == line.mid.len() + 1]));
                let (fixed, label) = (self.fixed, self.label);
                change_then(drawing, &g.original, |e| node_moved(e, node, by, shift), |elements| {
                    if let Some((id, ends)) = attach.filter(|(_, ends)| ends.contains(&true)) {
                        links::attach(elements, id, ends, zoom, fixed, label);
                    }
                })
            }
            Action::Marquee { base } => {
                let area = Rect::from_points(start, at);
                let inside = |b: Rect| b.x0 >= area.x0 && b.y0 >= area.y0 && b.x1 <= area.x1 && b.y1 <= area.y1;
                let mut ids = base.clone();
                // a group only as a whole
                let outside: BTreeSet<u64> = drawing.elements.iter().filter(|e| !inside(geom::bounds(e))).filter_map(|e| e.groups.last().copied()).collect();
                let whole = drawing.elements.iter().filter(|e| !e.locked && inside(geom::bounds(e)) && e.groups.last().is_none_or(|g| !outside.contains(g)));
                ids.extend(whole.map(|e| e.id));
                self.ids = ids;
                false
            }
        }
    }

    /// The button came up. Returns the drawing as it was before, for undo.
    pub fn release(&mut self) -> Option<Snapshot> {
        let g = self.gesture.take()?;
        self.guides.clear();
        if let Action::Move { click: Some(id) } = g.action {
            if !g.moved {
                self.ids = members(&g.before, id);
            }
        }
        if let (Action::Points { click: Some(node), .. }, false) = (g.action, g.moved) {
            self.choose_points([node]);
        }
        Some(g.before)
    }

    /// Undo what the gesture in progress has done. Returns whether the drawing changed.
    pub fn cancel(&mut self, drawing: &mut Document) -> bool {
        let Some(g) = self.gesture.take() else { return false };
        self.guides.clear();
        let changed = !Arc::ptr_eq(&drawing.elements, &g.before);
        drawing.elements = g.before;
        changed
    }
}

/// Replace each element of `original` in the drawing with `make` of it, so a drag never adds up
/// rounding errors, and let attached ends follow. Returns whether anything changed.
fn change(drawing: &mut Document, original: &[Arc<Element>], make: impl Fn(&Element) -> Element) -> bool {
    change_then(drawing, original, make, |_| {})
}

/// `change`, with one more step on the result before it is compared with the drawing.
fn change_then(drawing: &mut Document, original: &[Arc<Element>], make: impl Fn(&Element) -> Element, then: impl FnOnce(&mut [Arc<Element>])) -> bool {
    let original: HashMap<u64, &Arc<Element>> = original.iter().map(|e| (e.id, e)).collect();
    let mut elements: Vec<Arc<Element>> = drawing.elements.to_vec();
    for slot in &mut elements {
        let Some(&old) = original.get(&slot.id) else { continue };
        let mut new = make(old);
        links::loosen(old, &mut new, |id| original.contains_key(&id));
        *slot = Arc::new(new);
    }
    links::update(&mut elements);
    then(&mut elements);
    let same = elements.iter().zip(drawing.elements.iter()).all(|(a, b)| Arc::ptr_eq(a, b) || a == b);
    if !same {
        drawing.elements = Arc::new(elements);
    }
    !same
}

mod align;
pub use align::Align;
mod contents;
mod copies;
mod curve;
mod edits;
mod groups;
mod lock;
pub use lock::{any_locked, locked_at};
pub use groups::members;
mod nodes;
use nodes::node_moved;
mod pins;
use pins::PinDrag;
mod points;
use points::points_moved;
mod transform;
mod turn;
mod typed;
pub use typed::{Axis, LEAST_SIDE};
use turn::TURN_DEAD;
use transform::{moved_by, resized, scaled, shared_angle, top_knob, turned, widened, Scale};

#[cfg(test)]
mod tests;
