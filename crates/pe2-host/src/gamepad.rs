//! Game controllers (Xbox, DualShock 4/5 and others, through gilrs, or
//! XInput where gilrs cannot start, as under Proton), read on their own
//! thread into the state the controller emulation picks up.
//!
//! The controller pe2.toml's [input] controller names drives port 1, or by
//! default the one last used. Its buttons map as [input.gamepad] says
//! (by default by position: south = Cross, east = Circle, west = Square,
//! north = Triangle, bumpers = L1/R1, triggers = L2/R2, back = Select,
//! stick clicks = L3/R3; see controls.rs), and its sticks become the
//! DualShock's. [input] vibration = false turns rumble off.
//!
//! A DualShock 4 or DualSense over Bluetooth that another program switched
//! to its extended reports sends gilrs nothing; sony_hid.rs reads those, and
//! they drive port 1 while they come (unless another controller is in use).

use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};
use std::time::Duration;

use gilrs::ff::{BaseEffect, BaseEffectType, Effect, EffectBuilder, Replay, Ticks};
use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};

use crate::xinput::{Pad, XInput};

/// Sony's USB vendor id (DualShock 4, DualSense).
const SONY: u16 = 0x054C;

/// Buttons held on the controller, PSX bit layout (1 = pressed).
pub static BUTTONS: AtomicU16 = AtomicU16::new(0);
/// Stick positions in DualShock wire order (right X, right Y, left X,
/// left Y), one byte each, 0x00 = left/up, 0x80 = centre, 0xFF = right/down.
pub static STICKS: AtomicU32 = AtomicU32::new(0x8080_8080);
/// True while a controller is connected.
pub static CONNECTED: AtomicBool = AtomicBool::new(false);
/// Requested vibration: large motor strength (0-255) in bits 8-15, small
/// motor on in bit 0.
pub static RUMBLE: AtomicU32 = AtomicU32::new(0);

/// A stick axis (-1.0..1.0, up positive for Y) as a DualShock byte.
fn axis_byte(v: f32, invert: bool) -> u8 {
    let v = if invert { -v } else { v };
    (v.clamp(-1.0, 1.0) * 127.5 + 127.5).round() as u8
}

/// A stick's position (x, y) from a round range onto the square one the
/// game expects, keeping its direction: pushed fully in any direction, the
/// larger axis reaches the edge. Modern sticks stop on a circle, so a full
/// diagonal gave each axis only 0.71; the game takes a dead zone off each
/// axis and runs above 29/32 of a full push, and diagonals fell just short
/// of it (Aya walked).
fn square(x: f32, y: f32) -> (f32, f32) {
    let larger = x.abs().max(y.abs());
    if larger < f32::EPSILON {
        return (x, y);
    }
    let scale = x.hypot(y).min(1.0) / larger;
    ((x * scale).clamp(-1.0, 1.0), (y * scale).clamp(-1.0, 1.0))
}

/// How far the left stick goes before the player walks and runs, with
/// modern movement: pe2.toml's [input] stick_walk and stick_run, in parts of
/// its travel. The game's own points are about 0.4 and 0.92 straight, and
/// nearer on the diagonals.
#[derive(Clone, Copy, Debug)]
struct WalkRun {
    walk: f32,
    run: f32,
}

impl WalkRun {
    /// None with neither set (or 0): the stick as the game reads it.
    fn new(walk: Option<i64>, run: Option<i64>) -> Option<WalkRun> {
        let (walk, run) = (walk.filter(|&v| v > 0), run.filter(|&v| v > 0));
        if walk.is_none() && run.is_none() {
            return None;
        }
        let walk = walk.unwrap_or(40).clamp(10, 60);
        let run = run.unwrap_or(92).clamp(walk + 10, 95);
        Some(WalkRun { walk: walk as f32 / 100.0, run: run as f32 / 100.0 })
    }

    /// The left stick (x, y) as one the game walks and runs with from these
    /// points, the same in every direction. `dead` is the dead zone already
    /// taken off it.
    fn apply(self, x: f32, y: f32, dead: f32) -> (f32, f32) {
        // What the game (pad_input.c) compares, in parts of its full scale:
        // the larger axis with 1/4 to walk, the length with 29/32 to run.
        const WALKS: f32 = 0.27;
        const STILL_WALKS: f32 = 0.89;
        const RUNS: f32 = 0.93;
        let length = x.hypot(y);
        let travel = dead + length.min(1.0) * (1.0 - dead);
        if length < f32::EPSILON || travel < self.walk {
            return (0.0, 0.0);
        }
        let (x, y) = (x / length, y / length);
        let larger = x.abs().max(y.abs());
        let between = |from: f32, to: f32, a: f32, b: f32| a + (b - a) * ((travel - from) / (to - from)).min(1.0);
        let wanted = if travel < self.run {
            between(self.walk, self.run, WALKS / larger, STILL_WALKS)
        } else {
            between(self.run, 1.0, RUNS, 1.0 / larger)
        };
        // The game takes 24 of a byte's 127 steps off each axis first.
        let axis = |v: f32| if v == 0.0 { 0.0 } else { v.signum() * ((24.5 + v.abs() * 102.5) / 127.5).min(1.0) };
        (axis(x * wanted), axis(y * wanted))
    }
}

/// Tank controls use forward Y alone for running. Near a full left or
/// right turn, square() puts X at the edge but Y can still say "walk".
/// At centre 128, gameflow.c removes 24 and scales the remaining 103
/// steps towards 1. Y <= 52 means forward (> 1/2), Y <= 10 runs (> 29/32).
/// Only lift a forward walk to the first running byte, never a pure turn.
fn tank_forward(x: u8, y: u8) -> u8 {
    if (x <= 1 || x >= 254) && (11..=52).contains(&y) { 10 } else { y }
}

/// Both sticks in DualShock wire order (see STICKS). `left` gives the left
/// one's travel its walk and run points, with the dead zone taken off it.
fn stick_bytes(value: impl Fn(Axis) -> f32, modern: bool, left: Option<(WalkRun, f32)>) -> u32 {
    // The 16:9 view looks up or down with it too (present.rs).
    crate::present::LOOK_STICK.store(value(Axis::RightStickY).to_bits(), std::sync::atomic::Ordering::Relaxed);
    let (rx, ry) = square(value(Axis::RightStickX), value(Axis::RightStickY));
    let (lx, ly) = (value(Axis::LeftStickX), value(Axis::LeftStickY));
    let (lx, ly) = match left.filter(|_| modern) {
        Some((points, dead)) => points.apply(lx, ly, dead),
        None => square(lx, ly),
    };
    let (x, y) = (axis_byte(lx, false), axis_byte(ly, true));
    u32::from_le_bytes([axis_byte(rx, false), axis_byte(ry, true), x, if modern { y } else { tank_forward(x, y) }])
}

/// How far L2 and R2 go before they count as pressed, in percent of their
/// travel, unless pe2.toml's [input] trigger_press says otherwise: a light
/// press, as the game was made for plain buttons (#48).
pub const TRIGGER_PRESS: i64 = 15;

/// [input] trigger_press as a part of the travel. Above the dead zone gilrs
/// takes off (0.1), and below the end some worn triggers no longer reach.
fn trigger_limit() -> f32 {
    // The Options' setting (pe2.toml's [input] trigger_press at start).
    crate::settings::number(crate::settings::Id::TriggerPress).clamp(15, 95) as f32 / 100.0
}

/// An analog trigger (L2, R2) read as the button it is to the game. gilrs
/// calls it pressed from 0.75 of its travel, and that limit is left alone:
/// it holds for every axis mapped to a button, and some rest halfway (the
/// d-pads of many pads, the two triggers some share), where a lower one
/// would keep them pressed.
#[derive(Clone, Copy, Default)]
struct Trigger {
    /// Whether it rests at 0, by the first value it moved to: an axis that
    /// rests halfway starts there. None until it moves.
    rests_at_zero: Option<bool>,
    pressed: bool,
}

impl Trigger {
    /// One known to rest at 0 (XInput's).
    const AT_ZERO: Trigger = Trigger { rests_at_zero: Some(true), pressed: false };
    /// How far it goes back below the limit before it counts as released.
    const SLACK: f32 = 0.05;

    /// Takes how far it is pulled now (0.0..1.0); returns whether that is a
    /// press, `limit` being where one starts. None for one not known to rest
    /// at 0: gilrs's own limit decides for it.
    fn update(&mut self, travel: f32, limit: f32) -> Option<bool> {
        if travel > 0.0 {
            self.rests_at_zero.get_or_insert(!(0.35..=0.65).contains(&travel));
        }
        self.pressed = travel >= if self.pressed { limit - Self::SLACK } else { limit };
        (self.rests_at_zero == Some(true)).then_some(self.pressed)
    }
}

/// How far `b` of `pad` is pulled, with the dead zone gilrs took off put back.
fn travel(pad: &gilrs::Gamepad, b: Button) -> f32 {
    let value = pad.button_data(b).map_or(0.0, |d| d.value());
    let dead = pad.button_code(b).and_then(|code| pad.deadzone(code)).unwrap_or(0.0);
    if value > 0.0 { dead + value * (1.0 - dead) } else { 0.0 }
}

/// `b` by what its trigger says, when it is one and that is known.
fn by_trigger(b: Button, triggers: [Option<bool>; 2]) -> Option<bool> {
    match b {
        Button::LeftTrigger2 => triggers[0],
        Button::RightTrigger2 => triggers[1],
        _ => None,
    }
}

pub fn start() {
    std::thread::Builder::new().name("gamepad".into()).spawn(run).expect("spawn gamepad thread");
}

fn run() {
    let mut gilrs = match Gilrs::new() {
        Ok(g) => g,
        Err(e) => match XInput::open() {
            Some(x) => {
                eprintln!("pe2: input: gilrs unavailable ({e}); reading controllers through XInput");
                return run_xinput(&x);
            }
            None => {
                eprintln!("pe2: no controller support ({e}); keyboard only");
                return;
            }
        },
    };
    let mut map = crate::controls::gamepad();
    let mut generation = crate::controls::generation();
    let wanted = wanted();
    let mut menu = Menu::new();
    let mut active: Option<GamepadId> = None;
    // Read at each pass (below).
    let mut limit: f32;
    let mut points: Option<WalkRun>;
    // L2 and R2 of the controller last read.
    let mut triggers: (Option<GamepadId>, [Trigger; 2]) = (None, [Trigger::default(); 2]);
    let mut rumble: (u32, Option<Effect>) = (0, None);
    // A Sony controller in its extended reports (sony_hid.rs): its last
    // report, whether it is the one last used, and its L2 and R2.
    crate::sony_hid::start();
    let mut sony_last: Option<crate::sony_hid::Pad> = None;
    let mut sony_used = false;
    let mut sony_triggers = [Trigger::AT_ZERO; 2];
    loop {
        // The Options may change these at any time.
        limit = trigger_limit();
        points = walk_run();
        menu.combo = Menu::combo();
        while let Some(ev) = gilrs.next_event() {
            if let EventType::ButtonPressed(..) = ev.event {
                sony_used = false;
            }
            match ev.event {
                EventType::Connected => {
                    eprintln!("pe2: input: controller connected: {}", gilrs.gamepad(ev.id).name());
                    active.get_or_insert(ev.id);
                }
                EventType::Disconnected if active == Some(ev.id) => active = None,
                // The controller last used takes over port 1, unless one
                // is chosen.
                EventType::ButtonPressed(..) if wanted.is_none() => active = Some(ev.id),
                _ => {}
            }
        }
        // The chosen controller whenever it is connected.
        if let Some(name) = wanted
            && let Some((id, _)) = gilrs.gamepads().find(|(_, g)| g.name() == name)
        {
            active = Some(id);
        }
        if active.is_none_or(|id| gilrs.connected_gamepad(id).is_none()) {
            active = gilrs.gamepads().next().map(|(id, _)| id);
        }

        let pad = active.and_then(|id| gilrs.connected_gamepad(id));
        // The Options' Controller page changed the mapping.
        if generation != crate::controls::generation() {
            generation = crate::controls::generation();
            map = crate::controls::gamepad();
        }

        // A Sony controller gilrs cannot read: used when it is the one
        // gilrs would use, when gilrs has none, or when last pressed.
        let sony = crate::sony_hid::latest();
        if let Some(s) = sony
            && wanted.is_none()
            && s.pressed_since(sony_last).next().is_some()
        {
            sony_used = true;
        }
        sony_last = sony;
        if let Some(s) = sony.filter(|_| sony_used || pad.is_none_or(|p| p.vendor_id() == Some(SONY))) {
            let (l2, r2) = s.triggers();
            let held = [sony_triggers[0].update(l2, limit), sony_triggers[1].update(r2, limit)];
            let pressed = move |b| by_trigger(b, held).unwrap_or_else(|| s.is_pressed(b));
            publish(&map, &mut menu, points.map(|w| (w, 0.0)), Some((pressed, move |a| s.value(a))));
            std::thread::sleep(Duration::from_millis(4));
            continue;
        }

        if triggers.0 != pad.map(|p| p.id()) {
            triggers = (pad.map(|p| p.id()), Default::default());
        }
        let mut read = |n: usize, b| pad.and_then(|p| triggers.1[n].update(travel(&p, b), limit));
        let held = [read(0, Button::LeftTrigger2), read(1, Button::RightTrigger2)];
        let pressed = move |p: gilrs::Gamepad, b| by_trigger(b, held).unwrap_or_else(|| p.is_pressed(b));
        let dead = pad.and_then(|p| p.deadzone(p.axis_code(Axis::LeftStickX)?)).unwrap_or(0.0);
        let left = points.map(|w| (w, dead));
        publish(&map, &mut menu, left, pad.map(|p| (move |b| pressed(p, b), move |a| p.value(a))));

        let want = rumble_wanted();
        if want != rumble.0 {
            rumble = (want, active.and_then(|id| start_rumble(&mut gilrs, id, want)));
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// The controller pe2.toml's [input] controller names, if any.
fn wanted() -> Option<&'static str> {
    crate::config::get().input.controller.as_deref().filter(|n| !n.is_empty() && *n != "auto")
}

/// The vibration asked for, unless the setting is off (it may change at
/// any time, from the pause menu's Options).
fn rumble_wanted() -> u32 {
    let vibration = crate::settings::flag(crate::settings::Id::Vibration);
    if vibration { RUMBLE.load(Ordering::SeqCst) } else { 0 }
}

/// The buttons held together for the pause menu ([input] menu_button:
/// "start_select", the default, "l3_r3" or "off"). Not Guide: Steam keeps
/// it to itself on the Steam Deck, and Windows for its Game Bar.
struct Menu {
    combo: Option<[Button; 2]>,
    /// The buttons are held (and kept from the game).
    held: bool,
}

impl Menu {
    fn new() -> Menu {
        Menu { combo: Menu::combo(), held: false }
    }

    /// The buttons that open the pause menu, as the Options have them.
    fn combo() -> Option<[Button; 2]> {
        match crate::settings::word(crate::settings::Id::MenuButton) {
            "off" => None,
            "l3_r3" => Some([Button::LeftThumb, Button::RightThumb]),
            _ => Some([Button::Start, Button::Select]),
        }
    }
}

/// [input] stick_walk and stick_run.
fn walk_run() -> Option<WalkRun> {
    use crate::settings::{Id, number};
    WalkRun::new(Some(number(Id::StickWalk)), Some(number(Id::StickRun)))
}

/// Port 1's controller, by its buttons and sticks, or none. `left` as in
/// stick_bytes, for modern movement (which may change at any time, from the
/// pause menu's Options).
fn publish(
    map: &[(Button, u16)],
    menu: &mut Menu,
    left: Option<(WalkRun, f32)>,
    pad: Option<(impl Fn(Button) -> bool, impl Fn(Axis) -> f32)>,
) {
    let combo = menu.combo.filter(|c| pad.as_ref().is_some_and(|(pressed, _)| c.iter().all(|&b| pressed(b))));
    if combo.is_some() && !menu.held {
        crate::pause_menu::ask();
    }
    menu.held = combo.is_some();
    match pad {
        Some((pressed, value)) => {
            // The Options' Controller page waits for a button.
            crate::controls::capture_pad(&pressed);
            let held = map
                .iter()
                .filter(|(b, _)| pressed(*b) && !combo.is_some_and(|c| c.contains(b)))
                .fold(0, |a, (_, bit)| a | bit);
            let sticks = stick_bytes(value, crate::controls::modern_movement(), left);
            BUTTONS.store(held, Ordering::SeqCst);
            STICKS.store(sticks, Ordering::SeqCst);
            CONNECTED.store(true, Ordering::SeqCst);
        }
        None => {
            BUTTONS.store(0, Ordering::SeqCst);
            STICKS.store(0x8080_8080, Ordering::SeqCst);
            CONNECTED.store(false, Ordering::SeqCst);
        }
    }
}

/// The same through XInput (see xinput.rs). Polled, with no events: a
/// controller is connected when its slot first reads, and used when one of
/// its buttons goes down.
fn run_xinput(x: &XInput) {
    let mut map = crate::controls::gamepad();
    let mut generation = crate::controls::generation();
    let wanted = wanted();
    let mut menu = Menu::new();
    // Read at each pass (below).
    let mut limit: f32;
    let mut points: Option<WalkRun>;
    let mut triggers = [Trigger::AT_ZERO; 2];
    let mut last: [Option<Pad>; 4] = [None; 4];
    let mut active: Option<usize> = None;
    let mut rumble = (0u32, None::<usize>);
    loop {
        // The Options may change these at any time.
        limit = trigger_limit();
        points = walk_run();
        menu.combo = Menu::combo();
        let now = x.read_all();
        for (slot, pad) in now.iter().enumerate() {
            let Some(pad) = pad else { continue };
            if last[slot].is_none() {
                eprintln!("pe2: input: controller connected: {}", crate::xinput::name(slot));
                active.get_or_insert(slot);
            }
            if wanted.is_none() && pad.pressed_since(last[slot]).next().is_some() {
                active = Some(slot);
            }
        }
        last = now;
        if let Some(name) = wanted
            && let Some(slot) = (0..4).find(|&s| last[s].is_some() && crate::xinput::name(s) == name)
        {
            active = Some(slot);
        }
        if active.is_none_or(|s| last[s].is_none()) {
            active = (0..4).find(|&s| last[s].is_some());
        }

        let pad = active.and_then(|s| last[s]);
        let (l2, r2) = pad.map_or((0.0, 0.0), |p| p.triggers());
        let held = [triggers[0].update(l2, limit), triggers[1].update(r2, limit)];
        let pressed = move |p: Pad, b| by_trigger(b, held).unwrap_or_else(|| p.is_pressed(b));
        let left = points.map(|w| (w, 0.0));
        // The Options' Controller page changed the mapping.
        if generation != crate::controls::generation() {
            generation = crate::controls::generation();
            map = crate::controls::gamepad();
        }
        publish(&map, &mut menu, left, pad.map(|p| (move |b| pressed(p, b), move |a| p.value(a))));

        let want = rumble_wanted();
        if (want, active) != rumble {
            if let Some(old) = rumble.1.filter(|&s| Some(s) != active) {
                x.rumble(old, 0, 0);
            }
            if let Some(slot) = active {
                let large = ((want >> 8) & 0xFF) as u16 * 257;
                let small = if want & 1 != 0 { u16::MAX } else { 0 };
                x.rumble(slot, large, small);
            }
            rumble = (want, active);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// Starts a vibration effect for `want` (see RUMBLE); dropping it stops it.
fn start_rumble(gilrs: &mut Gilrs, id: GamepadId, want: u32) -> Option<Effect> {
    let large = ((want >> 8) & 0xFF) as u16;
    let small = want & 1 != 0;
    if large == 0 && !small {
        return None;
    }
    // Plays until replaced; the game turns the motors off itself.
    let scheduling = Replay { play_for: Ticks::from_ms(60_000), ..Default::default() };
    let mut builder = EffectBuilder::new();
    if large != 0 {
        builder.add_effect(BaseEffect {
            kind: BaseEffectType::Strong { magnitude: large * 257 },
            scheduling,
            envelope: Default::default(),
        });
    }
    if small {
        builder.add_effect(BaseEffect {
            kind: BaseEffectType::Weak { magnitude: u16::MAX },
            scheduling,
            envelope: Default::default(),
        });
    }
    let effect = builder.gamepads(&[id]).finish(gilrs).ok()?;
    effect.play().ok()?;
    Some(effect)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's reading of a stick byte (gameflow.c: centre 0x80, dead
    /// zone 24 raw, then 12 fraction bits).
    fn game_axis(byte: u8) -> i32 {
        let delta = i32::from(byte) - 0x80;
        match delta {
            d if d.abs() <= 24 => 0,
            _ if byte <= 1 => -4096,
            _ if byte >= 254 => 4096,
            d if d < 0 => ((d + 24) << 12) / (0x80 - 24 - 1),
            d => ((d - 24) << 12) / ((0xFE - 24) - 0x80),
        }
    }

    #[test]
    fn tank_turns_keep_running_only_at_full_deflection() {
        for x in 0..=255u8 {
            for y in 0..=255u8 {
                let forward = game_axis(y) < -2048;
                let run = game_axis(y) < -3712;
                let out = tank_forward(x, y);
                if game_axis(x).abs() == 4096 && forward && !run {
                    assert!(game_axis(out) < -3712);
                } else {
                    assert_eq!(out, y);
                }
            }
        }
    }

    #[test]
    fn full_turn_only_changes_tank_forward_strength() {
        for deg in 0..360 {
            let a = (deg as f32).to_radians();
            let read = |axis| match axis {
                Axis::LeftStickX | Axis::RightStickX => a.sin(),
                _ => a.cos(),
            };
            let tank = stick_bytes(read, false, None).to_le_bytes();
            let modern = stick_bytes(read, true, None).to_le_bytes();
            assert_eq!(&modern[..2], &modern[2..]);
            assert_eq!(&tank[..3], &modern[..3]);
            if game_axis(modern[3]) < -2048 {
                assert!(game_axis(tank[3]) < -3712, "{deg}");
            } else {
                assert_eq!(tank[3], modern[3]);
            }
        }
    }

    /// What modern movement does with the left stick pushed `travel` (of
    /// 100) toward `deg`: 0 stands, 1 walks, 2 runs (the fork's pad_input.c).
    fn moves(points: WalkRun, travel: i32, deg: i32, dead: f32) -> i32 {
        let a = (deg as f32).to_radians();
        let r = ((travel as f32 / 100.0 - dead) / (1.0 - dead)).max(0.0);
        let bytes = stick_bytes(
            |axis| match axis {
                Axis::LeftStickX => r * a.cos(),
                Axis::LeftStickY => r * a.sin(),
                _ => 0.0,
            },
            true,
            Some((points, dead)),
        )
        .to_le_bytes();
        let (x, y) = (game_axis(bytes[2]), game_axis(bytes[3]));
        if x.abs() < 1024 && y.abs() < 1024 {
            0
        } else if ((x * x + y * y) as f64).sqrt() as i32 > 4096 * 29 / 32 {
            2
        } else {
            1
        }
    }

    /// The player walks and runs from where the settings say, in every
    /// direction, whatever dead zone was taken off.
    #[test]
    fn walks_and_runs_from_the_set_points() {
        for (walk, run) in [(15, 60), (20, 50), (40, 92), (50, 60), (10, 95)] {
            let points = WalkRun::new(Some(walk), Some(run)).unwrap();
            for (deg, dead) in (0..360).step_by(5).flat_map(|d| [(d, 0.0), (d, 0.1)]) {
                for travel in 0..=100 {
                    // Not on the points themselves, for the rounding.
                    if i64::from(travel) == walk || i64::from(travel) == run {
                        continue;
                    }
                    let want = i32::from(i64::from(travel) > walk) + i32::from(i64::from(travel) > run);
                    assert_eq!(moves(points, travel, deg, dead), want, "{points:?}: {travel}% at {deg}, {dead}");
                }
            }
        }
    }

    /// Nothing set leaves the stick alone; one set, or two too close, still
    /// leave room to walk.
    #[test]
    fn walk_and_run_points_are_kept_apart() {
        assert!(WalkRun::new(None, None).is_none() && WalkRun::new(Some(0), Some(0)).is_none());
        for (walk, run) in [(Some(60), Some(20)), (None, Some(30)), (Some(60), None), (Some(900), Some(-5))] {
            let w = WalkRun::new(walk, run).unwrap();
            assert!(w.run - w.walk > 0.09 && w.run <= 0.95, "{w:?}");
        }
    }

    fn presses(limit: f32, travel: &[f32]) -> Vec<Option<bool>> {
        let mut t = Trigger::default();
        travel.iter().map(|&v| t.update(v, limit)).collect()
    }

    /// A trigger is pressed from the limit on, and lets go once below it.
    #[test]
    fn triggers_press_at_the_limit() {
        let (no, yes) = (Some(false), Some(true));
        assert_eq!(presses(0.15, &[0.0, 0.11, 0.16, 0.5, 0.12, 0.0]), [None, no, yes, yes, yes, no]);
        // Later than gilrs's own limit.
        assert_eq!(presses(0.9, &[0.2, 0.8, 0.95, 0.86, 0.8]), [no, no, yes, yes, no]);
        // A digital one, or one pulled between two reads.
        assert_eq!(presses(0.15, &[0.0, 1.0, 0.0]), [None, yes, no]);
    }

    /// An axis that rests halfway is left to gilrs's limit.
    #[test]
    fn halfway_triggers_are_left_alone() {
        assert_eq!(presses(0.15, &[0.0, 0.5, 0.5, 1.0, 0.5, 0.0, 0.5]), [None; 7]);
    }

    /// A full push runs in every direction, diagonals included (the game
    /// runs above 29/32 of full scale), and a slight one stays a walk.
    #[test]
    fn full_diagonals_run() {
        let run = 4096 * 29 / 32;
        for deg in (0..360).step_by(15) {
            let a = (deg as f32).to_radians();
            let push = |r: f32| {
                let (x, y) = square(r * a.cos(), r * a.sin());
                let (gx, gy) = (game_axis(axis_byte(x, false)), game_axis(axis_byte(y, true)));
                ((gx * gx + gy * gy) as f64).sqrt() as i32
            };
            assert!(push(1.0) > run, "{deg} degrees: {}", push(1.0));
            assert!(push(0.6) < run, "{deg} degrees at 0.6: {}", push(0.6));
        }
        assert_eq!(square(0.0, 0.0), (0.0, 0.0));
        assert_eq!(square(0.5, 0.0), (0.5, 0.0));
    }
}
