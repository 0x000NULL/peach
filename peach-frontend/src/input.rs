//! Keyboard (minifb) and gamepads (gilrs) -> the Saturn's two control ports; the gamepads
//! themselves are `basket_app::pads` (two ports, `Ports::Assigned`: pads pinned by
//! `gamepad_ports` first, the rest in connection order). The keyboard drives player 1 only;
//! player 2 is gamepad 2.
//!
//! Each port holds what Settings › Controls names for it ([`PadType`]): the Saturn control pad,
//! the analog device (the SMPC's, ST-169 Table 3.11: a stick and the right analog trigger), or
//! nothing. Port 1 is plugged in whenever its type is not None (the keyboard drives it); port 2
//! while its type is not None and a pad is assigned to it ([`PadWatch`]).
//!
//! [`SATURN_BUTTONS`] describes the buttons to the generic input code in the SMPC's own bits
//! (`peach_core::smpc::pad`, 1 = pressed): A B C X Y Z L R START and the D-pad. The live layouts
//! are `ui::input::KeyMap` and `ui::input::PadMap`; the tables here are their defaults.
//!
//! The Saturn pad: a gamepad's left stick folds into the D-pad (basket-app's fold), the keyboard's
//! arrows are the D-pad. The analog device: a gamepad's left stick is the analog stick (the fold is taken
//! out again: the stick is its own input) and its D-pad the D-pad; on the keyboard the arrows push
//! the stick instead (all the way; half way while Left Shift is held). The right analog trigger is
//! the analog device's Z axis; it comes from [`PadWatch`]'s own gilrs handle (basket v0.6.0's
//! `Gamepads::axes` has the two sticks only), never from basket's buttons, so nothing counts
//! twice. The digital L and R are basket's buttons (by default the triggers past gilrs's press
//! point, their click); a digital R from any source reads the Z axis fully down.

use crate::ui::input::{ButtonSet, KeyMap, MenuRoles, PadMap};
use basket_app::pads::{STICK_DEADZONE, stick_to_dpad};
use gilrs::Button;
use minifb::Key;
use peach_core::smpc::pad;

pub const A: u16 = pad::A;
pub const B: u16 = pad::B;
pub const C: u16 = pad::C;
pub const X: u16 = pad::X;
pub const Y: u16 = pad::Y;
pub const Z: u16 = pad::Z;
pub const L: u16 = pad::L;
pub const R: u16 = pad::R;
pub const START: u16 = pad::START;
pub const UP: u16 = pad::UP;
pub const DOWN: u16 = pad::DOWN;
pub const LEFT: u16 = pad::LEFT;
pub const RIGHT: u16 = pad::RIGHT;

/// Every button bit of the pad (what reaches `Smpc::pads`).
pub const ALL: u16 = A | B | C | X | Y | Z | L | R | START | UP | DOWN | LEFT | RIGHT;
/// The D-pad.
pub const DPAD: u16 = UP | DOWN | LEFT | RIGHT;

/// The names the settings file uses.
pub const NAMES: [&str; 13] = ["A", "B", "C", "X", "Y", "Z", "L", "R", "START", "UP", "DOWN", "LEFT", "RIGHT"];

/// The console's buttons and the ones the menus use: B confirms, C backs out (Plum's: South and
/// the X key confirm, as on the other fruits), L and R turn pages, START starts.
pub const SATURN_BUTTONS: ButtonSet = ButtonSet {
    names: &NAMES,
    bits: &[A, B, C, X, Y, Z, L, R, START, UP, DOWN, LEFT, RIGHT],
    roles: MenuRoles { up: UP, down: DOWN, left: LEFT, right: RIGHT, confirm: B, back: C, prev_page: L, next_page: R, start: START },
};

/// The button bit of a button name, as the generic code wants it.
pub fn bit(name: &str) -> u16 {
    NAMES.iter().position(|n| n.eq_ignore_ascii_case(name)).map(|i| SATURN_BUTTONS.bits[i]).unwrap_or(0)
}

/// What a keycap or a settings row calls a button: the letter on the Saturn pad.
pub fn label(bit: u16) -> &'static str {
    SATURN_BUTTONS.bits.iter().position(|b| *b == bit).map(|i| NAMES[i]).unwrap_or("?")
}

pub fn default_keymap() -> KeyMap {
    KeyMap::new(SATURN_BUTTONS, KEYBOARD_MAP)
}

pub fn default_padmap() -> PadMap {
    PadMap::new(SATURN_BUTTONS, GAMEPAD_MAP)
}

/// Default keyboard layout, Plum's (the two Sega fruits agree; 2026-10-21): the pad's
/// rows as they sit, the lower row A B C on Z X C, the upper row X Y Z on A S D; confirm and back
/// are B and C, so X confirms as on the other fruits; Q / W = L / R; Enter = START; the arrows
/// the D-pad.
pub const KEYBOARD_MAP: &[(Key, u16)] = &[
    (Key::Z, A),
    (Key::X, B),
    (Key::C, C),
    (Key::A, X),
    (Key::S, Y),
    (Key::D, Z),
    (Key::Q, L),
    (Key::W, R),
    (Key::Enter, START),
    (Key::Up, UP),
    (Key::Down, DOWN),
    (Key::Left, LEFT),
    (Key::Right, RIGHT),
];

/// Default gamepad layout by position, Plum's and CORE-ABI v1.8's (docs/ffi-v1.8.md): the lower
/// row A B C on West, South and East, the upper row X Y Z on the left bumper, North and the right
/// bumper, L and R on the triggers.
pub const GAMEPAD_MAP: &[(Button, u16)] = &[
    (Button::West, A),
    (Button::South, B),
    (Button::East, C),
    (Button::LeftTrigger, X),
    (Button::North, Y),
    (Button::RightTrigger, Z),
    (Button::LeftTrigger2, L),
    (Button::RightTrigger2, R),
    (Button::Start, START),
    (Button::DPadUp, UP),
    (Button::DPadDown, DOWN),
    (Button::DPadLeft, LEFT),
    (Button::DPadRight, RIGHT),
];

/// What is plugged into a control port (Settings › Controls; the settings file's
/// `pad_types = ["saturn", "3d"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PadType {
    /// The Saturn control pad: digital only.
    #[default]
    Saturn,
    /// The SMPC's analog device (ST-169 Table 3.11, ID 15h; shown as "Analog device"): the
    /// buttons, a stick and the right analog trigger.
    // the settings files' name since M4, kept so saved settings still load
    #[serde(rename = "3d")]
    ThreeD,
    /// Nothing in the port.
    None,
}

impl PadType {
    pub const ALL: [PadType; 3] = [PadType::Saturn, PadType::ThreeD, PadType::None];

    /// What Settings shows.
    pub fn label(self) -> &'static str {
        match self {
            PadType::Saturn => "Saturn pad",
            PadType::ThreeD => "Analog device",
            PadType::None => "None",
        }
    }
}

/// How long Z+START must be held to open the pause menu from a pad.
pub const PAD_PAUSE_HOLD: std::time::Duration = std::time::Duration::from_secs(1);

/// The controller route to the pause menu (the Fruit Basket couch convention): the Guide button,
/// or Z+START held for [`PAD_PAUSE_HOLD`] (the Saturn has no SELECT, and A+B+C+START is the
/// games' own soft reset). The hold fires once; both buttons must be released before it can fire
/// again. The game still sees them.
#[derive(Debug, Default)]
pub struct PadPause {
    held_since: Option<std::time::Instant>,
    fired: bool,
}

impl PadPause {
    /// `pad_pressed`: pad buttons that went down this frame; `mask`: the buttons held now. True
    /// when the pause menu should toggle.
    pub fn update(&mut self, pad_pressed: &[Button], mask: u16, now: std::time::Instant) -> bool {
        let combo = Z | START;
        let mut toggle = pad_pressed.contains(&Button::Mode);
        if mask & combo == combo {
            let since = *self.held_since.get_or_insert(now);
            if !self.fired && now.duration_since(since) >= PAD_PAUSE_HOLD {
                self.fired = true;
                toggle = true;
            }
        } else {
            self.held_since = None;
            self.fired = false;
        }
        toggle
    }
}

/// The stick's full reach about the centre (128): 1..255.
pub const STICK_MAX: f32 = 127.0;
/// A gamepad stick inside this radius (of 1) reads as centred.
pub const STICK_CENTRE: f32 = 0.12;
/// The analog trigger fully down.
pub const TRIGGER_MAX: u8 = 255;
/// A trigger pulled less than this (of 1) reads released.
pub const TRIGGER_REST: f32 = 0.05;

/// One gamepad stick (`Gamepads::axes` order and range: -32768..32767, Y positive down) as the
/// analog device's push from the centre (x right, y down, +-127): a round dead zone, the rest scaled to
/// the full reach.
pub fn stick(x: i16, y: i16) -> (i8, i8) {
    let (x, y) = (x as f32 / 32767.0, y as f32 / 32767.0);
    let r = (x * x + y * y).sqrt();
    if r <= STICK_CENTRE {
        return (0, 0);
    }
    let k = ((r - STICK_CENTRE) / (1.0 - STICK_CENTRE)).min(1.0) / r * STICK_MAX;
    ((x * k).round().clamp(-127.0, 127.0) as i8, (y * k).round().clamp(-127.0, 127.0) as i8)
}

/// A trigger's pull (0 released .. 1 fully down) as the analog value, 0..[`TRIGGER_MAX`].
pub fn trigger(v: f32) -> u8 {
    if v.is_nan() || v < TRIGGER_REST {
        return 0;
    }
    (v.min(1.0) * TRIGGER_MAX as f32).round() as u8
}

/// The D-pad bits as a stick push (`reach` in each axis; opposites cancel), y down.
fn keys_stick(k: u16, reach: i8) -> (i8, i8) {
    let axis = |neg: u16, pos: u16| match (k & neg != 0, k & pos != 0) {
        (false, true) => reach,
        (true, false) => -reach,
        _ => 0,
    };
    (axis(LEFT, RIGHT), axis(UP, DOWN))
}

/// One controller as the host holds it: the buttons ([`ALL`]), the analog device's stick (x right,
/// y down, +-127 about the centre) and its right trigger (0..255).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadIn {
    pub buttons: u16,
    pub stick: (i8, i8),
    pub trigger: u8,
}

impl PadIn {
    /// The SMPC's analog axes (`Smpc::analog`): X and Y 0 at the upper left, Z the trigger.
    pub fn analog(&self) -> [u8; 3] {
        let axis = |v: i8| (128 + v as i32).clamp(0, 255) as u8;
        [axis(self.stick.0), axis(self.stick.1), self.trigger]
    }
}

/// A controller from the host for a port holding `kind`: `keys` the keyboard's mask, `pad` the
/// gamepads' mask as basket-app folds it, `axes` the pads' sticks, `trigger` the pad's right
/// trigger pull ([`PadWatch`]), `half` a half push for the keyboard's stick (Left Shift).
pub fn controller(kind: PadType, keys: u16, pad: u16, axes: [i16; 4], trigger_pull: f32, half: bool) -> PadIn {
    match kind {
        PadType::None => PadIn::default(),
        PadType::Saturn => PadIn { buttons: sanitize(keys | pad), ..PadIn::default() },
        PadType::ThreeD => {
            let (lx, ly) = (axes[0] as f32 / 32767.0, -(axes[1] as f32) / 32767.0);
            let pad = pad & !stick_to_dpad(lx, ly, STICK_DEADZONE, &SATURN_BUTTONS.roles);
            let reach = if half { STICK_MAX / 2.0 } else { STICK_MAX } as i8;
            let mut s = stick(axes[0], axes[1]);
            if s == (0, 0) {
                s = keys_stick(keys, reach);
            }
            let buttons = sanitize((keys & !DPAD) | pad);
            let z = if buttons & R != 0 { TRIGGER_MAX } else { trigger(trigger_pull) };
            PadIn { buttons, stick: s, trigger: z }
        }
    }
}

/// The console's two control ports.
pub const PORTS: usize = 2;

/// What the host holds on the two ports for the next field: each port's controller, its type, and
/// which ports have one plugged in (bit `i` = port `i + 1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Controllers {
    pub pads: [PadIn; PORTS],
    pub types: [PadType; PORTS],
    pub connected: u8,
}

impl Default for Controllers {
    /// A Saturn pad in port 1, nothing held, port 2 empty.
    fn default() -> Self {
        Controllers { pads: [PadIn::default(); PORTS], types: [PadType::Saturn; PORTS], connected: 1 }
    }
}

impl Controllers {
    /// Whether port `i` (0-1) has a controller: its type is not None, and it is port 1 (the
    /// keyboard's, whatever the mask says) or a pad is assigned to it.
    pub fn is_connected(&self, i: usize) -> bool {
        self.types[i] != PadType::None && (i == 0 || self.connected & (1 << i) != 0)
    }

    /// The same ports with nothing held (the game is paused).
    pub fn released(self) -> Controllers {
        Controllers { pads: [PadIn::default(); PORTS], ..self }
    }
}

/// The two controllers from the host: player 1 is the keyboard (`keys`, `half`) and the pads on
/// port 1; player 2 is the pad on port 2. `types` is each port's [`PadType`]; `masks`, `axes` and
/// `watch` are each port's `PadPoll::mask`, `Gamepads::axes` and [`PadWatch::poll`].
pub fn controllers(
    types: [PadType; PORTS],
    keys: u16,
    half: bool,
    masks: [u16; PORTS],
    axes: [[i16; 4]; PORTS],
    watch: &PadReport,
) -> Controllers {
    let pads = std::array::from_fn(|i| {
        let keys = if i == 0 { keys } else { 0 };
        controller(types[i], keys, masks[i], axes[i], watch.triggers[i], half && i == 0)
    });
    Controllers { pads, types, connected: watch.connected | 1 }
}

/// The ports that have a pad, from `basket_app::pads::assign`'s answer (each connected pad's
/// port): a bit per port, port 1's always set (the keyboard drives it).
pub fn connected_mask(port_of: &[Option<usize>]) -> u8 {
    port_of.iter().flatten().filter(|p| **p < PORTS).fold(1, |m, p| m | 1 << p)
}

/// What [`PadWatch`] reads each pass: which ports have a pad, and each port's right trigger pull
/// (0..1; the largest of its pads').
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadReport {
    pub connected: u8,
    pub triggers: [f32; PORTS],
}

impl PadReport {
    /// No pads: the keyboard's port, the trigger released.
    pub fn keyboard() -> PadReport {
        PadReport { connected: 1, triggers: [0.0; PORTS] }
    }
}

/// A pad's right analog trigger (0..1): gilrs gives it as the value of the RT2 button on most
/// backends and as the right Z axis on some; the larger counts.
fn pad_trigger(pad: &gilrs::Gamepad) -> f32 {
    let button = pad.button_data(Button::RightTrigger2).map(|d| d.value()).unwrap_or(0.0);
    let axis = pad.axis_data(gilrs::Axis::RightZ).map(|d| d.value()).unwrap_or(0.0);
    button.max(axis).clamp(0.0, 1.0)
}

/// Which ports have a pad, and the pads' right analog triggers. `basket_app::pads::Gamepads`
/// assigns pads to ports but does not say which ports are taken, and v0.6.0 gives no trigger
/// values, so this keeps a gilrs instance of its own (it never touches force feedback) and asks
/// `assign` with the same `Ports` and the pads' UUIDs in connection order. Its events keep its
/// pad list current, so pads plugged in or out mid-game are seen at the next pass.
pub struct PadWatch {
    gilrs: Option<gilrs::Gilrs>,
    ports: basket_app::pads::Ports,
}

impl PadWatch {
    pub fn new(ports: basket_app::pads::Ports) -> PadWatch {
        PadWatch { gilrs: gilrs::Gilrs::new().ok(), ports }
    }

    pub fn set_ports(&mut self, ports: basket_app::pads::Ports) {
        self.ports = ports;
    }

    /// The ports with a pad now ([`connected_mask`]) and their triggers; without gamepad
    /// support, port 1 alone with its trigger released.
    pub fn poll(&mut self) -> PadReport {
        let Some(g) = self.gilrs.as_mut() else { return PadReport::keyboard() };
        // the events keep its list of pads and their state current; what they say is `Gamepads`'
        while g.next_event().is_some() {}
        let mut pads: Vec<(usize, [u8; 16], f32)> =
            g.gamepads().map(|(id, pad)| (usize::from(id), pad.uuid(), pad_trigger(&pad))).collect();
        pads.sort_by_key(|(id, ..)| *id);
        let uuids: Vec<[u8; 16]> = pads.iter().map(|p| p.1).collect();
        let port_of = basket_app::pads::assign(&self.ports, &uuids);
        let mut report = PadReport { connected: connected_mask(&port_of), triggers: [0.0; PORTS] };
        for (port, (_, _, r)) in port_of.iter().zip(&pads) {
            if let Some(t) = port.and_then(|p| report.triggers.get_mut(p)) {
                *t = t.max(*r);
            }
        }
        report
    }
}

/// Drop simultaneous opposite directions (possible when keyboard and pad disagree); the pad
/// cannot report them and some games misbehave.
pub fn sanitize(mask: u16) -> u16 {
    let mut m = mask & ALL;
    if m & (LEFT | RIGHT) == (LEFT | RIGHT) {
        m &= !(LEFT | RIGHT);
    }
    if m & (UP | DOWN) == (UP | DOWN) {
        m &= !(UP | DOWN);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_pause_is_guide_or_a_one_second_z_start_hold() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let combo = Z | START;
        let mut p = PadPause::default();
        assert!(p.update(&[Button::Mode], 0, at(0)), "Guide toggles at once");
        assert!(!p.update(&[], 0, at(16)));
        assert!(!p.update(&[], combo, at(100)));
        assert!(!p.update(&[], combo | A, at(1099)));
        assert!(p.update(&[], combo, at(1100)), "a 1 s hold fires");
        assert!(!p.update(&[], combo, at(3000)), "once per hold");
        assert!(!p.update(&[], START, at(3016)));
        assert!(!p.update(&[], combo, at(3600)));
        assert!(p.update(&[], combo, at(4600)), "release, then hold again");
        assert!(!PadPause::default().update(&[], A | B | C | START, at(0)), "the soft-reset chord is the game's");
    }

    #[test]
    fn the_set_is_the_smpcs_bits() {
        assert_eq!(SATURN_BUTTONS.names.len(), SATURN_BUTTONS.bits.len());
        for (n, b) in SATURN_BUTTONS.names.iter().zip(SATURN_BUTTONS.bits) {
            assert_eq!(bit(n), *b, "{n}");
            assert_eq!(b.count_ones(), 1, "{n}");
            assert_eq!(label(*b), *n);
        }
        assert_eq!(SATURN_BUTTONS.bits.iter().fold(0, |m, b| m | b), ALL);
        assert_eq!(ALL, 0xF8FF, "bits 8-10 are the pad's unused ones");
        assert_eq!((A, B, C, START, R), (1 << 2, 1 << 0, 1 << 1, 1 << 3, 1 << 15));
        assert_eq!(bit("nonsense"), 0);
        assert_eq!(label(1 << 9), "?");
    }

    #[test]
    fn default_maps_match_the_tables_and_never_take_a_hotkey() {
        let m = default_keymap();
        for (k, b) in
            [(Key::Z, A), (Key::X, B), (Key::C, C), (Key::A, X), (Key::S, Y), (Key::D, Z), (Key::Q, L), (Key::W, R), (Key::Enter, START)]
        {
            assert_eq!(m.key_for(b), k);
        }
        for k in &m.keys {
            assert!(!crate::debug_ui::HOTKEYS.iter().any(|(h, _)| h == k), "{k:?} is a hotkey");
            assert_ne!(*k, Key::LeftShift, "Left Shift is the half push");
        }
        let p = default_padmap();
        assert_eq!((p.button_for(A), p.button_for(B), p.button_for(C)), (Button::West, Button::South, Button::East));
        assert_eq!((p.button_for(X), p.button_for(Y), p.button_for(Z)), (Button::LeftTrigger, Button::North, Button::RightTrigger));
        assert_eq!((p.button_for(L), p.button_for(R)), (Button::LeftTrigger2, Button::RightTrigger2));
        // the menus: B (X) confirms, C backs out, L/R page, START starts
        let acts = crate::ui::input::actions(&m, &[Key::X, Key::C, Key::Q, Key::W, Key::Enter], &[Key::Up], 0, 0);
        use crate::ui::input::Action::*;
        assert_eq!(acts, vec![Up, Confirm, Back, PrevPage, NextPage, Start]);
    }

    #[test]
    fn the_stick_reaches_the_analog_range() {
        assert_eq!(stick(0, 0), (0, 0));
        assert_eq!(stick(2000, -2000), (0, 0), "inside the dead zone");
        assert_eq!(stick(32767, 0), (127, 0));
        assert_eq!(stick(0, -32768), (0, -127), "up is up: y down on both");
        let (x, y) = stick(23170, 23170);
        let r = ((x as f32).powi(2) + (y as f32).powi(2)).sqrt();
        assert!(x == y && (r - STICK_MAX).abs() <= 1.0, "a full diagonal reaches the rim: {x} {y}");
        assert_eq!(PadIn::default().analog(), [128, 128, 0], "centred, released");
        assert_eq!(PadIn { stick: (-127, 127), trigger: 9, ..PadIn::default() }.analog(), [1, 255, 9], "0 at the upper left");
    }

    #[test]
    fn the_saturn_pad_is_digital() {
        // the keyboard's arrows and basket's stick fold are the D-pad
        let p = controller(PadType::Saturn, LEFT | A, DOWN | C, [-32000, 32000, 0, 0], 0.9, false);
        assert_eq!(p, PadIn { buttons: LEFT | DOWN | A | C, stick: (0, 0), trigger: 0 });
        assert_eq!(controller(PadType::Saturn, LEFT | RIGHT | B, 0, [0; 4], 0.0, false).buttons, B, "opposites drop");
        assert_eq!(controller(PadType::None, A, B, [0; 4], 1.0, false), PadIn::default());
    }

    #[test]
    fn the_3d_pad_mixes_keys_pad_stick_and_trigger() {
        // the keyboard's arrows push the stick
        let p = controller(PadType::ThreeD, LEFT | UP | A, 0, [0; 4], 0.0, false);
        assert_eq!((p.buttons, p.stick), (A, (-127, -127)));
        assert_eq!(controller(PadType::ThreeD, RIGHT, 0, [0; 4], 0.0, true).stick, (63, 0), "Left Shift: half way");
        // the pad: basket-app folded the left stick into LEFT; the fold goes, the stick stays
        let p = controller(PadType::ThreeD, 0, LEFT | B, [-32000, 0, 0, 0], 0.0, false);
        assert_eq!(p.buttons, B);
        assert!(p.stick.0 < -115 && p.stick.1 == 0, "{:?}", p.stick);
        assert_eq!(controller(PadType::ThreeD, 0, DOWN, [0; 4], 0.0, false).buttons, DOWN, "the pad's own D-pad");
        // the right trigger: analog from the watch, fully down with the digital click
        let p = controller(PadType::ThreeD, 0, 0, [0; 4], 0.5, false);
        assert_eq!((p.trigger, p.buttons), (128, 0));
        assert_eq!(controller(PadType::ThreeD, 0, 0, [0; 4], 0.02, false).trigger, 0, "a rest reads released");
        let p = controller(PadType::ThreeD, 0, R, [0; 4], 0.9, false);
        assert_eq!((p.trigger, p.buttons), (255, R), "the click reads fully down");
        assert_eq!(controller(PadType::ThreeD, R, 0, [0; 4], 0.0, false).trigger, 255, "the keyboard's R is a full pull");
    }

    #[test]
    fn player_two_is_its_own_pad() {
        let types = [PadType::Saturn, PadType::ThreeD];
        let watch = PadReport { connected: 0b10, triggers: [0.0, 1.0] };
        let c = controllers(types, B | LEFT, false, [0, A | Y], [[0; 4], [32767, 0, 0, 0]], &watch);
        assert_eq!(c.pads[0].buttons, B | LEFT, "the keyboard is player 1's");
        assert_eq!((c.pads[1].buttons, c.pads[1].stick, c.pads[1].trigger), (A | Y, (127, 0), 255), "player 2: its pad");
        assert!(c.is_connected(0) && c.is_connected(1));
        let r = c.released();
        assert_eq!((r.pads, r.connected, r.types), ([PadIn::default(); PORTS], c.connected, types), "paused: nothing held");
        let c = controllers(types, 0, false, [0; PORTS], [[0; 4]; PORTS], &PadReport::keyboard());
        assert!(c.is_connected(0) && !c.is_connected(1), "port 2 waits for a pad");
        let c = controllers([PadType::None, PadType::None], A, false, [0; PORTS], [[0; 4]; PORTS], &watch);
        assert!(!c.is_connected(0) && !c.is_connected(1), "a port set to None is empty");
        assert!(Controllers::default().is_connected(0) && !Controllers::default().is_connected(1));
    }

    #[test]
    fn connected_ports_follow_the_assignment() {
        use basket_app::pads::{Ports, assign};
        assert_eq!(connected_mask(&[]), 0b01, "no pads: the keyboard's port");
        let (a, b) = ([1u8; 16], [2u8; 16]);
        let ports = Ports::Assigned { count: 2, ids: vec![] };
        assert_eq!(connected_mask(&assign(&ports, &[a, b])), 0b11);
        assert_eq!(connected_mask(&[None, Some(7)]), 0b01, "a third pad has no port");
    }

    #[test]
    fn triggers_read_released_at_rest_and_255_fully_down() {
        assert_eq!((trigger(0.0), trigger(0.04), trigger(f32::NAN)), (0, 0, 0));
        assert_eq!((trigger(1.0), trigger(1.5)), (255, 255));
        assert_eq!(trigger(0.25), 64);
    }

    #[test]
    fn pad_types_round_trip_their_names() {
        #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
        struct T {
            p: [PadType; 2],
        }
        let s = toml::to_string(&T { p: [PadType::ThreeD, PadType::None] }).unwrap();
        assert!(s.contains("\"3d\"") && s.contains("\"none\""), "{s}");
        assert_eq!(toml::from_str::<T>(&s).unwrap().p, [PadType::ThreeD, PadType::None]);
        assert_eq!(PadType::ALL.map(PadType::label), ["Saturn pad", "Analog device", "None"]);
    }
}
