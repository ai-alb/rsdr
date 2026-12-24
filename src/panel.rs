//! Inside the style card: the style of new and selected shapes, and what can be done to the
//! selected ones. Order of the sections as in the html reference.
//! Over 500 lines: one card, its sections kept together.

use crate::bindings::Act;
use eframe::egui;

use crate::app::App;
use crate::arrange::Order;
use crate::doc::{Dash, Element, Face, Fill, Head, LineShape, Look, Prop, Shape, Style, TextAlign, VAlign, TEXT_SIZES};
use crate::eyedrop::Part;
use crate::fonts;
use crate::picture::encode::Jxl;
use crate::picture::size_text;
use crate::select::Align;
use crate::shapes::Rgb;
use crate::theme::{self, Role};
use crate::tools::Tool;
use crate::ui::icons::{HeadShape, Icon};
use crate::ui::symbols as sym;
use crate::ui::widgets::{self, heading, BUTTON};

const STROKES: [Rgb; 12] = [
    [30, 30, 30], [248, 249, 250], [134, 142, 150], [224, 49, 49], [247, 103, 7], [250, 176, 5],
    [47, 158, 68], [21, 170, 191], [28, 126, 214], [112, 72, 232], [230, 73, 128], [156, 102, 68],
];
const BACKGROUNDS: [Rgb; 18] = [
    [255, 201, 201], [255, 216, 168], [255, 236, 153], [140, 233, 154], [153, 233, 242], [165, 216, 255],
    [208, 191, 255], [252, 194, 215], [222, 226, 230], [255, 135, 135], [255, 169, 77], [255, 212, 59],
    [64, 192, 87], [59, 201, 219], [77, 171, 247], [177, 151, 252], [247, 131, 172], [173, 181, 189],
];
/// Near white: on a dark canvas it is drawn near black, like the first stroke colour is drawn light.
const PAPER: Rgb = [248, 249, 250];
/// The colours one click away; the rest are behind the square of the current colour.
const PICKER_WIDTH: f32 = 210.0;
const QUICK_STROKES: [Rgb; 5] = [[30, 30, 30], [224, 49, 49], [47, 158, 68], [28, 126, 214], [250, 176, 5]];
const QUICK_BACKGROUNDS: [Rgb; 4] = [[255, 201, 201], [140, 233, 154], [165, 216, 255], [255, 236, 153]];

/// The heads shown in the card.
const HEADS: [(Head, HeadShape, &str); 3] = [
    (Head::Open, HeadShape::Open, "Open arrow"),
    (Head::HollowTriangle, HeadShape::HollowTriangle, "Hollow triangle"),
    (Head::Triangle, HeadShape::Triangle, "Filled triangle"),
];
/// The heads behind "More".
const MORE_HEADS: [(Head, HeadShape, &str); 10] = [
    (Head::None, HeadShape::None, "No head"),
    (Head::Double, HeadShape::Double, "Two open arrows"),
    (Head::Half, HeadShape::Half, "One side of an open arrow"),
    (Head::Diamond, HeadShape::Diamond, "Filled diamond"),
    (Head::HollowDiamond, HeadShape::HollowDiamond, "Hollow diamond"),
    (Head::Dot, HeadShape::Dot, "Filled dot"),
    (Head::HollowDot, HeadShape::HollowDot, "Hollow dot"),
    (Head::Bar, HeadShape::Bar, "A bar across the end"),
    (Head::Crow, HeadShape::Crow, "Crow\u{2019}s foot"),
    (Head::Cross, HeadShape::Cross, "Cross"),
];

/// One head for the arrow, and the ends it is put on. Returns the new start and end heads.
fn heads(ui: &mut egui::Ui, tail: Head, head: Head) -> Option<(Head, Head)> {
    let ends = (tail != Head::None, head != Head::None);
    let kind = if ends.1 { head } else { tail };
    // the symbols point left when the only head is at the start
    let left = ends == (true, false);
    let mut chosen = None;
    heading(ui, "Arrowhead");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (value, shape, tip) in HEADS {
            if widgets::button(ui, Icon::Head(shape, left), kind == value, tip).clicked() {
                chosen = Some(value);
            }
        }
        let extra = kind != Head::None && MORE_HEADS.iter().any(|h| h.0 == kind);
        let more = widgets::button(ui, Icon::Drawn(sym::MORE), extra, "Other arrowheads, and none");
        widgets::popup(ui, &more, |ui| {
            ui.set_max_width(PICKER_WIDTH);
            ui.horizontal_wrapped(|ui| {
                for (value, shape, tip) in MORE_HEADS {
                    if widgets::button(ui, Icon::Head(shape, left), kind == value, tip).clicked() {
                        chosen = Some(value);
                    }
                }
            });
        });
    });
    let places = [((true, false), Icon::Drawn(sym::HEAD_START), "A head at the start only"), ((false, true), Icon::Drawn(sym::HEAD_END), "A head at the end only"), ((true, true), Icon::Drawn(sym::HEAD_BOTH), "A head at both ends")];
    let place = widgets::choices(ui, "Head at", ends, &places);
    if let Some(kind) = chosen {
        // an arrow with no head gets one at its end
        let (start, end) = if ends == (false, false) { (false, true) } else { ends };
        return Some((if start { kind } else { Head::None }, if end { kind } else { Head::None }));
    }
    place.map(|(start, end)| {
        let kind = if kind == Head::None { Head::Open } else { kind };
        (if start { kind } else { Head::None }, if end { kind } else { Head::None })
    })
}

/// Like `widgets::choices`, with letters in place of icons, for sizes in rising order: here the
/// wheel up takes the next bigger one, as on the number field under the row.
fn words<T: PartialOrd + Copy>(ui: &mut egui::Ui, title: &str, now: T, list: &[(T, &str, &str)]) -> Option<T> {
    let mut picked = None;
    let mut over = false;
    heading(ui, title);
    ui.horizontal_wrapped(|ui| {
        for &(value, name, tip) in list {
            let resp = widgets::chip(ui, name, 12.0, egui::vec2(BUTTON, BUTTON), now == value, true, tip);
            over |= resp.contains_pointer();
            if resp.clicked() {
                picked = Some(value);
            }
        }
    });
    // from a size between two buttons too
    match widgets::notches_if(ui, over) {
        0 => picked,
        turned if turned > 0 => list.iter().map(|c| c.0).find(|&v| v > now).or(picked),
        _ => list.iter().map(|c| c.0).rev().find(|&v| v < now).or(picked),
    }
}

/// A colour square, in the colour it will have on the canvas.
fn square(ui: &mut egui::Ui, colour: Rgb, chosen: bool, role: Role, dark: bool) -> egui::Response {
    let [r, g, b] = theme::shown(colour, role, dark);
    let tip = format!("#{:02x}{:02x}{:02x}", colour[0], colour[1], colour[2]);
    widgets::swatch(ui, Some(egui::Color32::from_rgb(r, g, b)), chosen, &tip)
}

/// What a row of colour squares was asked to do.
enum Pick {
    /// No background.
    Clear,
    /// A colour, and whether it came from the picker, which changes it by dragging.
    Colour(Rgb, bool),
    /// Take one from the drawing.
    Eyedrop,
}

/// The quick colours, then the current colour, which opens every colour and a picker.
/// `clear`: the row starts with "no colour", and holds true when that is chosen.
fn colours(ui: &mut egui::Ui, title: &str, now: Rgb, quick: &[Rgb], all: &[Rgb], clear: Option<(bool, &str)>, role: Role, dark: bool) -> Option<Pick> {
    let mut picked = None;
    let none = clear.is_some_and(|(chosen, _)| chosen);
    heading(ui, title);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if let Some((chosen, tip)) = clear {
            if widgets::swatch(ui, None, chosen, tip).clicked() {
                picked = Some(Pick::Clear);
            }
        }
        for &colour in quick {
            if square(ui, colour, !none && colour == now, role, dark).clicked() {
                picked = Some(Pick::Colour(colour, false));
            }
        }
        widgets::upright(ui, 20.0);
        let custom = (!none && !quick.contains(&now)).then(|| {
            let [r, g, b] = theme::shown(now, role, dark);
            egui::Color32::from_rgb(r, g, b)
        });
        let current = widgets::wheel(ui, custom, "Every colour");
        widgets::popup(ui, &current, |ui| {
            ui.set_max_width(PICKER_WIDTH);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                for &colour in all.iter().filter(|&&c| !(dark && role == Role::Stroke && c == PAPER)) {
                    if square(ui, colour, !none && colour == now, role, dark).clicked() {
                        picked = Some(Pick::Colour(colour, false));
                    }
                }
            });
            // drawn in place: a second box opened from this one would close it
            let mut other = egui::Color32::from_rgb(now[0], now[1], now[2]);
            if egui::color_picker::color_picker_color32(ui, &mut other, egui::color_picker::Alpha::Opaque) {
                picked = Some(Pick::Colour([other.r(), other.g(), other.b()], true));
            }
            if widgets::button(ui, Icon::Drawn(sym::EYEDROPPER), false, "Take a colour from the drawing").clicked() {
                picked = Some(Pick::Eyedrop);
                ui.close();
            }
        });
    });
    picked
}

/// Whether the shape has letters in it.
fn is_lettered(e: &Element) -> bool {
    e.shape == Shape::Text || ((e.shape.is_box() || e.shape.is_line()) && !e.text.is_empty())
}

impl App {
    /// The style shown and the kinds of shape it is for: the selection, else the drawing tool.
    pub(crate) fn shown_style(&self) -> (Style, Vec<Shape>) {
        let selected: Vec<_> = self.selection.elements(&self.drawing).collect();
        if let Some(first) = selected.first() {
            // each setting is read from the first selected shape it means something for
            let mut style = first.style;
            if let Some(boxed) = selected.iter().find(|e| e.shape.is_box()) {
                (style.fill, style.fill_color) = (boxed.style.fill, boxed.style.fill_color);
            }
            if let Some(rect) = selected.iter().find(|e| matches!(e.shape, Shape::Rectangle | Shape::Diamond)) {
                style.round = rect.style.round;
            }
            if let Some(pen) = selected.iter().find(|e| e.shape == Shape::Pen) {
                style.pressure = pen.style.pressure;
            }
            if let Some(line) = selected.iter().find(|e| e.shape.is_line()) {
                style.line = line.style.line;
            }
            if let Some(arrow) = selected.iter().find(|e| e.shape == Shape::Arrow) {
                (style.tail, style.head) = (arrow.style.tail, arrow.style.head);
            }
            if let Some(note) = selected.iter().find(|e| e.note.is_some()) {
                (style.date_face, style.date_size, style.date_form) = (note.style.date_face, note.style.date_size, note.style.date_form);
            }
            if let Some(typed) = selected.iter().find(|e| is_lettered(e)) {
                (style.face, style.size) = (typed.style.face, typed.style.size);
                (style.align, style.valign) = (typed.style.align, typed.style.valign);
                style.ink = typed.style.ink;
            }
            return (style, selected.iter().map(|e| e.shape).collect());
        }
        match self.tool {
            Tool::Draw(shape) => (self.style, vec![shape]),
            Tool::AutoShape => (self.style, vec![Shape::Rectangle, Shape::Arrow]),
            Tool::Text => (self.style, vec![Shape::Text]),
            // the background to pour, or the lettering of a new note
            Tool::Bucket => (self.style, vec![Shape::Rectangle]),
            Tool::Note => (self.style, vec![Shape::Text]),
            _ => (self.style, Vec::new()),
        }
    }

    /// Whether there is a shape or a drawing tool to style: the card shows only then.
    pub(crate) fn has_style(&self) -> bool {
        !self.shown_style().1.is_empty()
    }

    pub(crate) fn style_panel(&mut self, ui: &mut egui::Ui) {
        let (style, kinds) = self.shown_style();
        self.picture_section(ui);
        self.style_sections(ui, style, &kinds);
        if !self.selection.is_empty() {
            self.selection_sections(ui);
        }
    }

    /// What the one selected picture is.
    fn picture_section(&mut self, ui: &mut egui::Ui) {
        let only = {
            let mut chosen = self.selection.elements(&self.drawing);
            let found = match (chosen.next(), chosen.next()) {
                (Some(e), None) => Some(e.clone()),
                _ => None,
            };
            found
        };
        let Some(e) = only else { return };
        let Some(picture) = &e.picture else { return };
        let (width, height) = (picture.width, picture.height);
        heading(ui, "Picture");
        // as seen at this zoom, like Shift+O; the two sides differ once stretched
        let shown = e.rect();
        let percent = 100.0 * self.view.zoom;
        let (across, down) = (shown.width() / f64::from(width) * percent, shown.height() / f64::from(height) * percent);
        let scale = if (across - down).abs() < 0.5 { format!("{across:.0} %") } else { format!("{across:.0} % \u{d7} {down:.0} %") };
        let name = picture.origin.as_ref().map_or_else(|| "no file name".to_owned(), |o| o.name.clone());
        widgets::facts(ui, &[
            ("Name", name),
            ("Type", picture.kind().to_string()),
            ("Resolution", format!("{width} \u{d7} {height} px")),
            ("Megapixels", format!("{:.1}", f64::from(width) * f64::from(height) / 1e6)),
            ("File size", size_text(picture.bytes.len())),
            ("Scale", scale),
            ("Angle", format!("{:.1}\u{b0}", e.angle.to_degrees())),
        ]);
        let id = picture.id;
        heading(ui, "Convert to JXL");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (mode, symbol, tip) in [
                (Jxl::Lossy, sym::TO_JXL, "Convert to JXL: visually lossless; a JPEG is repacked without any loss"),
                (Jxl::Lossless, sym::TO_JXL_LOSSLESS, "Convert to JXL lossless: every pixel kept"),
            ] {
                if widgets::button(ui, Icon::Drawn(symbol), false, tip).clicked() {
                    self.convert_to_jxl(ui.ctx(), mode);
                }
            }
        });
        // why it is still as it was, wrapped to the card
        for line in self.chrome.to_jxl.kept(id) {
            ui.add(egui::Label::new(egui::RichText::new(line).size(12.0)).wrap());
        }
        if self.can_reset_crop() && ui.button("Show whole picture").on_hover_text(self.keymap.tip("Undo the crop: the hidden parts come back", Act::ShowWhole)).clicked() {
            self.reset_crop();
        }
        // it throws pixels away, so it is red
        let red = egui::RichText::new("Delete hidden parts").color(egui::Color32::from_rgb(224, 49, 49));
        if self.can_apply_crop() && ui.button(red).on_hover_text("Cut away for good what the crop hides").clicked() {
            self.apply_crop();
        }
    }

    fn style_sections(&mut self, ui: &mut egui::Ui, style: Style, kinds: &[Shape]) {
        let now = ui.input(|i| i.time);
        let dark = self.dark;
        let fits = |prop: Prop| kinds.iter().any(|&k| prop.applies(k));
        if fits(Prop::Stroke(style.stroke)) {
            match colours(ui, "Stroke", style.stroke, &QUICK_STROKES, &STROKES, None, Role::Stroke, dark) {
                Some(Pick::Colour(colour, drag)) => self.set_prop(Prop::Stroke(colour), drag.then_some(now)),
                Some(Pick::Eyedrop) => self.pick_colour(Part::Stroke, false),
                Some(Pick::Clear) | None => {}
            }
        }
        if fits(Prop::Fill(Fill::None)) {
            let clear = Some((style.fill == Fill::None, "No background"));
            match colours(ui, "Background", style.fill_color, &QUICK_BACKGROUNDS, &BACKGROUNDS, clear, Role::Fill, dark) {
                Some(Pick::Clear) => self.set_prop(Prop::Fill(Fill::None), None),
                Some(Pick::Colour(colour, drag)) => self.set_prop(Prop::Background(colour), drag.then_some(now)),
                Some(Pick::Eyedrop) => self.pick_colour(Part::Background, false),
                None => {}
            }
            let fills = [(Fill::None, Icon::FillNone, "Not filled"), (Fill::Hatch, Icon::FillHatch, "Filled with slanted lines"), (Fill::Solid, Icon::FillSolid, "Filled with one colour")];
            if let Some(v) = widgets::choices(ui, "Fill", style.fill, &fills) {
                self.set_prop(Prop::Fill(v), None);
            }
        }
        if fits(Prop::Pressure(true)) {
            let ways = [(true, Icon::Pressure, "Pressure: thinner the faster you draw (unbroken strokes)"), (false, Icon::Even, "Even: one width all along")];
            if let Some(v) = widgets::choices(ui, "Pen", style.pressure, &ways) {
                self.set_prop(Prop::Pressure(v), None);
            }
        }
        let widths = [(1.0, Icon::Thin, "Thin, 1 unit wide"), (2.0, Icon::Medium, "Medium, 2 units wide"), (4.0, Icon::Bold, "Bold, 4 units wide")];
        if fits(Prop::Width(1.0)) {
            if let Some(v) = widgets::choices(ui, "Stroke width", style.width, &widths) {
                self.set_prop(Prop::Width(v), None);
            }
        }
        let dashes = [(Dash::Solid, Icon::Solid, "Unbroken outline"), (Dash::Dashed, Icon::Dashed, "Dashes"), (Dash::Dotted, Icon::Dotted, "Dots")];
        if fits(Prop::Dash(Dash::Solid)) {
            if let Some(v) = widgets::choices(ui, "Stroke style", style.dash, &dashes) {
                self.set_prop(Prop::Dash(v), None);
            }
        }
        let looks = [(Look::Clean, Icon::Clean, "Clean: straight, exact outline"), (Look::Sketch, Icon::Sketch, "Sketch: hand-drawn"), (Look::Rough, Icon::Rough, "Rough: loosely hand-drawn")];
        if fits(Prop::Look(Look::Clean)) {
            if let Some(v) = widgets::choices(ui, "Sloppiness", style.look, &looks) {
                self.set_prop(Prop::Look(v), None);
            }
        }
        if fits(Prop::Round(false)) {
            if let Some(v) = widgets::choices(ui, "Edges", style.round, &[(false, Icon::Sharp, "Square corners"), (true, Icon::Round, "Rounded corners")]) {
                self.set_prop(Prop::Round(v), None);
            }
        }
        // boxes take a font for their label, so these show only once there are letters to set
        let lettered = kinds.contains(&Shape::Text) || self.selection.elements(&self.drawing).any(|e| is_lettered(e));
        if lettered {
            if fits(Prop::Ink(None)) {
                let follow = Some((style.ink.is_none(), "Same as the outline"));
                match colours(ui, "Text colour", style.ink.unwrap_or(style.stroke), &QUICK_STROKES, &STROKES, follow, Role::Stroke, dark) {
                    Some(Pick::Clear) => self.set_prop(Prop::Ink(None), None),
                    Some(Pick::Colour(colour, drag)) => self.set_prop(Prop::Ink(Some(colour)), drag.then_some(now)),
                    Some(Pick::Eyedrop) => self.pick_colour(Part::Text, false),
                    None => {}
                }
            }
            let faces = [(Face::Hand, Icon::FontHand, "Hand: Segoe Print"), (Face::Sans, Icon::FontSans, "Sans: Segoe UI"), (Face::Serif, Icon::FontSerif, "Serif: Georgia"), (Face::Code, Icon::FontCode, "Code: Consolas")];
            if let Some(v) = widgets::choices(ui, "Font", style.face, &faces) {
                self.set_prop(Prop::Face(v), None);
            }
            let picked = match style.face {
                Face::Named(key) => Some(fonts::family_of(key)),
                _ => None,
            };
            // a symbol until one is picked, then its name, which must not widen the card
            let opened = match picked {
                Some(name) => {
                    let short = if name.chars().count() > 24 { name.chars().take(23).chain(['\u{2026}']).collect() } else { name.to_string() };
                    widgets::chip(ui, &short, 13.0, egui::vec2(widgets::PANEL_WIDTH, widgets::BUTTON), true, true, name).clicked()
                }
                None => widgets::button(ui, Icon::Drawn(sym::MORE), false, "Every font of this computer").clicked(),
            };
            if opened {
                self.open_font_list();
            }
            let sizes = [(20.0, "S", "20"), (28.0, "M", "28"), (36.0, "L", "36"), (52.0, "XL", "52")];
            if let Some(v) = words(ui, "Text size", style.size, &sizes) {
                self.set_prop(Prop::Size(v), None);
            }
            let mut size = style.size;
            let exact = egui::DragValue::new(&mut size).range(TEXT_SIZES.0..=TEXT_SIZES.1).max_decimals(1);
            let exact = ui.add(exact).on_hover_text("Any size from 6 to 400: drag, turn the wheel, or click and type");
            let turned = widgets::notches(ui, &exact);
            size = (size + f64::from(turned)).clamp(TEXT_SIZES.0, TEXT_SIZES.1);
            if exact.changed() || turned != 0 {
                self.set_prop(Prop::Size(size), Some(now));
            }
            // what is chosen for a new shape or the first lettered one
            let shape = if kinds.contains(&Shape::Text) { Shape::Text } else { Shape::Rectangle };
            let sides = [(TextAlign::Left, Icon::TextLeft, "Left: lines start at the left"), (TextAlign::Centre, Icon::TextCentre, "Centre: lines are centred"), (TextAlign::Right, Icon::TextRight, "Right: lines end at the right")];
            if let Some(v) = widgets::choices(ui, "Text align", style.align.on(shape), &sides) {
                self.set_prop(Prop::Align(v), None);
            }
            if fits(Prop::VAlign(VAlign::Middle)) {
                let heights = [(VAlign::Top, Icon::LabelTop, "Top: label at the top of the shape"), (VAlign::Middle, Icon::LabelMiddle, "Middle: label in the middle"), (VAlign::Bottom, Icon::LabelBottom, "Bottom: label at the bottom of the shape")];
                if let Some(v) = widgets::choices(ui, "Label at", style.valign, &heights) {
                    self.set_prop(Prop::VAlign(v), None);
                }
            }
        }
        // the date of a sticky note: a selected one, or the next to be made
        let noted = if self.selection.is_empty() { self.tool == Tool::Note } else { self.selection.elements(&self.drawing).any(|e| e.note.is_some()) };
        if noted {
            let faces = [(Face::Hand, Icon::FontHand, "Hand: Segoe Print"), (Face::Sans, Icon::FontSans, "Sans: Segoe UI"), (Face::Serif, Icon::FontSerif, "Serif: Georgia"), (Face::Code, Icon::FontCode, "Code: Consolas")];
            if let Some(v) = widgets::choices(ui, "Date font", style.date_face, &faces) {
                self.set_prop(Prop::DateFace(v), None);
            }
            let sizes = [(12.0, "S", "12"), (16.0, "M", "16"), (20.0, "L", "20"), (28.0, "XL", "28")];
            if let Some(v) = words(ui, "Date size", style.date_size, &sizes) {
                self.set_prop(Prop::DateSize(v), None);
            }
            let (least, most) = crate::note::DATE_SIZES;
            let mut size = style.date_size;
            let exact = egui::DragValue::new(&mut size).range(least..=most).max_decimals(1);
            let exact = ui.add(exact).on_hover_text("Any date size from 8 to 48: drag, turn the wheel, or click and type");
            let turned = widgets::notches(ui, &exact);
            size = (size + f64::from(turned)).clamp(least, most);
            if exact.changed() || turned != 0 {
                self.set_prop(Prop::DateSize(size), Some(now));
            }
            // one button a form, each showing the date written that way: the selected note's
            // day, else today
            let day = self.selection.elements(&self.drawing).find_map(|e| e.note).map(|n| n.day).filter(|&d| d != 0).unwrap_or_else(crate::note::today);
            heading(ui, "Date format");
            for form in crate::note::DATE_FORMS {
                let Some(text) = crate::note::label(day, crate::note::today() / 10_000, form) else { continue };
                if widgets::chip(ui, &text, 12.0, egui::vec2(widgets::PANEL_WIDTH, BUTTON), style.date_form == form, true, "Write the date like this").clicked() {
                    self.set_prop(Prop::DateForm(form), None);
                }
            }
        }
        if fits(Prop::Line(LineShape::Straight)) {
            if let Some(v) = widgets::choices(ui, "Line shape", style.line, &[(LineShape::Straight, Icon::Straight, "Straight pieces"), (LineShape::Curved, Icon::Curved, "A smooth curve through the points"), (LineShape::Elbow, Icon::Elbow, "Level and upright pieces, routed round shapes")]) {
                self.set_prop(Prop::Line(v), None);
            }
        }
        if fits(Prop::Heads(Head::None, Head::None)) {
            if let Some((tail, head)) = heads(ui, style.tail, style.head) {
                self.set_prop(Prop::Heads(tail, head), None);
            }
        }
        let mut opacity = style.opacity;
        if widgets::opacity(ui, &mut opacity) {
            self.set_prop(Prop::Opacity(opacity), Some(now));
        }
    }

    fn selection_sections(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Layers");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (order, icon, tip) in [
                (Order::Back, Icon::ToBack, "To back: draw below everything"),
                (Order::Backward, Icon::Backward, "Down one place ([)"),
                (Order::Forward, Icon::Forward, "Up one place (])"),
                (Order::Front, Icon::ToFront, "To front: draw above everything"),
            ] {
                if widgets::button(ui, icon, false, tip).clicked() {
                    self.reorder(order);
                }
            }
        });
        heading(ui, "Rotate");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (degrees, symbol, tip) in [
                (-15.0_f64, sym::TURN_BACK, "Turn 15 degrees anticlockwise"),
                (15.0, sym::TURN_ON, "Turn 15 degrees clockwise"),
                (90.0, sym::QUARTER, "Turn a quarter (90 degrees) clockwise"),
            ] {
                if widgets::button(ui, Icon::Drawn(symbol), false, tip).clicked() {
                    self.edit(|s, d| s.rotate(d, degrees.to_radians()));
                }
            }
        });
        let (join, part) = (self.selection.can_group(&self.drawing), self.selection.can_ungroup(&self.drawing));
        if join || part {
            heading(ui, "Group");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if join && widgets::button(ui, Icon::Drawn(sym::GROUP), false, &self.keymap.tip("Make the selected shapes one", Act::Group)).clicked() {
                    self.group();
                }
                if part && widgets::button(ui, Icon::Drawn(sym::UNGROUP), false, &self.keymap.tip("Take the group apart", Act::Ungroup)).clicked() {
                    self.ungroup();
                }
            });
        }
        let units = self.selection.unit_count(&self.drawing);
        if units >= 2 {
            heading(ui, "Align");
            let [left, right, top, bottom] = [(Act::AlignLeft, "left sides"), (Act::AlignRight, "right sides"), (Act::AlignTop, "tops"), (Act::AlignBottom, "bottoms")].map(|(act, side)| self.keymap.tip(&format!("Line up the {side}"), act));
            let rows: [&[(Align, sym::Symbol, &str)]; 3] = [
                &[(Align::Left, sym::LEFT, &left), (Align::Centre, sym::CENTRE, "Line up the middles, one above another"), (Align::Right, sym::RIGHT, &right)],
                &[(Align::Top, sym::TOP, &top), (Align::Middle, sym::MIDDLE, "Line up the middles, side by side"), (Align::Bottom, sym::BOTTOM, &bottom)],
                &[(Align::Across, sym::SPREAD_ACROSS, "Equal gaps from left to right"), (Align::Down, sym::SPREAD_DOWN, "Equal gaps from top to bottom")],
            ];
            for row in rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for &(how, symbol, tip) in row.iter().filter(|r| units >= r.0.needs()) {
                        if widgets::button(ui, Icon::Drawn(symbol), false, tip).clicked() {
                            self.align(how);
                        }
                    }
                });
            }
        }
        // these two show only when there is something for them to do
        let oval = self.selection.has_oval(&self.drawing);
        let bent = self.selection.has_bends(&self.drawing);
        let next = self.selection.switches_to(&self.drawing);
        if oval || bent || next.is_some() {
            ui.horizontal_wrapped(|ui| {
                // the button shows the kind the shapes would become
                if let Some(kind) = next {
                    let (icon, tip) = match kind {
                        Shape::Diamond => (Icon::Diamond, "Change to a diamond"),
                        Shape::Ellipse => (Icon::Ellipse, "Change to an ellipse"),
                        Shape::Arrow => (Icon::Arrow, "Change to an arrow"),
                        Shape::Line => (Icon::Line, "Change to a line"),
                        _ => (Icon::Rectangle, "Change to a rectangle"),
                    };
                    if widgets::button(ui, icon, false, &self.keymap.tip(tip, Act::SwitchShape)).clicked() {
                        self.edit(|s, d| s.switch_shape(d));
                    }
                }
                if oval && widgets::button(ui, Icon::Drawn(sym::CIRCLE), false, "Make selected ellipses round").clicked() {
                    self.edit(|s, d| s.make_circle(d));
                }
                if bent && widgets::button(ui, Icon::Drawn(sym::STRAIGHTEN), false, &self.keymap.tip("Remove every bend", Act::Straighten)).clicked() {
                    self.edit(|s, d| s.straighten(d));
                }
            });
        }
        if self.selection.editable_line(&self.drawing).is_some() {
            let editing = self.selection.editing_points(&self.drawing);
            let ways = [(false, Icon::Drawn(sym::MOVE), "Move: drag the line as a whole (Esc)"), (true, Icon::Drawn(sym::POINTS), "Edit points: choose points to move, delete or copy (Enter)")];
            if let Some(on) = widgets::choices(ui, "Line", editing, &ways) {
                if !self.busy() {
                    self.selection.edit_points(&self.drawing, on);
                }
            }
        }
        heading(ui, "Actions");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if widgets::button(ui, Icon::Duplicate, false, &self.keymap.tip("Copy the selected shapes", Act::Duplicate)).clicked() {
                self.duplicate();
            }
            if widgets::button(ui, Icon::Delete, false, "Delete the selected shapes (Del or Backspace)").clicked() {
                self.edit(|s, d| s.delete(d));
            }
            if let Some(linked) = self.sole().map(|e| !e.link.is_empty()) {
                if widgets::button(ui, Icon::Link, linked, &self.keymap.tip("Link", Act::Link)).clicked() {
                    self.ask_link();
                    ui.ctx().request_repaint();
                }
            }
            for (across, icon, tip) in [(true, Icon::FlipH, "Mirror left to right (Shift+H)"), (false, Icon::FlipV, "Mirror top to bottom (Shift+V)")] {
                if widgets::button(ui, icon, false, tip).clicked() {
                    self.flip(across);
                }
            }
        });
        if self.selection.elements(&self.drawing).any(|e| e.picture.is_some()) {
            heading(ui, "File");
            let tip = "Press and drag to another window: the picture stays where it is (or Ctrl+drag the picture)";
            let button = widgets::button(ui, Icon::Drawn(sym::FILE_OUT), false, tip).interact(egui::Sense::click_and_drag());
            if button.drag_started_by(egui::PointerButton::Primary) {
                self.drag_file();
                ui.ctx().request_repaint();
            } else if button.clicked() {
                self.files.note = "Press on the file button and drag it to another window".into();
            }
        }
        if self.can_convert() {
            heading(ui, "Vector");
            if ui.button("Convert to shapes").on_hover_text("Make each path of the SVG a shape that can be moved and recoloured").clicked() {
                self.convert_to_shapes();
            }
        }
        heading(ui, "Lock");
        if widgets::button(ui, Icon::Drawn(sym::LOCK), false, &format!("{}. Right-click it to unlock", self.keymap.tip("Keep it where it is: it cannot be picked or erased", Act::Lock))).clicked() {
            self.lock();
        }
        heading(ui, "Style");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if widgets::button(ui, Icon::CopyStyle, false, &self.keymap.tip("Copy this shape\u{2019}s style", Act::CopyStyle)).clicked() {
                self.copy_style();
            }
            if self.copied.style.is_some() && widgets::button(ui, Icon::PasteStyle, false, &self.keymap.tip("Paste the style onto the selected shapes", Act::PasteStyle)).clicked() {
                self.paste_style();
            }
        });
    }
}
