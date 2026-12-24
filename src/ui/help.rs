//! The window with every key and drag (`?` or `F1`). Keep it in step with `keys.rs`.

use eframe::egui::{self, pos2, vec2, Rect, Sense};

use super::sheet;
use super::widgets::{self, colors};
use crate::app::App;

type Group = (&'static str, &'static [(&'static str, &'static str)]);

/// Three columns of groups.
const COLUMNS: [&[Group]; 3] = [
    &[
        ("Tools", &[
            ("Select", "V  1"), ("Hand", "H"), ("Rectangle", "R  2"), ("Diamond", "D  3"), ("Ellipse", "O  4"),
            ("Arrow (again: next type)", "A  5"), ("Line", "L  6"), ("Pen", "P  7"), ("Text", "T  8"), ("Eraser", "E  0"),
            ("Keep the tool", "Q"),
        ]),
        ("View", &[
            ("Move the view", "Space+drag"), ("Zoom", "+  \u{2212}"), ("100 %", "Z  Ctrl+0"), ("Whole drawing", "Shift+1"),
            ("Selection, up to 100 %", "Shift+2"), ("Selection, fill window", "Shift+3"), ("Grid", "G"),
            ("Cards auto-hide", "Tab"), ("Find text", "Ctrl+F"),
        ]),
    ],
    &[
        ("Edit", &[
            ("Undo", "Ctrl+Z"), ("Redo", "Ctrl+Y"), ("Cut, copy, paste", "Ctrl+X C V"), ("Duplicate", "Ctrl+D"),
            ("Copy as picture", "Shift+Alt+C"),
            ("Delete", "Del"), ("Select all", "Ctrl+A"), ("Copy style", "Ctrl+Alt+C"), ("Paste style", "Ctrl+Alt+V"),
            ("Link", "Ctrl+K"), ("Lock", "Ctrl+Shift+L"),
        ]),
        ("Arrange", &[
            ("Nudge (Shift: 10)", "Arrows"), ("Down, up one place", "[  ]"), ("Mirror", "Shift+H  V"),
            ("Group, ungroup", "Ctrl+G  Ctrl+Shift+G"), ("Align", "Ctrl+Shift+arrows"), ("Rotate with the mouse", "hold W"),
        ]),
    ],
    &[
        ("Shapes and lines", &[
            ("Type in box, edit points", "Enter"), ("Straighten", "S"), ("Picture at 100 %", "Shift+O"),
            ("Add linked box", "Ctrl+arrows"), ("Follow links", "Alt+arrows"), ("15\u{b0} steps, equal sides", "Shift+drag"),
            ("Flip snapping, unattached", "Ctrl+drag"), ("Fix arrow end on spot", "Alt+drag"),
        ]),
        ("Files", &[
            ("Open / import", "Ctrl+O"), ("Save a copy", "Ctrl+S"), ("Export image", "Ctrl+Shift+E"),
            ("This window", "?  F1"),
        ]),
    ],
];
const COLUMN: f32 = 270.0;
const GAP: f32 = 24.0;

impl App {
    /// Once a frame, over everything else.
    pub(crate) fn help_window(&mut self, ctx: &egui::Context) {
        if !self.chrome.help {
            return;
        }
        let dark = self.dark;
        let screen = ctx.content_rect();
        let mut close = false;
        let frame = sheet::frame(dark, egui::Margin::symmetric(24, 20));
        let modal = egui::Modal::new(egui::Id::unique("help")).frame(frame).show(ctx, |ui| {
            let p = colors(dark);
            let width = (3.0 * COLUMN + 2.0 * GAP).min(screen.width() - 96.0);
            ui.set_width(width);
            let (top, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
            ui.painter().text(top.left_center(), egui::Align2::LEFT_CENTER, "Keyboard shortcuts", egui::FontId::proportional(20.0), p.accent);
            let cross = Rect::from_min_size(pos2(top.right() - 32.0, top.top()), vec2(32.0, 32.0));
            ui.painter().rect_filled(cross, 8.0, p.button);
            close |= widgets::cross_at(ui, cross, "Close (Esc)").clicked();
            // a small window scrolls
            egui::ScrollArea::both().max_height((screen.height() - 140.0).max(120.0)).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for column in COLUMNS {
                        ui.vertical(|ui| {
                            ui.set_width(COLUMN);
                            for &(name, rows) in column {
                                widgets::heading(ui, name);
                                for &(what, keys) in rows {
                                    let (row, _) = ui.allocate_exact_size(vec2(COLUMN, 18.0), Sense::hover());
                                    ui.painter().text(row.left_center(), egui::Align2::LEFT_CENTER, what, egui::FontId::proportional(13.0), p.text);
                                    ui.painter().text(row.right_center(), egui::Align2::RIGHT_CENTER, keys, egui::FontId::proportional(12.0), p.faint);
                                }
                            }
                        });
                    }
                });
            });
        });
        if close || modal.should_close() {
            self.chrome.help = false;
            ctx.request_repaint();
        }
    }
}
