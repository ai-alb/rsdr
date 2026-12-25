//! Which key does what. The user may change it, so nothing else spells a key out.
//! Only the key types of `egui`, so it compiles on its own.

use eframe::egui::{Event, Key, Modifiers};

macro_rules! acts {
    ($($act:ident, $id:literal, $name:literal, $keys:literal;)*) => {
        /// Everything a key can be given to.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Act { $($act),* }

        /// In the order of `Act`: action, name in the database, name shown, keys at first.
        pub const ACTS: &[(Act, &str, &str, &str)] = &[$((Act::$act, $id, $name, $keys)),*];

        const COUNT: usize = [$(Act::$act),*].len();
    };
}

acts! {
    Hand, "hand", "Hand", "H";
    Select, "select", "Select", "V 1";
    Rectangle, "rectangle", "Rectangle", "R 2";
    Diamond, "diamond", "Diamond", "D 3";
    Ellipse, "ellipse", "Ellipse", "O 4";
    Frame, "frame", "Frame", "F";
    Arrow, "arrow", "Arrow (again: next type)", "A 5";
    Line, "line", "Line", "L 6";
    Pen, "pen", "Pen", "P 7";
    Text, "text", "Text", "T 8";
    Eraser, "eraser", "Eraser", "E 0";
    Note, "note", "Sticky note", "N";
    Bucket, "bucket", "Bucket fill", "B";
    Lasso, "lasso", "Lasso", "M";
    Laser, "laser", "Laser pointer", "K";
    EyeStroke, "eye_stroke", "Pick stroke colour", "Shift+S";
    EyeFill, "eye_fill", "Pick background colour", "I Shift+G";
    AutoShape, "auto_shape", "Draw to shape", "Shift+X";
    KeepTool, "keep_tool", "Keep the tool", "Q";
    ZoomIn, "zoom_in", "Zoom in", "Plus Ctrl+Plus";
    ZoomOut, "zoom_out", "Zoom out", "Minus Ctrl+Minus";
    Actual, "actual", "Zoom to 100 %", "Z Ctrl+0";
    Fit, "fit", "Show the whole drawing", "Shift+1";
    ShowChosen, "show_chosen", "Selection, up to 100 %", "Shift+2";
    FillChosen, "fill_chosen", "Selection, fill window", "Shift+3";
    Grid, "grid", "Grid", "G";
    ViewMode, "view_mode", "View mode (look only)", "Alt+R";
    ZenMode, "zen_mode", "Zen mode", "Alt+Z";
    Stats, "stats", "Stats", "Alt+Slash";
    Cards, "cards", "Toolbars auto-hide", "Tab";
    Find, "find", "Find text", "Ctrl+F";
    Undo, "undo", "Undo", "Ctrl+Z";
    Redo, "redo", "Redo", "Ctrl+Y Ctrl+Shift+Z";
    Duplicate, "duplicate", "Duplicate", "Ctrl+D";
    Delete, "delete", "Delete", "Delete Backspace";
    SelectAll, "select_all", "Select all", "Ctrl+A";
    CopyPicture, "copy_picture", "Copy as picture", "Shift+Alt+C";
    CopyStyle, "copy_style", "Copy style", "Ctrl+Alt+C";
    PasteStyle, "paste_style", "Paste style", "Ctrl+Alt+V";
    Link, "link", "Link", "Ctrl+K";
    Lock, "lock", "Lock", "Ctrl+Shift+L";
    Edit, "edit", "Type in box, edit points", "Enter";
    Straighten, "straighten", "Straighten", "S";
    SwitchShape, "switch_shape", "Change the kind of shape", "C";
    FullSize, "full_size", "Picture at 100 %", "Shift+O";
    ShareSize, "share_size", "Picture at 30 % of window", "Shift+P";
    ShowWhole, "show_whole", "Show whole picture (undo crop)", "Shift+C";
    Rotate, "rotate", "Rotate with the mouse (hold)", "W";
    Resize, "resize", "Resize with the mouse (hold)", "X";
    Lower, "lower", "Down one place", "OpenBracket";
    Raise, "raise", "Up one place", "CloseBracket";
    ToBack, "to_back", "To back", "";
    ToFront, "to_front", "To front", "";
    MirrorAcross, "mirror_across", "Mirror left to right", "Shift+H";
    MirrorDown, "mirror_down", "Mirror top to bottom", "Shift+V";
    Group, "group", "Group", "Ctrl+G";
    Ungroup, "ungroup", "Ungroup", "Ctrl+Shift+G";
    AlignLeft, "align_left", "Align left", "Ctrl+Shift+Left";
    AlignRight, "align_right", "Align right", "Ctrl+Shift+Right";
    AlignTop, "align_top", "Align top", "Ctrl+Shift+Up";
    AlignBottom, "align_bottom", "Align bottom", "Ctrl+Shift+Down";
    Library, "library", "Library", "Ctrl+Shift+Y";
    Open, "open", "Open / import", "Ctrl+O";
    Save, "save", "Save a copy", "Ctrl+S";
    Export, "export", "Export image", "Ctrl+Shift+E";
    Help, "help", "This window", "Questionmark F1";
    Palette, "palette", "Command palette", "Ctrl+Slash Ctrl+Shift+P";
    TextSmaller, "text_smaller", "Smaller letters", "Ctrl+Shift+Comma";
    TextLarger, "text_larger", "Larger letters", "Ctrl+Shift+Period";
    WrapFrame, "wrap_frame", "Wrap in frame", "";
    Fonts, "fonts", "Choose a font", "Shift+F";
    Picture, "picture", "Insert picture", "9";
    Theme, "theme", "Light / dark theme", "Shift+Alt+D";
    Snap, "snap", "Snapping on / off", "Alt+S";
}

/// A key with the modifiers held for it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Chord {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Chord {
    /// Keys which need `Shift` on one keyboard and not on another count the same on both.
    pub fn new(key: Key, ctrl: bool, mut shift: bool, alt: bool) -> Self {
        let key = match key {
            Key::Plus | Key::Equals => {
                shift = false;
                Key::Plus
            }
            Key::Questionmark => {
                shift = false;
                key
            }
            Key::Exclamationmark => {
                shift = true;
                Key::Num1
            }
            _ => key,
        };
        Self { key, ctrl, shift, alt }
    }

    pub fn of(key: Key, m: Modifiers) -> Self {
        Self::new(key, m.command || m.ctrl, m.shift, m.alt)
    }

    fn parse(text: &str) -> Option<Self> {
        let mut words = text.rsplit('+');
        let key = Key::from_name(words.next()?)?;
        let (mut ctrl, mut shift, mut alt) = (false, false, false);
        for word in words {
            match word {
                "Ctrl" => ctrl = true,
                "Shift" => shift = true,
                "Alt" => alt = true,
                _ => return None,
            }
        }
        Some(Self::new(key, ctrl, shift, alt))
    }

    /// One word for each key to hold or press.
    pub fn caps(&self) -> Vec<&'static str> {
        let key = match self.key {
            Key::Delete => "Del",
            Key::OpenBracket => "[",
            Key::CloseBracket => "]",
            Key::Plus => "+",
            Key::Minus => "\u{2212}",
            Key::Questionmark => "?",
            Key::ArrowLeft => "Left",
            Key::ArrowRight => "Right",
            Key::ArrowUp => "Up",
            Key::ArrowDown => "Down",
            other => other.symbol_or_name(),
        };
        let held = [(self.ctrl, "Ctrl"), (self.shift, "Shift"), (self.alt, "Alt")];
        held.into_iter().filter_map(|(on, word)| on.then_some(word)).chain([key]).collect()
    }

    pub fn label(&self) -> String {
        self.caps().join("+")
    }

    fn stored(&self) -> String {
        let held = [(self.ctrl, "Ctrl+"), (self.shift, "Shift+"), (self.alt, "Alt+")];
        held.into_iter().filter_map(|(on, word)| on.then_some(word)).chain([self.key.name()]).collect()
    }

    /// Why this cannot be given away, if it cannot.
    pub fn fixed(&self) -> Option<&'static str> {
        match self.key {
            Key::Escape => Some("Esc always cancels"),
            Key::Space => Some("Space always moves the view"),
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown if !(self.ctrl && self.shift) => Some("Arrows move shapes and follow links"),
            Key::PageUp | Key::PageDown if !(self.ctrl || self.alt) => Some("Page Up and Page Down move the view"),
            Key::C | Key::X | Key::V if self.ctrl && !self.alt => Some("Ctrl+C, X and V are the clipboard\u{2019}s"),
            _ => None,
        }
    }
}

/// The keys pressed, from the events of a frame.
pub fn pressed(events: &[Event]) -> Vec<Chord> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Key { key, pressed: true, modifiers, .. } => Some(Chord::of(*key, *modifiers)),
            _ => None,
        })
        .collect()
}

/// Up to two keys for each action.
pub type Keys = [Option<Chord>; 2];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Keymap {
    of: [Keys; COUNT],
}

fn parse_keys(text: &str) -> Keys {
    let mut chords = text.split_whitespace().filter_map(Chord::parse);
    [chords.next(), chords.next()]
}

fn at_first(act: Act) -> Keys {
    parse_keys(ACTS[act as usize].3)
}

impl Default for Keymap {
    fn default() -> Self {
        Self { of: std::array::from_fn(|i| parse_keys(ACTS[i].3)) }
    }
}

impl Keymap {
    pub fn keys(&self, act: Act) -> Keys {
        self.of[act as usize]
    }

    pub fn changed(&self, act: Act) -> bool {
        self.keys(act) != at_first(act)
    }

    /// The first key, for a menu; empty if there is none.
    pub fn label(&self, act: Act) -> String {
        self.keys(act)[0].map_or_else(String::new, |c| c.label())
    }

    /// `text` with the first key in brackets, for a hover tip.
    pub fn tip(&self, text: &str, act: Act) -> String {
        match self.keys(act)[0] {
            Some(c) => format!("{text} ({})", c.label()),
            None => text.to_string(),
        }
    }

    /// What `chord` does. A key the user chose wins over one that was there at first.
    pub fn act(&self, chord: Chord) -> Option<Act> {
        let holds = |act: &Act| self.keys(*act).contains(&Some(chord));
        let all = || ACTS.iter().map(|a| a.0);
        all().filter(|a| self.changed(*a)).find(holds).or_else(|| all().find(holds))
    }

    /// Give `chord` to `act` as its key number `slot`. Returns who had it before.
    pub fn give(&mut self, act: Act, slot: usize, chord: Chord) -> Option<Act> {
        let mut from = None;
        for (other, ..) in ACTS {
            let keys = &mut self.of[*other as usize];
            if *other != act && keys.contains(&Some(chord)) {
                from = Some(*other);
                keys.iter_mut().filter(|k| **k == Some(chord)).for_each(|k| *k = None);
                pack(keys);
            }
        }
        let keys = &mut self.of[act as usize];
        if let Some(twin) = keys.iter().position(|k| *k == Some(chord)) {
            keys[twin] = None;
        }
        keys[slot.min(1)] = Some(chord);
        pack(keys);
        from
    }

    pub fn remove(&mut self, act: Act, slot: usize) {
        let keys = &mut self.of[act as usize];
        keys[slot.min(1)] = None;
        pack(keys);
    }

    /// Back to the keys at first, taking them from whoever has them now.
    pub fn restore(&mut self, act: Act) {
        self.of[act as usize] = [None, None];
        for (slot, chord) in at_first(act).into_iter().enumerate() {
            if let Some(chord) = chord {
                self.give(act, slot, chord);
            }
        }
    }

    /// Only what differs from the start is kept, so a new action gets its key.
    pub fn stored(&self) -> String {
        let changed = ACTS.iter().filter(|a| self.changed(a.0));
        changed.map(|a| format!("{}={}", a.1, self.keys(a.0).iter().flatten().map(Chord::stored).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>().join(";")
    }

    pub fn from_stored(text: &str) -> Self {
        let mut map = Self::default();
        for (id, keys) in text.split(';').filter_map(|entry| entry.split_once('=')) {
            if let Some(a) = ACTS.iter().find(|a| a.1 == id) {
                map.of[a.0 as usize] = parse_keys(keys);
            }
        }
        map
    }
}

/// The first place is never empty while the second is taken.
fn pack(keys: &mut Keys) {
    if keys[0].is_none() {
        keys.swap(0, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_key_is_given_twice_at_first() {
        let map = Keymap::default();
        for (act, _, _, text) in ACTS {
            let keys = map.keys(*act);
            assert_eq!(keys.iter().flatten().count(), text.split_whitespace().count(), "{act:?}");
            for chord in keys.iter().flatten() {
                assert_eq!(map.act(*chord), Some(*act), "{chord:?}");
            }
        }
    }

    #[test]
    fn changes_come_back_from_storage() {
        let mut map = Keymap::default();
        let chord = Chord::new(Key::D, true, false, false);
        assert_eq!(map.give(Act::Undo, 0, chord), Some(Act::Duplicate));
        assert_eq!(Keymap::from_stored(&map.stored()), map);
        map.restore(Act::Duplicate);
        assert_eq!(map.act(chord), Some(Act::Duplicate));
    }
}
