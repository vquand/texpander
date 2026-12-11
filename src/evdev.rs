//! Reading physical keys from the kernel's input devices (TEX-17, TEX-18), for typed keywords.
//!
//! Everything here is pure (no device is opened) so it can be tested without hardware:
//! - `decode` reads one `struct input_event` from the bytes of `/dev/input/eventN`.
//! - `devices` picks keyboards and pointers from `/proc/bus/input/devices`, leaving out virtual
//!   devices (uinput, which tools such as ydotool type through), so synthetic input never counts.
//! - `Keys` turns key events into what they typed on a US keyboard: a character, Backspace, or a
//!   reset when the cursor may have moved or text came from elsewhere (Ctrl+V, a click, arrows,
//!   Enter, Tab, Esc, any key with Ctrl, Alt or Super held), or a modifier pressed alone.
//!
//! Typed text is never logged or written anywhere; `Keys` keeps only the modifier state.

use std::os::raw::c_long;
use std::path::PathBuf;

pub const EV_SYN: u16 = 0;
pub const EV_KEY: u16 = 1;
pub const EV_LED: u16 = 0x11;
pub const SYN_DROPPED: u16 = 3;
pub const LED_CAPSL: u16 = 1;

const KEY_BACKSPACE: u16 = 14;
const KEY_LEFTCTRL: u16 = 29;
const KEY_LEFTSHIFT: u16 = 42;
const KEY_RIGHTSHIFT: u16 = 54;
const KEY_LEFTALT: u16 = 56;
const KEY_SPACE: u16 = 57;
const KEY_CAPSLOCK: u16 = 58;
const KEY_NUMLOCK: u16 = 69;
const KEY_SCROLLLOCK: u16 = 70;
const KEY_RIGHTCTRL: u16 = 97;
const KEY_RIGHTALT: u16 = 100;
const KEY_LEFTMETA: u16 = 125;
const KEY_RIGHTMETA: u16 = 126;
const KEY_A: u16 = 30;
const KEY_Z: u16 = 44;
const BTN_LEFT: u16 = 0x110;
const BTN_TASK: u16 = 0x117;
const BTN_TOUCH: u16 = 0x14a;

/// Size of `struct input_event`: a `struct timeval` (two longs), then u16 type, u16 code, i32 value.
pub const EVENT_SIZE: usize = 2 * size_of::<c_long>() + 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

/// One `struct input_event`, in this machine's byte order.
pub fn decode(b: &[u8; EVENT_SIZE]) -> Event {
    let at = 2 * size_of::<c_long>();
    Event {
        kind: u16::from_ne_bytes([b[at], b[at + 1]]),
        code: u16::from_ne_bytes([b[at + 2], b[at + 3]]),
        value: i32::from_ne_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]),
    }
}

/// An input device worth reading, from `/proc/bus/input/devices`.
#[derive(Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub path: PathBuf,
}

/// The real keyboards and pointers in `/proc/bus/input/devices` (the text of that file): devices
/// with letter keys or a mouse or touch button. Devices that programs make with uinput (bus 0006 or
/// a sysfs path under /devices/virtual/input) are left out, so keys that a program injects never
/// count as typed. Bluetooth LE keyboards live under /devices/virtual/misc/uhid and are kept: only
/// root can make a uhid device.
pub fn devices(proc_devices: &str) -> Vec<Device> {
    proc_devices.split("\n\n").filter_map(parse_device).collect()
}

fn parse_device(block: &str) -> Option<Device> {
    let (mut name, mut event, mut virt, mut ev, mut keys) = (String::new(), None, false, None, None);
    for line in block.lines() {
        let Some((tag, rest)) = line.split_once(": ") else { continue };
        match tag {
            "I" => virt |= rest.split_whitespace().any(|f| f == "Bus=0006"),
            "N" => name = rest.strip_prefix("Name=").unwrap_or(rest).trim_matches('"').to_string(),
            "S" => virt |= rest.strip_prefix("Sysfs=").is_some_and(|p| p.starts_with("/devices/virtual/input/")),
            "H" => {
                event = rest
                    .strip_prefix("Handlers=")
                    .and_then(|h| h.split_whitespace().find(|w| w.strip_prefix("event").is_some_and(is_number)))
                    .map(str::to_string)
            }
            "B" => {
                if let Some(v) = rest.strip_prefix("EV=") {
                    ev = Some(bitmap(v));
                } else if let Some(v) = rest.strip_prefix("KEY=") {
                    keys = Some(bitmap(v));
                }
            }
            _ => {}
        }
    }
    let (event, ev, keys) = (event?, ev?, keys?);
    let typing = (KEY_A..=KEY_Z).all(|k| has_bit(&keys, k)) && has_bit(&keys, KEY_SPACE);
    let pointing = has_bit(&keys, BTN_LEFT) || has_bit(&keys, BTN_TOUCH);
    (!virt && has_bit(&ev, EV_KEY) && (typing || pointing))
        .then(|| Device { name, path: PathBuf::from("/dev/input").join(event) })
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// A kernel bitmap as printed in /proc: hex words, most significant first, each one a `long`.
fn bitmap(s: &str) -> Vec<u64> {
    s.split_whitespace().rev().map(|w| u64::from_str_radix(w, 16).unwrap_or(0)).collect()
}

fn has_bit(words: &[u64], bit: u16) -> bool {
    let per = c_long::BITS as usize;
    let (word, bit) = (bit as usize / per, bit as usize % per);
    words.get(word).is_some_and(|w| w >> bit & 1 == 1)
}

/// What a key event did to the text in the focused app, as far as typed keywords care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    Char(char),
    Backspace,
    /// Shift, Ctrl, Alt, Super or Caps Lock was pressed. It types nothing, but under Bamboo it
    /// ends the word being composed (TEX-22).
    Modifier,
    /// The cursor may have moved, or text arrived that wasn't typed: forget what was typed.
    Reset,
}

/// Key and modifier state across all devices, turning events into `Typed` on a US layout.
#[derive(Default)]
pub struct Keys {
    shift: [bool; 2],
    /// Ctrl, Alt, Super (and AltGr) held: a key pressed with any of them types nothing we track.
    other_mods: [bool; 6],
    caps: bool,
}

impl Keys {
    pub fn new(caps_lock_on: bool) -> Self {
        Self { caps: caps_lock_on, ..Default::default() }
    }

    pub fn event(&mut self, e: Event) -> Option<Typed> {
        match e.kind {
            EV_SYN if e.code == SYN_DROPPED => Some(Typed::Reset), // the kernel lost events
            EV_LED if e.code == LED_CAPSL => {
                self.caps = e.value != 0;
                None
            }
            EV_KEY => self.key(e.code, e.value),
            _ => None,
        }
    }

    fn key(&mut self, code: u16, value: i32) -> Option<Typed> {
        let down = value != 0; // 1 press, 2 autorepeat, 0 release
        if let Some(i) = [KEY_LEFTSHIFT, KEY_RIGHTSHIFT].iter().position(|&k| k == code) {
            self.shift[i] = down;
            return (value == 1).then_some(Typed::Modifier);
        }
        let mods = [KEY_LEFTCTRL, KEY_RIGHTCTRL, KEY_LEFTALT, KEY_RIGHTALT, KEY_LEFTMETA, KEY_RIGHTMETA];
        if let Some(i) = mods.iter().position(|&k| k == code) {
            self.other_mods[i] = down;
            return (value == 1).then_some(Typed::Modifier);
        }
        if !down {
            return None;
        }
        if code == KEY_CAPSLOCK {
            if value == 1 {
                self.caps = !self.caps; // the LED event, when it comes, has the last word
                return Some(Typed::Modifier);
            }
            return None;
        }
        if (BTN_LEFT..=BTN_TASK).contains(&code) || code == BTN_TOUCH {
            return Some(Typed::Reset); // a click or tap can move the cursor or paste (middle button)
        }
        if is_ignored(code) {
            return None;
        }
        if value == 2 {
            // The desktop repeats held keys at its own rate, not the kernel's, so the count would drift.
            return Some(Typed::Reset);
        }
        if self.other_mods.iter().any(|&m| m) {
            return Some(Typed::Reset); // Ctrl+V, Ctrl+A, Alt+Tab, Super+…: never typing
        }
        if code == KEY_BACKSPACE {
            return Some(Typed::Backspace);
        }
        let shift = self.shift[0] || self.shift[1];
        Some(match us_char(code, shift) {
            Some(c) if c.is_ascii_alphabetic() && self.caps => Typed::Char(flip_case(c)),
            Some(c) => Typed::Char(c),
            None => Typed::Reset, // Enter, Tab, Esc, arrows, Home, Delete, keypad, F-keys …
        })
    }
}

/// Keys that neither type nor move the cursor: lock keys, volume, media and brightness.
fn is_ignored(code: u16) -> bool {
    matches!(code, KEY_NUMLOCK | KEY_SCROLLLOCK | 113..=115 | 163..=166 | 224 | 225)
}

fn flip_case(c: char) -> char {
    if c.is_ascii_lowercase() { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() }
}

/// The character a key types on a US QWERTY layout, with or without Shift.
pub fn us_char(code: u16, shift: bool) -> Option<char> {
    const ROWS: [(u16, &str, &str); 4] = [
        (2, "1234567890-=", "!@#$%^&*()_+"),
        (16, "qwertyuiop[]", "QWERTYUIOP{}"),
        (30, "asdfghjkl;'`", "ASDFGHJKL:\"~"),
        (43, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
    ];
    if code == KEY_SPACE {
        return Some(' ');
    }
    ROWS.iter().find_map(|&(first, plain, shifted)| {
        let i = code.checked_sub(first)? as usize;
        (if shift { shifted } else { plain }).chars().nth(i)
    })
}

/// The inverse of `us_char` for the sandbox test: the key code and Shift for a character.
#[cfg(test)]
pub fn us_key(c: char) -> Option<(u16, bool)> {
    (1..256).flat_map(|code| [(code, false), (code, true)]).find(|&(code, shift)| us_char(code, shift) == Some(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROC: &str = "I: Bus=0011 Vendor=0001 Product=0001 Version=ab41
N: Name=\"AT Translated Set 2 keyboard\"
P: Phys=isa0060/serio0/input0
S: Sysfs=/devices/platform/i8042/serio0/input/input0
U: Uniq=
H: Handlers=sysrq kbd event0 leds
B: PROP=0
B: EV=120013
B: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe
B: MSC=10
B: LED=7

I: Bus=0019 Vendor=0000 Product=0001 Version=0000
N: Name=\"Power Button\"
P: Phys=LNXPWRBN/button/input0
S: Sysfs=/devices/LNXSYSTM:00/LNXPWRBN:00/input/input2
U: Uniq=
H: Handlers=kbd event2
B: PROP=0
B: EV=3
B: KEY=10000000000000 0

I: Bus=0003 Vendor=046d Product=c52b Version=0111
N: Name=\"Logitech USB Receiver Mouse\"
P: Phys=usb-0000:00:14.0-1/input2:1
S: Sysfs=/devices/pci0000:00/0000:00:14.0/usb1/1-1/1-1:1.2/0003:046D:C52B.0003/input/input7
U: Uniq=
H: Handlers=mouse0 event5
B: PROP=0
B: EV=17
B: KEY=ffff0000 0 0 0 0
B: REL=1943
B: MSC=10

I: Bus=0006 Vendor=0000 Product=0000 Version=0000
N: Name=\"ydotoold virtual device\"
P: Phys=
S: Sysfs=/devices/virtual/input/input9
U: Uniq=
H: Handlers=sysrq kbd event9
B: PROP=0
B: EV=3
B: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe

I: Bus=0005 Vendor=046d Product=b35b Version=0003
N: Name=\"MX Keys\"
S: Sysfs=/devices/virtual/misc/uhid/0005:046D:B35B.0004/input/input14
H: Handlers=sysrq kbd event14
B: EV=12001f
B: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe

I: Bus=0003 Vendor=1234 Product=5678 Version=0001
N: Name=\"uinput keyboard on a USB bus\"
S: Sysfs=/devices/virtual/input/input12
H: Handlers=kbd event12
B: EV=3
B: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe
";

    #[test]
    fn devices_are_real_keyboards_and_pointers() {
        let names: Vec<(String, PathBuf)> = devices(PROC).into_iter().map(|d| (d.name, d.path)).collect();
        assert_eq!(
            names,
            vec![
                ("AT Translated Set 2 keyboard".into(), "/dev/input/event0".into()),
                ("Logitech USB Receiver Mouse".into(), "/dev/input/event5".into()),
                ("MX Keys".into(), "/dev/input/event14".into()),
            ]
        );
        assert!(devices("").is_empty());
        assert!(devices("garbage\nN: x").is_empty());
    }

    #[test]
    fn decodes_an_input_event() {
        let mut b = [0u8; EVENT_SIZE];
        let at = 2 * size_of::<c_long>();
        b[at..at + 2].copy_from_slice(&EV_KEY.to_ne_bytes());
        b[at + 2..at + 4].copy_from_slice(&30u16.to_ne_bytes());
        b[at + 4..at + 8].copy_from_slice(&2i32.to_ne_bytes());
        assert_eq!(decode(&b), Event { kind: EV_KEY, code: 30, value: 2 });
    }

    fn key(code: u16, value: i32) -> Event {
        Event { kind: EV_KEY, code, value }
    }

    /// Press and release `code`, returning what the press typed.
    fn tap(k: &mut Keys, code: u16) -> Option<Typed> {
        let t = k.event(key(code, 1));
        assert_eq!(k.event(key(code, 0)), None);
        t
    }

    #[test]
    fn letters_digits_and_punctuation_on_a_us_layout() {
        let mut k = Keys::new(false);
        assert_eq!(tap(&mut k, 39), Some(Typed::Char(';')));
        assert_eq!(tap(&mut k, 31), Some(Typed::Char('s')));
        assert_eq!(tap(&mut k, KEY_SPACE), Some(Typed::Char(' ')));
        assert_eq!(k.event(key(KEY_RIGHTSHIFT, 1)), Some(Typed::Modifier));
        assert_eq!(k.event(key(KEY_RIGHTSHIFT, 2)), None, "a held modifier repeats nothing");
        assert_eq!(tap(&mut k, 3), Some(Typed::Char('@')));
        assert_eq!(tap(&mut k, 31), Some(Typed::Char('S')));
        assert_eq!(k.event(key(KEY_RIGHTSHIFT, 0)), None);
        assert_eq!(k.event(key(31, 2)), Some(Typed::Reset), "a held key repeats at the desktop's rate");
        assert_eq!(k.event(key(KEY_BACKSPACE, 2)), Some(Typed::Reset));
        assert_eq!(tap(&mut k, KEY_BACKSPACE), Some(Typed::Backspace));
        for c in "abc;'`[]\\,./-= ABC:\"~{}|<>?_+!)".chars() {
            let (code, shift) = us_key(c).unwrap();
            assert_eq!(us_char(code, shift), Some(c));
        }
    }

    #[test]
    fn caps_lock_flips_letters_only() {
        let mut k = Keys::new(true);
        assert_eq!(tap(&mut k, 30), Some(Typed::Char('A')));
        assert_eq!(tap(&mut k, 2), Some(Typed::Char('1')));
        k.event(key(KEY_LEFTSHIFT, 1));
        assert_eq!(tap(&mut k, 30), Some(Typed::Char('a')));
        k.event(key(KEY_LEFTSHIFT, 0));
        assert_eq!(tap(&mut k, KEY_CAPSLOCK), Some(Typed::Modifier));
        assert_eq!(tap(&mut k, 30), Some(Typed::Char('a')));
        k.event(Event { kind: EV_LED, code: LED_CAPSL, value: 1 }); // the LED is the truth
        assert_eq!(tap(&mut k, 30), Some(Typed::Char('A')));
    }

    #[test]
    fn paste_clicks_and_cursor_keys_reset() {
        let mut k = Keys::new(false);
        assert_eq!(k.event(key(KEY_LEFTCTRL, 1)), Some(Typed::Modifier));
        assert_eq!(tap(&mut k, 47), Some(Typed::Reset), "Ctrl+V");
        k.event(key(KEY_LEFTCTRL, 0));
        k.event(key(KEY_LEFTSHIFT, 1));
        assert_eq!(tap(&mut k, 110), Some(Typed::Reset), "Shift+Insert");
        k.event(key(KEY_LEFTSHIFT, 0));
        for code in [28, 15, 1, 103, 105, 106, 108, 102, 107, 111, 96, 79, 59] {
            assert_eq!(tap(&mut k, code), Some(Typed::Reset), "key {code}");
        }
        assert_eq!(tap(&mut k, BTN_LEFT), Some(Typed::Reset));
        assert_eq!(tap(&mut k, BTN_LEFT + 2), Some(Typed::Reset), "middle click pastes");
        assert_eq!(tap(&mut k, BTN_TOUCH), Some(Typed::Reset));
        assert_eq!(k.event(Event { kind: EV_SYN, code: SYN_DROPPED, value: 0 }), Some(Typed::Reset));
        k.event(key(KEY_RIGHTALT, 1));
        assert_eq!(tap(&mut k, 30), Some(Typed::Reset), "AltGr");
        k.event(key(KEY_RIGHTALT, 0));
        assert_eq!(tap(&mut k, 115), None, "volume up changes nothing");
        assert_eq!(tap(&mut k, 30), Some(Typed::Char('a')));
    }
}
