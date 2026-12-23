//! Auto-hide: which sides of the window have their cards shown. No `egui` here, so it can be
//! tested on its own.

/// Sides of the window, as bits.
pub const TOP: u8 = 1;
pub const LEFT: u8 = 2;
pub const RIGHT: u8 = 4;
pub const BOTTOM: u8 = 8;

/// The pointer this close to a side opens it, in points.
const EDGE: f32 = 24.0;
/// An open side stays while the pointer is this close to one of its cards.
const NEAR: f32 = 14.0;

/// A rectangle as `[left, top, right, bottom]`.
pub type Area = [f32; 4];

fn near(a: Area, x: f32, y: f32) -> bool {
    x >= a[0] - NEAR && x <= a[2] + NEAR && y >= a[1] - NEAR && y <= a[3] + NEAR
}

/// The sides open now. `before`: those open last frame. `cards`: where the cards of the last frame
/// were and on which sides each belongs. `held`: a drag is under way, so nothing new opens.
pub fn open(before: u8, pointer: Option<(f32, f32)>, window: Area, cards: &[(u8, Area)], held: bool) -> u8 {
    let Some((x, y)) = pointer else { return 0 };
    if held {
        return before;
    }
    let mut sides = 0;
    for (side, at_edge) in [
        (TOP, y <= window[1] + EDGE),
        (LEFT, x <= window[0] + EDGE),
        (RIGHT, x >= window[2] - EDGE),
        (BOTTOM, y >= window[3] - EDGE),
    ] {
        let on_card = before & side != 0 && cards.iter().any(|&(s, a)| s & side != 0 && near(a, x, y));
        if at_edge || on_card {
            sides |= side;
        }
    }
    sides
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Area = [0.0, 0.0, 1000.0, 800.0];
    const TOOLS: (u8, Area) = (TOP, [300.0, 12.0, 700.0, 58.0]);
    const PANEL: (u8, Area) = (LEFT, [12.0, 62.0, 216.0, 600.0]);

    #[test]
    fn an_edge_opens_and_its_cards_keep_it() {
        assert_eq!(open(0, Some((500.0, 400.0)), WINDOW, &[], false), 0);
        assert_eq!(open(0, Some((500.0, 3.0)), WINDOW, &[], false), TOP);
        assert_eq!(open(TOP, Some((500.0, 50.0)), WINDOW, &[TOOLS], false), TOP);
        assert_eq!(open(TOP, Some((500.0, 200.0)), WINDOW, &[TOOLS], false), 0);
        assert_eq!(open(LEFT, Some((150.0, 300.0)), WINDOW, &[TOOLS, PANEL], false), LEFT);
        assert_eq!(open(0, Some((150.0, 300.0)), WINDOW, &[PANEL], false), 0);
        assert_eq!(open(0, Some((2.0, 2.0)), WINDOW, &[], false), TOP | LEFT);
        assert_eq!(open(0, Some((998.0, 798.0)), WINDOW, &[], false), RIGHT | BOTTOM);
    }

    #[test]
    fn a_drag_opens_nothing_and_leaving_closes() {
        assert_eq!(open(0, Some((500.0, 3.0)), WINDOW, &[], true), 0);
        assert_eq!(open(LEFT, Some((500.0, 3.0)), WINDOW, &[], true), LEFT);
        assert_eq!(open(TOP, None, WINDOW, &[TOOLS], false), 0);
    }
}
