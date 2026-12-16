//! Key and mouse bindings, changed in the CONTROLS settings tab and saved with the other
//! settings. Every action can be bound to any key or mouse button (or nothing).
//! Touch controls on phones are not affected.

use macroquad::prelude::{is_key_down, is_key_pressed, is_mouse_button_down, is_mouse_button_pressed, KeyCode, MouseButton};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bind {
    None,
    Key(KeyCode),
    Mouse(MouseButton),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Forward,
    Back,
    Left,
    Right,
    Jump,
    Sneak,
    Break,
    Use,
    Pick,
    Inventory,
    Drop,
    Slot1,
    Slot2,
    Slot3,
    Slot4,
    Slot5,
    Slot6,
    PrevItem,
    NextItem,
    Pause,
    Settings,
    Cheats,
    Fly,
    Noclip,
    Scaffold,
    Rainbow,
    Debug,
    LookUp,
    LookDown,
    LookLeft,
    LookRight,
    Chat,
    View,
}

pub const ACTIONS: [Action; 33] = [
    Action::Forward,
    Action::Back,
    Action::Left,
    Action::Right,
    Action::Jump,
    Action::Sneak,
    Action::Break,
    Action::Use,
    Action::Pick,
    Action::Inventory,
    Action::Drop,
    Action::Slot1,
    Action::Slot2,
    Action::Slot3,
    Action::Slot4,
    Action::Slot5,
    Action::Slot6,
    Action::PrevItem,
    Action::NextItem,
    Action::Pause,
    Action::Settings,
    Action::Cheats,
    Action::Fly,
    Action::Noclip,
    Action::Scaffold,
    Action::Rainbow,
    Action::Debug,
    Action::LookUp,
    Action::LookDown,
    Action::LookLeft,
    Action::LookRight,
    Action::Chat,
    Action::View,
];

impl Action {
    pub fn index(self) -> usize {
        ACTIONS.iter().position(|a| *a == self).unwrap()
    }

    pub fn name(self) -> &'static str {
        match self {
            Action::Forward => "WALK FORWARD",
            Action::Back => "WALK BACK",
            Action::Left => "STRAFE LEFT",
            Action::Right => "STRAFE RIGHT",
            Action::Jump => "JUMP / SWIM UP",
            Action::Sneak => "SNEAK / GET OUT",
            Action::Break => "BREAK / ATTACK",
            Action::Use => "USE / PLACE",
            Action::Pick => "PICK BLOCK",
            Action::Inventory => "INVENTORY",
            Action::Drop => "DROP ITEM",
            Action::Slot1 => "HOTBAR 1",
            Action::Slot2 => "HOTBAR 2",
            Action::Slot3 => "HOTBAR 3",
            Action::Slot4 => "HOTBAR 4",
            Action::Slot5 => "HOTBAR 5",
            Action::Slot6 => "HOTBAR 6",
            Action::PrevItem => "PREVIOUS ITEM",
            Action::NextItem => "NEXT ITEM",
            Action::Pause => "PAUSE",
            Action::Settings => "SETTINGS",
            Action::Cheats => "CHEATS MENU",
            Action::Fly => "FLY",
            Action::Noclip => "NOCLIP",
            Action::Scaffold => "SCAFFOLD",
            Action::Rainbow => "RAINBOW UI",
            Action::Debug => "DEBUG INFO",
            Action::LookUp => "LOOK UP",
            Action::LookDown => "LOOK DOWN",
            Action::LookLeft => "LOOK LEFT",
            Action::LookRight => "LOOK RIGHT",
            Action::Chat => "CHAT (ONLINE)",
            Action::View => "CHANGE CAMERA",
        }
    }

    /// Name in the settings file.
    fn key(self) -> String {
        format!("{self:?}").to_lowercase()
    }

    fn default_bind(self) -> Bind {
        use KeyCode::*;
        Bind::Key(match self {
            Action::Forward => W,
            Action::Back => S,
            Action::Left => A,
            Action::Right => D,
            Action::Jump => Space,
            Action::Sneak => LeftShift,
            Action::Break => return Bind::Mouse(MouseButton::Left),
            Action::Use => return Bind::Mouse(MouseButton::Right),
            Action::Pick => return Bind::Mouse(MouseButton::Middle),
            Action::Inventory => B,
            Action::Drop => X,
            Action::Slot1 => Key1,
            Action::Slot2 => Key2,
            Action::Slot3 => Key3,
            Action::Slot4 => Key4,
            Action::Slot5 => Key5,
            Action::Slot6 => Key6,
            Action::PrevItem => LeftBracket,
            Action::NextItem => RightBracket,
            Action::Pause => Escape,
            Action::Settings => Tab,
            Action::Cheats => H,
            Action::Fly => F,
            Action::Noclip => N,
            Action::Scaffold => G,
            Action::Rainbow => R,
            Action::Debug => F3,
            Action::LookUp => Up,
            Action::LookDown => Down,
            Action::LookLeft => Left,
            Action::LookRight => Right,
            Action::Chat => T,
            Action::View => V,
        })
    }
}

/// Every key that can be bound: code, name in the settings file, name on screen.
const KEYS: &[(KeyCode, &str, &str)] = &[
    (KeyCode::Space, "space", "SPACE"),
    (KeyCode::Apostrophe, "apostrophe", "'"),
    (KeyCode::Comma, "comma", ","),
    (KeyCode::Minus, "minus", "-"),
    (KeyCode::Period, "period", "."),
    (KeyCode::Slash, "slash", "/"),
    (KeyCode::Key0, "key0", "0"),
    (KeyCode::Key1, "key1", "1"),
    (KeyCode::Key2, "key2", "2"),
    (KeyCode::Key3, "key3", "3"),
    (KeyCode::Key4, "key4", "4"),
    (KeyCode::Key5, "key5", "5"),
    (KeyCode::Key6, "key6", "6"),
    (KeyCode::Key7, "key7", "7"),
    (KeyCode::Key8, "key8", "8"),
    (KeyCode::Key9, "key9", "9"),
    (KeyCode::Semicolon, "semicolon", ";"),
    (KeyCode::Equal, "equal", "="),
    (KeyCode::A, "a", "A"),
    (KeyCode::B, "b", "B"),
    (KeyCode::C, "c", "C"),
    (KeyCode::D, "d", "D"),
    (KeyCode::E, "e", "E"),
    (KeyCode::F, "f", "F"),
    (KeyCode::G, "g", "G"),
    (KeyCode::H, "h", "H"),
    (KeyCode::I, "i", "I"),
    (KeyCode::J, "j", "J"),
    (KeyCode::K, "k", "K"),
    (KeyCode::L, "l", "L"),
    (KeyCode::M, "m", "M"),
    (KeyCode::N, "n", "N"),
    (KeyCode::O, "o", "O"),
    (KeyCode::P, "p", "P"),
    (KeyCode::Q, "q", "Q"),
    (KeyCode::R, "r", "R"),
    (KeyCode::S, "s", "S"),
    (KeyCode::T, "t", "T"),
    (KeyCode::U, "u", "U"),
    (KeyCode::V, "v", "V"),
    (KeyCode::W, "w", "W"),
    (KeyCode::X, "x", "X"),
    (KeyCode::Y, "y", "Y"),
    (KeyCode::Z, "z", "Z"),
    (KeyCode::LeftBracket, "leftbracket", "["),
    (KeyCode::Backslash, "backslash", "\\"),
    (KeyCode::RightBracket, "rightbracket", "]"),
    (KeyCode::GraveAccent, "graveaccent", "`"),
    (KeyCode::Escape, "escape", "ESCAPE"),
    (KeyCode::Enter, "enter", "ENTER"),
    (KeyCode::Tab, "tab", "TAB"),
    (KeyCode::Backspace, "backspace", "BACKSPACE"),
    (KeyCode::Insert, "insert", "INSERT"),
    (KeyCode::Delete, "delete", "DELETE"),
    (KeyCode::Right, "right", "RIGHT ARROW"),
    (KeyCode::Left, "left", "LEFT ARROW"),
    (KeyCode::Down, "down", "DOWN ARROW"),
    (KeyCode::Up, "up", "UP ARROW"),
    (KeyCode::PageUp, "pageup", "PAGE UP"),
    (KeyCode::PageDown, "pagedown", "PAGE DOWN"),
    (KeyCode::Home, "home", "HOME"),
    (KeyCode::End, "end", "END"),
    (KeyCode::CapsLock, "capslock", "CAPS LOCK"),
    (KeyCode::ScrollLock, "scrolllock", "SCROLL LOCK"),
    (KeyCode::NumLock, "numlock", "NUM LOCK"),
    (KeyCode::PrintScreen, "printscreen", "PRINT SCREEN"),
    (KeyCode::Pause, "pause", "PAUSE"),
    (KeyCode::F1, "f1", "F1"),
    (KeyCode::F2, "f2", "F2"),
    (KeyCode::F3, "f3", "F3"),
    (KeyCode::F4, "f4", "F4"),
    (KeyCode::F5, "f5", "F5"),
    (KeyCode::F6, "f6", "F6"),
    (KeyCode::F7, "f7", "F7"),
    (KeyCode::F8, "f8", "F8"),
    (KeyCode::F9, "f9", "F9"),
    (KeyCode::F10, "f10", "F10"),
    (KeyCode::F11, "f11", "F11"),
    (KeyCode::F12, "f12", "F12"),
    (KeyCode::F13, "f13", "F13"),
    (KeyCode::F14, "f14", "F14"),
    (KeyCode::F15, "f15", "F15"),
    (KeyCode::F16, "f16", "F16"),
    (KeyCode::F17, "f17", "F17"),
    (KeyCode::F18, "f18", "F18"),
    (KeyCode::F19, "f19", "F19"),
    (KeyCode::F20, "f20", "F20"),
    (KeyCode::F21, "f21", "F21"),
    (KeyCode::F22, "f22", "F22"),
    (KeyCode::F23, "f23", "F23"),
    (KeyCode::F24, "f24", "F24"),
    (KeyCode::F25, "f25", "F25"),
    (KeyCode::Kp0, "kp0", "NUMPAD 0"),
    (KeyCode::Kp1, "kp1", "NUMPAD 1"),
    (KeyCode::Kp2, "kp2", "NUMPAD 2"),
    (KeyCode::Kp3, "kp3", "NUMPAD 3"),
    (KeyCode::Kp4, "kp4", "NUMPAD 4"),
    (KeyCode::Kp5, "kp5", "NUMPAD 5"),
    (KeyCode::Kp6, "kp6", "NUMPAD 6"),
    (KeyCode::Kp7, "kp7", "NUMPAD 7"),
    (KeyCode::Kp8, "kp8", "NUMPAD 8"),
    (KeyCode::Kp9, "kp9", "NUMPAD 9"),
    (KeyCode::KpDecimal, "kpdecimal", "NUMPAD DECIMAL"),
    (KeyCode::KpDivide, "kpdivide", "NUMPAD DIVIDE"),
    (KeyCode::KpMultiply, "kpmultiply", "NUMPAD MULTIPLY"),
    (KeyCode::KpSubtract, "kpsubtract", "NUMPAD SUBTRACT"),
    (KeyCode::KpAdd, "kpadd", "NUMPAD ADD"),
    (KeyCode::KpEnter, "kpenter", "NUMPAD ENTER"),
    (KeyCode::KpEqual, "kpequal", "NUMPAD EQUAL"),
    (KeyCode::LeftShift, "leftshift", "LEFT SHIFT"),
    (KeyCode::LeftControl, "leftcontrol", "LEFT CTRL"),
    (KeyCode::LeftAlt, "leftalt", "LEFT ALT"),
    (KeyCode::LeftSuper, "leftsuper", "LEFT SUPER"),
    (KeyCode::RightShift, "rightshift", "RIGHT SHIFT"),
    (KeyCode::RightControl, "rightcontrol", "RIGHT CTRL"),
    (KeyCode::RightAlt, "rightalt", "RIGHT ALT"),
    (KeyCode::RightSuper, "rightsuper", "RIGHT SUPER"),
    (KeyCode::Menu, "menu", "MENU"),
];

const BUTTONS: [(MouseButton, &str, &str); 3] =
    [(MouseButton::Left, "left", "LEFT CLICK"), (MouseButton::Right, "right", "RIGHT CLICK"), (MouseButton::Middle, "middle", "MIDDLE CLICK")];

impl Bind {
    pub fn label(self) -> &'static str {
        match self {
            Bind::None => "NOT BOUND",
            Bind::Key(k) => KEYS.iter().find(|e| e.0 == k).map_or("?", |e| e.2),
            Bind::Mouse(b) => BUTTONS.iter().find(|e| e.0 == b).map_or("?", |e| e.2),
        }
    }

    fn to_text(self) -> String {
        match self {
            Bind::None => "none".into(),
            Bind::Key(k) => format!("key:{}", KEYS.iter().find(|e| e.0 == k).map_or("none", |e| e.1)),
            Bind::Mouse(b) => format!("mouse:{}", BUTTONS.iter().find(|e| e.0 == b).map_or("none", |e| e.1)),
        }
    }

    fn from_text(t: &str) -> Option<Bind> {
        if t == "none" {
            return Some(Bind::None);
        }
        if let Some(k) = t.strip_prefix("key:") {
            return KEYS.iter().find(|e| e.1 == k).map(|e| Bind::Key(e.0));
        }
        let b = t.strip_prefix("mouse:")?;
        BUTTONS.iter().find(|e| e.1 == b).map(|e| Bind::Mouse(e.0))
    }
}

/// What each action is bound to, in `ACTIONS` order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Binds(pub [Bind; ACTIONS.len()]);

impl Default for Binds {
    fn default() -> Self {
        Binds(ACTIONS.map(|a| a.default_bind()))
    }
}

/// Mouse buttons only count while the mouse steers the camera: in menus a click is a tap.
pub struct Input {
    pub mouse: bool,
}

impl Binds {
    pub fn get(&self, a: Action) -> Bind {
        self.0[a.index()]
    }

    /// Binds `a`; anything else bound the same way is left unbound, so one press never
    /// does two things.
    pub fn set(&mut self, a: Action, b: Bind) {
        if b != Bind::None {
            for x in self.0.iter_mut() {
                if *x == b {
                    *x = Bind::None;
                }
            }
        }
        self.0[a.index()] = b;
    }

    pub fn down(&self, a: Action, input: &Input) -> bool {
        match self.get(a) {
            Bind::None => false,
            Bind::Key(k) => is_key_down(k),
            Bind::Mouse(b) => input.mouse && is_mouse_button_down(b),
        }
    }

    pub fn pressed(&self, a: Action, input: &Input) -> bool {
        match self.get(a) {
            Bind::None => false,
            Bind::Key(k) => is_key_pressed(k),
            Bind::Mouse(b) => input.mouse && is_mouse_button_pressed(b),
        }
    }

    /// `name=bind` lines for the settings file.
    pub fn to_text(&self) -> String {
        ACTIONS.iter().map(|a| format!("bind_{}={}\n", a.key(), self.get(*a).to_text())).collect()
    }

    /// Reads one settings line; false if it is not a binding.
    pub fn read(&mut self, key: &str, value: &str) -> bool {
        let Some(name) = key.strip_prefix("bind_") else { return false };
        // What the CHEATS menu's binding was saved as before 1.3.0.
        let name = if name == "hax" { "cheats" } else { name };
        if let (Some(a), Some(b)) = (ACTIONS.iter().find(|a| a.key() == name), Bind::from_text(value)) {
            self.0[a.index()] = b;
        }
        true
    }
}

/// The first key or mouse button pressed this frame, for binding it.
pub fn any_pressed() -> Option<Bind> {
    for (b, _, _) in BUTTONS {
        if is_mouse_button_pressed(b) {
            return Some(Bind::Mouse(b));
        }
    }
    KEYS.iter().find(|e| is_key_pressed(e.0)).map(|e| Bind::Key(e.0))
}

/// Whether anything is held, so a binding waits for the click that started it to end.
pub fn anything_down() -> bool {
    BUTTONS.iter().any(|b| is_mouse_button_down(b.0)) || KEYS.iter().any(|e| is_key_down(e.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binds_save_and_load_and_never_double_up() {
        let mut b = Binds::default();
        assert_eq!(b.get(Action::Break), Bind::Mouse(MouseButton::Left));
        b.set(Action::Jump, Bind::Key(KeyCode::W));
        assert_eq!(b.get(Action::Forward), Bind::None, "W moved to jump");
        b.set(Action::Use, Bind::Mouse(MouseButton::Middle));
        b.set(Action::Drop, Bind::Key(KeyCode::Kp5));
        let mut back = Binds::default();
        for line in b.to_text().lines() {
            let (k, v) = line.split_once('=').unwrap();
            assert!(back.read(k, v));
        }
        assert_eq!(back, b);
        assert!(!back.read("fov", "70"));
        // Every key has a name and names are unique.
        let mut names: Vec<_> = KEYS.iter().map(|k| k.1).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), KEYS.len());
        // Defaults have no two actions on one button.
        let d = Binds::default();
        for (i, x) in d.0.iter().enumerate() {
            assert!(d.0.iter().skip(i + 1).all(|y| y != x), "{x:?}");
        }
    }
}
