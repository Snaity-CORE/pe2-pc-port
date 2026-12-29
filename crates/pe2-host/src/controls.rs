//! Controls: the PlayStation buttons, their default keys and controller
//! buttons, and the mapping pe2.toml's [input] section changes.
//!
//! Keys are named as winit names them ("KeyZ", "ArrowUp", "Enter"),
//! controller buttons as gilrs does, by position ("South", "DPadUp",
//! "LeftTrigger2"). An empty name leaves a button unmapped.

use std::sync::atomic::{AtomicU32, Ordering};

use gilrs::Button;
use winit::keyboard::KeyCode;

use crate::video::button;

/// A PlayStation button: its pe2.toml name, its bit, its default key and
/// controller button, and its label.
pub struct PsxButton {
    pub name: &'static str,
    pub bit: u16,
    pub key: &'static str,
    pub pad: &'static str,
    pub label: &'static str,
}

pub const BUTTONS: [PsxButton; 16] = [
    PsxButton { name: "up", bit: button::UP, key: "ArrowUp", pad: "DPadUp", label: "Up" },
    PsxButton { name: "down", bit: button::DOWN, key: "ArrowDown", pad: "DPadDown", label: "Down" },
    PsxButton { name: "left", bit: button::LEFT, key: "ArrowLeft", pad: "DPadLeft", label: "Left" },
    PsxButton { name: "right", bit: button::RIGHT, key: "ArrowRight", pad: "DPadRight", label: "Right" },
    PsxButton { name: "cross", bit: button::CROSS, key: "KeyZ", pad: "South", label: "Cross" },
    PsxButton { name: "circle", bit: button::CIRCLE, key: "KeyX", pad: "East", label: "Circle" },
    PsxButton { name: "square", bit: button::SQUARE, key: "KeyA", pad: "West", label: "Square" },
    PsxButton { name: "triangle", bit: button::TRIANGLE, key: "KeyS", pad: "North", label: "Triangle" },
    PsxButton { name: "start", bit: button::START, key: "Enter", pad: "Start", label: "Start" },
    PsxButton { name: "select", bit: button::SELECT, key: "Backspace", pad: "Select", label: "Select" },
    PsxButton { name: "l1", bit: button::L1, key: "KeyQ", pad: "LeftTrigger", label: "L1" },
    PsxButton { name: "r1", bit: button::R1, key: "KeyW", pad: "RightTrigger", label: "R1" },
    PsxButton { name: "l2", bit: button::L2, key: "KeyE", pad: "LeftTrigger2", label: "L2" },
    PsxButton { name: "r2", bit: button::R2, key: "KeyR", pad: "RightTrigger2", label: "R2" },
    PsxButton { name: "l3", bit: button::L3, key: "", pad: "LeftThumb", label: "L3" },
    // The game has no use for R3: PE2PC makes it reload while aiming (D).
    PsxButton { name: "r3", bit: button::R3, key: "KeyD", pad: "RightThumb", label: "R3 (reload)" },
];

/// Keys with a job of their own (quit, pause, fast-forward, screenshot,
/// disc swap, marker, GPU dump, and Alt for full screen): never mapped to
/// buttons.
pub const RESERVED_KEYS: [&str; 9] = ["Escape", "KeyP", "F3", "F9", "F10", "F11", "F12", "AltLeft", "AltRight"];

/// Keys a button can be mapped to.
const KEYS: &[KeyCode] = {
    use KeyCode::*;
    &[
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
        KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ, Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7,
        Digit8, Digit9, Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
        NumpadAdd, NumpadSubtract, NumpadMultiply, NumpadDivide, NumpadDecimal, NumpadEnter, ArrowUp, ArrowDown,
        ArrowLeft, ArrowRight, Enter, Space, Backspace, Tab, ShiftLeft, ShiftRight, ControlLeft, ControlRight, Comma,
        Period, Slash, Semicolon, Quote, BracketLeft, BracketRight, Minus, Equal, Backquote, Backslash, Insert, Delete,
        Home, End, PageUp, PageDown, F1, F2, F4, F5, F6, F7, F8,
    ]
};

/// The key a name stands for.
pub fn key_code(name: &str) -> Option<KeyCode> {
    KEYS.iter().copied().find(|k| format!("{k:?}") == name)
}

/// The controller button a name stands for.
pub fn pad_button(name: &str) -> Option<Button> {
    use Button::*;
    [
        South, East, North, West, C, Z, LeftTrigger, LeftTrigger2, RightTrigger, RightTrigger2, Select, Start, Mode,
        LeftThumb, RightThumb, DPadUp, DPadDown, DPadLeft, DPadRight,
    ]
    .into_iter()
    .find(|b| format!("{b:?}") == name)
}

/// A key's name for display ("KeyZ" -> "Z", "Digit1" -> "1").
pub fn key_label(name: &str) -> String {
    if name.is_empty() {
        return "-".into();
    }
    name.strip_prefix("Key")
        .or_else(|| name.strip_prefix("Digit"))
        .map(str::to_string)
        .unwrap_or_else(|| name.replacen("Arrow", "Arrow ", 1))
}

/// A controller button's name for display, with the Xbox and PlayStation
/// buttons at that position.
pub fn pad_label(name: &str) -> String {
    match name {
        "" => "-".into(),
        "South" => "A / \u{2715}".into(),
        "East" => "B / \u{25CB}".into(),
        "West" => "X / \u{25A1}".into(),
        "North" => "Y / \u{25B3}".into(),
        "LeftTrigger" => "LB / L1".into(),
        "RightTrigger" => "RB / R1".into(),
        "LeftTrigger2" => "LT / L2".into(),
        "RightTrigger2" => "RT / R2".into(),
        "LeftThumb" => "Left stick click".into(),
        "RightThumb" => "Right stick click".into(),
        "Select" => "Back / Share".into(),
        "Start" => "Start / Options".into(),
        other => other.replace("DPad", "D-pad "),
    }
}

use crate::settings::{self, Id};

/// Whether movement is camera-relative ([input] movement = "modern"; the
/// pause menu's Options).
pub fn modern_movement() -> bool {
    settings::word(Id::Movement) == "modern"
}

/// The options a replay must play with as recorded (runtime/replay.rs), as
/// bits: 0 modern movement and 1 quick turn (pad_input.c in the fork), 2
/// fast camera changes, 3 skip the intro, 4 instant text, 5 fast doors, 6
/// unified boxes, 7 bigger inventory, 8 full inventory to the box, 9
/// stacked items, 10 save anywhere and 11 the full New Game+ (they change
/// how many updates a camera change, the start, a line of dialogue, a door
/// take, what a box or the inventory holds, what the pause menu offers, or
/// what a clear keeps); a replay's own, else the settings'.
#[unsafe(no_mangle)]
pub extern "C" fn pc_input_options() -> u32 {
    static REPLAY: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    REPLAY.get_or_init(crate::runtime::replay::input_options).unwrap_or_else(|| {
        u32::from(modern_movement())
            | (u32::from(settings::flag(Id::QuickTurn)) << 1)
            | (u32::from(settings::flag(Id::FastCameraChanges)) << 2)
            | (u32::from(settings::flag(Id::SkipIntro)) << 3)
            | (u32::from(settings::flag(Id::InstantText)) << 4)
            | (u32::from(settings::flag(Id::FastDoors)) << 5)
            | (u32::from(settings::flag(Id::UnifiedBoxes)) << 6)
            | (u32::from(settings::flag(Id::BiggerInventory)) << 7)
            | (u32::from(settings::flag(Id::FullToBox)) << 8)
            | (u32::from(settings::flag(Id::StackItems)) << 9)
            | (u32::from(settings::flag(Id::SaveAnywhere)) << 10)
            | (u32::from(settings::flag(Id::FullNewGamePlus)) << 11)
    })
}

/// Fast loading: fast camera changes or fast doors ([gameplay]) on, and the
/// game holds the picture while it loads a camera or a room, outside paced
/// scenes (otutil.c in the fork). Then the disc reads data faster, the MDEC
/// decodes at once and the decoder's console time is not waited, all out
/// of sight.
pub fn fast_loading() -> bool {
    unsafe extern "C" {
        fn pc_camera_change_held() -> i32;
    }
    // SAFETY: reads game globals.
    pc_input_options() & (4 | 32) != 0 && unsafe { pc_camera_change_held() } != 0
}

/// Cheats ([cheats] always_critical): every weapon hit is a critical hit
/// (damage.c in the fork).
#[unsafe(no_mangle)]
pub extern "C" fn pc_cheat_always_critical() -> i32 {
    i32::from(settings::flag(Id::AlwaysCritical))
}

/// Cheats ([cheats] infinite_hp): the player takes no damage (damage.c in
/// the fork).
#[unsafe(no_mangle)]
pub extern "C" fn pc_cheat_infinite_hp() -> i32 {
    i32::from(settings::flag(Id::InfiniteHp))
}

/// Cheats ([cheats] one_hit_kill): every hit of the player's kills
/// (damage.c in the fork).
#[unsafe(no_mangle)]
pub extern "C" fn pc_cheat_one_hit_kill() -> i32 {
    i32::from(settings::flag(Id::OneHitKill))
}

/// Cheats ([cheats] infinite_mp): the player's MP never goes down, neither
/// by Parasite Energy nor by enemies draining it (attachment_stats.c,
/// item_panels.c and hud_sprites.c in the fork).
#[unsafe(no_mangle)]
pub extern "C" fn pc_cheat_infinite_mp() -> i32 {
    i32::from(settings::flag(Id::InfiniteMp))
}

/// Cheats ([cheats] infinite_ammo): 0 off, 1 "no_reload" (firing spends
/// nothing), 2 "spare_rounds" (firing empties the magazine, but not the
/// carried rounds a reload takes) (equipment.c in the fork).
#[unsafe(no_mangle)]
pub extern "C" fn pc_cheat_infinite_ammo() -> i32 {
    match settings::word(Id::InfiniteAmmo) {
        "no_reload" => 1,
        "spare_rounds" => 2,
        _ => 0,
    }
}

/// Cheats ([cheats] restore_after_battle): a won battle leaves HP and MP
/// full (ending.c in the fork).
#[unsafe(no_mangle)]
pub extern "C" fn pc_cheat_restore_after_battle() -> i32 {
    i32::from(settings::flag(Id::RestoreAfterBattle))
}

/// The most a battle's rewards may be multiplied by.
const MULTIPLIER_MAX: i64 = 100;

/// Cheats ([cheats] exp_multiplier): what a won battle's EXP is multiplied
/// by, 1 to 100 (ending.c in the fork).
#[unsafe(no_mangle)]
pub extern "C" fn pc_cheat_exp_multiplier() -> i32 {
    settings::number(Id::ExpMultiplier).clamp(1, MULTIPLIER_MAX) as i32
}

/// Cheats ([cheats] bp_multiplier): what a won battle's BP is multiplied by,
/// 1 to 100 (ending.c in the fork).
#[unsafe(no_mangle)]
pub extern "C" fn pc_cheat_bp_multiplier() -> i32 {
    settings::number(Id::BpMultiplier).clamp(1, MULTIPLIER_MAX) as i32
}

/// Cheats ([cheats] recovery_multiplier): what the HP and MP a won battle
/// gives back (its MP and the armour's recovery) are multiplied by, 1 to
/// 100 (ending.c in the fork).
#[unsafe(no_mangle)]
pub extern "C" fn pc_cheat_recovery_multiplier() -> i32 {
    settings::number(Id::RecoveryMultiplier).clamp(1, MULTIPLIER_MAX) as i32
}

/// PE2_TRACE=move: the stick (or d-pad) direction, the yaw it asks for,
/// the player's yaw and position, each tick of modern movement.
#[unsafe(no_mangle)]
pub extern "C" fn pc_trace_movement(sx: i32, sy: i32, want: i32, yaw: i32, x: i32, z: i32) {
    if crate::runtime::trace("move") {
        let _g = crate::runtime::irq::guard();
        eprintln!("[move] stick ({sx}, {sy}) want {want} yaw {yaw} at ({x}, {z})");
    }
}

/// The mapping in use: each button's key and controller button, from
/// pe2.toml at start, then as the Options' Keyboard and Controller pages
/// change it.
struct Live {
    keys: Vec<String>,
    pads: Vec<String>,
}

fn live() -> std::sync::MutexGuard<'static, Live> {
    static LIVE: std::sync::OnceLock<std::sync::Mutex<Live>> = std::sync::OnceLock::new();
    LIVE.get_or_init(|| std::sync::Mutex::new(Live { keys: start_keys(), pads: start_pads() })).lock().unwrap()
}

/// Each button's key in pe2.toml (or its default).
pub fn start_keys() -> Vec<String> {
    let config = &crate::config::get().input.keyboard;
    BUTTONS.iter().map(|b| config.get(b.name).map_or(b.key, String::as_str).to_string()).collect()
}

/// Each button's controller button in pe2.toml (or its default).
pub fn start_pads() -> Vec<String> {
    let config = &crate::config::get().input.gamepad;
    BUTTONS.iter().map(|b| config.get(b.name).map_or(b.pad, String::as_str).to_string()).collect()
}

/// Each button's key and controller button now.
pub fn keys() -> Vec<String> {
    live().keys.clone()
}

pub fn pads() -> Vec<String> {
    live().pads.clone()
}

/// Bumped by each change, for the controller's thread to read the mapping again.
static GENERATION: AtomicU32 = AtomicU32::new(0);

pub fn generation() -> u32 {
    GENERATION.load(Ordering::SeqCst)
}

/// Gives button `i` the key or controller button `name`; a button that had
/// it takes `i`'s old one instead, so no button is left without one.
fn assign(list: &mut [String], i: usize, name: &str) {
    if let Some(j) = list.iter().position(|n| n == name)
        && j != i
    {
        list[j] = list[i].clone();
    }
    list[i] = name.to_string();
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// The keyboard mapping in use: each key and the buttons it presses.
pub fn keyboard() -> Vec<(KeyCode, u16)> {
    let live = live();
    BUTTONS
        .iter()
        .zip(&live.keys)
        .filter_map(|(b, name)| key_code(name).filter(|_| !RESERVED_KEYS.contains(&name.as_str())).map(|k| (k, b.bit)))
        .collect()
}

/// The controller mapping in use.
pub fn gamepad() -> Vec<(Button, u16)> {
    let live = live();
    BUTTONS.iter().zip(&live.pads).filter_map(|(b, name)| pad_button(name).map(|p| (p, b.bit))).collect()
}

/// Puts back every button's default key or controller button.
pub fn restore_defaults(device: Device) {
    let mut live = live();
    match device {
        Device::Keyboard => live.keys = BUTTONS.iter().map(|b| b.key.to_string()).collect(),
        Device::Controller => live.pads = BUTTONS.iter().map(|b| b.pad.to_string()).collect(),
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

// ---- waiting for a key or a button (the Options' Keyboard and Controller pages) ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    Keyboard,
    Controller,
}

struct Wait {
    device: Device,
    button: usize,
    since: std::time::Instant,
    /// The controller's buttons have all been let go since (the press that
    /// started the wait is not taken as the answer).
    armed: bool,
}

static WAIT: std::sync::Mutex<Option<Wait>> = std::sync::Mutex::new(None);

/// Waits this long for a key or button, then gives up.
const WAIT_FOR: std::time::Duration = std::time::Duration::from_secs(5);

/// Starts waiting for the key or controller button for button `i`.
pub fn wait_for(device: Device, i: usize) {
    if i < BUTTONS.len() {
        *WAIT.lock().unwrap() = Some(Wait { device, button: i, since: std::time::Instant::now(), armed: false });
    }
}

/// What is waited for, if anything (giving up after WAIT_FOR).
pub fn waiting() -> Option<(Device, usize)> {
    let mut wait = WAIT.lock().unwrap();
    if wait.as_ref().is_some_and(|w| w.since.elapsed() > WAIT_FOR) {
        *wait = None;
    }
    wait.as_ref().map(|w| (w.device, w.button))
}

/// A key went down. True when it was taken (the game must not see it):
/// any key while waiting, Esc giving up, a key that can be mapped taken
/// as the answer.
pub fn capture_key(code: KeyCode) -> bool {
    let mut wait = WAIT.lock().unwrap();
    let Some(w) = wait.as_ref() else { return false };
    if code == KeyCode::Escape {
        *wait = None;
        return true;
    }
    if w.device != Device::Keyboard {
        return true;
    }
    let name = format!("{code:?}");
    if key_code(&name).is_some() && !RESERVED_KEYS.contains(&name.as_str()) {
        let i = w.button;
        *wait = None;
        drop(wait);
        assign(&mut live().keys, i, &name);
    }
    true
}

/// The controller as read now, while waiting for one of its buttons: the
/// first pressed once all were let go is the answer.
pub fn capture_pad(pressed: impl Fn(Button) -> bool) {
    let mut wait = WAIT.lock().unwrap();
    let Some(w) = wait.as_mut().filter(|w| w.device == Device::Controller) else { return };
    let named: Vec<Button> = PAD_BUTTONS.iter().filter_map(|n| pad_button(n)).collect();
    let down = named.iter().copied().find(|&b| pressed(b));
    if !w.armed {
        w.armed = down.is_none();
        return;
    }
    if let Some(b) = down {
        let i = w.button;
        *wait = None;
        drop(wait);
        assign(&mut live().pads, i, &format!("{b:?}"));
    }
}

/// The controller buttons a PlayStation button can be mapped to.
const PAD_BUTTONS: [&str; 18] = [
    "South", "East", "North", "West", "LeftTrigger", "LeftTrigger2", "RightTrigger", "RightTrigger2", "Select",
    "Start", "LeftThumb", "RightThumb", "DPadUp", "DPadDown", "DPadLeft", "DPadRight", "C", "Z",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every default key and controller button is one the mapping knows,
    /// and no default uses a reserved key.
    #[test]
    fn defaults_are_known() {
        for b in &BUTTONS {
            assert!(b.key.is_empty() || key_code(b.key).is_some(), "{}", b.key);
            assert!(!RESERVED_KEYS.contains(&b.key), "{}", b.key);
            assert!(pad_button(b.pad).is_some(), "{}", b.pad);
        }
        assert_eq!(key_label("KeyZ"), "Z");
        assert_eq!(key_label("ArrowUp"), "Arrow Up");
    }
}
