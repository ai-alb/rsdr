//! Line icons of the menu and the export window, on a 24 x 24 grid with one line width. Drawn
//! here, so no icon font or picture file is needed. Only `egui`.

use eframe::egui::{self, Color32, Rect, Shape, Stroke};

#[derive(Clone, Copy)]
pub enum Glyph {
    Picture,
    Open,
    Save,
    Export,
    Folder,
    Sun,
    Moon,
    Grid,
    Map,
    Cards,
    Pointer,
    Magnet,
    Fit,
    Library,
}

type Line = Vec<(f32, f32)>;

/// Points of a circle round `centre` from the angle `from` to `to`, in degrees; 90 is down.
fn arc(centre: (f32, f32), radius: f32, from: f32, to: f32) -> Line {
    let steps = ((to - from).abs() / 12.0).ceil().max(1.0) as usize;
    (0..=steps)
        .map(|i| {
            let angle = (from + (to - from) * i as f32 / steps as f32).to_radians();
            (centre.0 + radius * angle.cos(), centre.1 + radius * angle.sin())
        })
        .collect()
}

/// The lines of an icon. A closed line repeats its first point.
fn lines(glyph: Glyph) -> Vec<Line> {
    match glyph {
        Glyph::Picture => vec![
            vec![(4.0, 5.0), (20.0, 5.0), (20.0, 19.0), (4.0, 19.0), (4.0, 5.0)],
            vec![(4.0, 16.0), (9.0, 11.0), (13.0, 15.0), (15.0, 13.0), (20.0, 18.0)],
            vec![(14.6, 9.0), (15.6, 9.0)],
        ],
        Glyph::Open => vec![vec![(12.0, 4.0), (12.0, 15.0)], vec![(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)], vec![(5.0, 20.0), (19.0, 20.0)]],
        Glyph::Save => vec![
            vec![(5.0, 4.0), (16.0, 4.0), (19.0, 7.0), (19.0, 20.0), (5.0, 20.0), (5.0, 4.0)],
            vec![(8.0, 4.0), (8.0, 9.0), (15.0, 9.0), (15.0, 4.0)],
            vec![(8.0, 20.0), (8.0, 14.0), (16.0, 14.0), (16.0, 20.0)],
        ],
        Glyph::Export => vec![
            vec![(13.0, 6.0), (4.0, 6.0), (4.0, 19.0), (20.0, 19.0), (20.0, 11.0)],
            vec![(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)],
            vec![(20.0, 4.0), (12.0, 12.0)],
        ],
        Glyph::Folder => vec![vec![(3.0, 7.0), (9.0, 7.0), (11.0, 9.0), (21.0, 9.0), (21.0, 19.0), (3.0, 19.0), (3.0, 7.0)]],
        Glyph::Sun => {
            let mut all = vec![arc((12.0, 12.0), 4.0, 0.0, 360.0)];
            for (from, to) in [((12.0, 2.0), (12.0, 4.0)), ((12.0, 20.0), (12.0, 22.0)), ((2.0, 12.0), (4.0, 12.0)), ((20.0, 12.0), (22.0, 12.0)), ((5.0, 5.0), (6.5, 6.5)), ((17.5, 17.5), (19.0, 19.0)), ((19.0, 5.0), (17.5, 6.5)), ((6.5, 17.5), (5.0, 19.0))] {
                all.push(vec![from, to]);
            }
            all
        }
        Glyph::Moon => {
            let mut outline = arc((12.35, 11.65), 8.0, -107.0, -343.0);
            outline.extend(arc((17.65, 6.35), 8.0, 73.0, 197.0));
            vec![outline]
        }
        Glyph::Grid => vec![
            vec![(4.0, 4.0), (20.0, 4.0), (20.0, 20.0), (4.0, 20.0), (4.0, 4.0)],
            vec![(4.0, 10.0), (20.0, 10.0)],
            vec![(4.0, 15.0), (20.0, 15.0)],
            vec![(10.0, 4.0), (10.0, 20.0)],
            vec![(15.0, 4.0), (15.0, 20.0)],
        ],
        Glyph::Map => vec![
            vec![(3.0, 6.0), (9.0, 4.0), (15.0, 6.0), (21.0, 4.0), (21.0, 18.0), (15.0, 20.0), (9.0, 18.0), (3.0, 20.0), (3.0, 6.0)],
            vec![(9.0, 4.0), (9.0, 18.0)],
            vec![(15.0, 6.0), (15.0, 20.0)],
        ],
        Glyph::Cards => vec![vec![(4.0, 5.0), (20.0, 5.0), (20.0, 19.0), (4.0, 19.0), (4.0, 5.0)], vec![(9.0, 5.0), (9.0, 19.0)]],
        Glyph::Pointer => vec![vec![(5.0, 3.0), (18.0, 11.0), (12.0, 12.0), (9.0, 18.0), (5.0, 3.0)]],
        // an open book, as on Excalidraw's library button
        Glyph::Library => vec![
            vec![(3.0, 19.0), (7.0, 17.0), (12.0, 19.0), (17.0, 17.0), (21.0, 19.0), (21.0, 6.0), (17.0, 4.0), (12.0, 6.0), (7.0, 4.0), (3.0, 6.0), (3.0, 19.0)],
            vec![(12.0, 6.0), (12.0, 19.0)],
        ],
        Glyph::Fit => vec![
            vec![(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)],
            vec![(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)],
            vec![(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)],
            vec![(9.0, 20.0), (4.0, 20.0), (4.0, 15.0)],
        ],
        Glyph::Magnet => {
            let mut outline = vec![(6.0, 4.0)];
            outline.extend(arc((12.0, 12.0), 6.0, 180.0, 0.0));
            outline.extend([(18.0, 4.0), (14.0, 4.0)]);
            outline.extend(arc((12.0, 12.0), 2.0, 0.0, 180.0));
            outline.extend([(10.0, 4.0), (6.0, 4.0)]);
            vec![outline, vec![(6.0, 8.0), (10.0, 8.0)], vec![(14.0, 8.0), (18.0, 8.0)]]
        }
    }
}

/// Draw `glyph` in the square `rect`.
pub fn paint(painter: &egui::Painter, rect: Rect, glyph: Glyph, color: Color32) {
    let unit = rect.width() / 24.0;
    for line in lines(glyph) {
        let points = line.into_iter().map(|(x, y)| rect.min + egui::vec2(x, y) * unit).collect();
        painter.add(Shape::line(points, Stroke::new((1.6 * unit).max(1.1), color)));
    }
}
