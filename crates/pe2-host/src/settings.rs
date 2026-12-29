//! The settings the pause menu's Options change while the game runs (the
//! fork's src/main/pc/menu.c draws them in the game's own panels): each with
//! its label, choices, place in pe2.toml and current value, which the code
//! that uses it reads here instead of from config.rs. Most take effect at
//! once; those that cannot (the internal resolution, the fonts) show
//! "(restart)" once changed. Changes are written to pe2.toml when a
//! category's panel closes, keeping everything else in it.
//!
//! The menu asks for categories, rows, labels and choices through the
//! pc_options_* functions; their texts pass through the menus'
//! translations like the game's (mods/strings.rs).

use std::ffi::CString;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A choice: its label and the value pe2.toml holds for it.
#[derive(Clone, Copy)]
enum Value {
    Bool(bool),
    Int(i64),
    Str(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Id {
    Scale,
    Interpolation,
    TextureFilter,
    BackgroundFilter,
    Crt,
    IntegerScaling,
    Widescreen,
    Fullscreen,
    HdFonts,
    Volume,
    Movement,
    QuickTurn,
    Vibration,
    StickWalk,
    StickRun,
    TriggerPress,
    MenuButton,
    AlwaysCritical,
    InfiniteHp,
    OneHitKill,
    InfiniteMp,
    InfiniteAmmo,
    ExpMultiplier,
    BpMultiplier,
    RecoveryMultiplier,
    RestoreAfterBattle,
    FastCameraChanges,
    SkipIntro,
    InstantText,
    FastDoors,
    UnifiedBoxes,
    BiggerInventory,
    FullToBox,
    StackItems,
    SaveAnywhere,
    FullNewGamePlus,
}

struct Def {
    id: Id,
    category: usize,
    label: &'static str,
    section: &'static str,
    key: &'static str,
    choices: &'static [(&'static str, Value)],
    /// The choice when pe2.toml has none.
    default: usize,
    /// Takes effect at once (else at the next start).
    live: bool,
}

const ON_OFF: &[(&str, Value)] = &[("Off", Value::Bool(false)), ("On", Value::Bool(true))];
const MULTIPLIERS: &[(&str, Value)] = &[
    ("x1", Value::Int(1)),
    ("x2", Value::Int(2)),
    ("x3", Value::Int(3)),
    ("x5", Value::Int(5)),
    ("x10", Value::Int(10)),
];

const CATEGORIES: [&str; 5] = ["Video", "Audio", "Controls", "Gameplay", "Cheats"];

const DEFS: &[Def] = &[
    Def {
        id: Id::Scale,
        category: 0,
        label: "Resolution",
        section: "video",
        key: "scale",
        choices: &[
            ("1x", Value::Int(1)),
            ("2x", Value::Int(2)),
            ("3x", Value::Int(3)),
            ("4x", Value::Int(4)),
            ("5x", Value::Int(5)),
            ("6x", Value::Int(6)),
            ("7x", Value::Int(7)),
            ("8x", Value::Int(8)),
        ],
        default: 3,
        live: false,
    },
    Def {
        id: Id::Interpolation,
        category: 0,
        label: "60 fps motion",
        section: "video",
        key: "frame_interpolation",
        choices: ON_OFF,
        default: 1,
        live: true,
    },
    Def {
        id: Id::TextureFilter,
        category: 0,
        label: "3D textures",
        section: "video",
        key: "texture_filter",
        choices: &[("Sharp", Value::Str("nearest")), ("Smooth", Value::Str("bilinear"))],
        default: 0,
        live: true,
    },
    Def {
        id: Id::BackgroundFilter,
        category: 0,
        label: "Backgrounds",
        section: "video",
        key: "background_filter",
        choices: &[("Sharp", Value::Str("nearest")), ("Smooth", Value::Str("bicubic"))],
        default: 0,
        live: true,
    },
    Def {
        id: Id::Crt,
        category: 0,
        label: "CRT look",
        section: "video",
        key: "crt",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::IntegerScaling,
        category: 0,
        label: "Integer scaling",
        section: "video",
        key: "integer_scaling",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::Widescreen,
        category: 0,
        label: "Widescreen 16:9",
        section: "video",
        key: "widescreen",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::Fullscreen,
        category: 0,
        label: "Full screen",
        section: "video",
        key: "fullscreen",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::HdFonts,
        category: 0,
        label: "HD fonts",
        section: "video",
        key: "hd_fonts",
        choices: ON_OFF,
        default: 1,
        live: false,
    },
    Def {
        id: Id::Volume,
        category: 1,
        label: "Volume",
        section: "audio",
        key: "volume",
        choices: &[
            ("0%", Value::Int(0)),
            ("10%", Value::Int(10)),
            ("20%", Value::Int(20)),
            ("30%", Value::Int(30)),
            ("40%", Value::Int(40)),
            ("50%", Value::Int(50)),
            ("60%", Value::Int(60)),
            ("70%", Value::Int(70)),
            ("80%", Value::Int(80)),
            ("90%", Value::Int(90)),
            ("100%", Value::Int(100)),
        ],
        default: 10,
        live: true,
    },
    Def {
        id: Id::Movement,
        category: 2,
        label: "Movement",
        section: "input",
        key: "movement",
        choices: &[("Tank", Value::Str("tank")), ("Modern", Value::Str("modern"))],
        default: 0,
        live: true,
    },
    Def {
        id: Id::QuickTurn,
        category: 2,
        label: "Quick turn",
        section: "input",
        key: "quick_turn",
        choices: ON_OFF,
        default: 1,
        live: true,
    },
    Def {
        id: Id::Vibration,
        category: 2,
        label: "Vibration",
        section: "input",
        key: "vibration",
        choices: ON_OFF,
        default: 1,
        live: true,
    },
    Def {
        id: Id::StickWalk,
        category: 2,
        label: "Stick walks at",
        section: "input",
        key: "stick_walk",
        choices: &[
            ("Original", Value::Int(0)),
            ("15%", Value::Int(15)),
            ("20%", Value::Int(20)),
            ("30%", Value::Int(30)),
            ("40%", Value::Int(40)),
            ("50%", Value::Int(50)),
        ],
        default: 0,
        live: true,
    },
    Def {
        id: Id::StickRun,
        category: 2,
        label: "Stick runs at",
        section: "input",
        key: "stick_run",
        choices: &[
            ("Original", Value::Int(0)),
            ("50%", Value::Int(50)),
            ("60%", Value::Int(60)),
            ("70%", Value::Int(70)),
            ("80%", Value::Int(80)),
            ("90%", Value::Int(90)),
        ],
        default: 0,
        live: true,
    },
    Def {
        id: Id::TriggerPress,
        category: 2,
        label: "L2/R2 press at",
        section: "input",
        key: "trigger_press",
        choices: &[
            ("15%", Value::Int(15)),
            ("30%", Value::Int(30)),
            ("45%", Value::Int(45)),
            ("60%", Value::Int(60)),
            ("75%", Value::Int(75)),
            ("90%", Value::Int(90)),
        ],
        default: 0,
        live: true,
    },
    Def {
        id: Id::MenuButton,
        category: 2,
        label: "Pause buttons",
        section: "input",
        key: "menu_button",
        choices: &[
            ("Start+Select", Value::Str("start_select")),
            ("L3+R3", Value::Str("l3_r3")),
            ("Off", Value::Str("off")),
        ],
        default: 0,
        live: true,
    },
    Def {
        id: Id::FastCameraChanges,
        category: 3,
        label: "Fast camera changes",
        section: "gameplay",
        key: "fast_camera_changes",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::SkipIntro,
        category: 3,
        label: "Skip intro",
        section: "gameplay",
        key: "skip_intro",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::InstantText,
        category: 3,
        label: "Instant text",
        section: "gameplay",
        key: "instant_text",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::FastDoors,
        category: 3,
        label: "Fast doors",
        section: "gameplay",
        key: "fast_doors",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::UnifiedBoxes,
        category: 3,
        label: "Unified item boxes",
        section: "gameplay",
        key: "unified_boxes",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::BiggerInventory,
        category: 3,
        label: "Bigger inventory",
        section: "gameplay",
        key: "bigger_inventory",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::FullToBox,
        category: 3,
        label: "Full inventory to box",
        section: "gameplay",
        key: "full_to_box",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::StackItems,
        category: 3,
        label: "Stack items",
        section: "gameplay",
        key: "stack_items",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::SaveAnywhere,
        category: 3,
        label: "Save anywhere",
        section: "gameplay",
        key: "save_anywhere",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::FullNewGamePlus,
        category: 3,
        label: "Full New Game+",
        section: "gameplay",
        key: "full_new_game_plus",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::AlwaysCritical,
        category: 4,
        label: "Always critical",
        section: "cheats",
        key: "always_critical",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::InfiniteHp,
        category: 4,
        label: "Infinite HP",
        section: "cheats",
        key: "infinite_hp",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::OneHitKill,
        category: 4,
        label: "One-hit kills",
        section: "cheats",
        key: "one_hit_kill",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::InfiniteMp,
        category: 4,
        label: "Infinite MP",
        section: "cheats",
        key: "infinite_mp",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
    Def {
        id: Id::InfiniteAmmo,
        category: 4,
        label: "Infinite ammo",
        section: "cheats",
        key: "infinite_ammo",
        choices: &[
            ("Off", Value::Str("off")),
            ("No reload", Value::Str("no_reload")),
            ("Spare rounds", Value::Str("spare_rounds")),
        ],
        default: 0,
        live: true,
    },
    Def {
        id: Id::ExpMultiplier,
        category: 4,
        label: "EXP",
        section: "cheats",
        key: "exp_multiplier",
        choices: MULTIPLIERS,
        default: 0,
        live: true,
    },
    Def {
        id: Id::BpMultiplier,
        category: 4,
        label: "BP",
        section: "cheats",
        key: "bp_multiplier",
        choices: MULTIPLIERS,
        default: 0,
        live: true,
    },
    Def {
        id: Id::RecoveryMultiplier,
        category: 4,
        label: "HP/MP recovery",
        section: "cheats",
        key: "recovery_multiplier",
        choices: MULTIPLIERS,
        default: 0,
        live: true,
    },
    Def {
        id: Id::RestoreAfterBattle,
        category: 4,
        label: "Heal after battle",
        section: "cheats",
        key: "restore_after_battle",
        choices: ON_OFF,
        default: 0,
        live: true,
    },
];

/// Each setting's choice now, and at start (what a restart setting runs with).
struct State {
    now: Vec<AtomicUsize>,
    start: Vec<usize>,
}

fn state() -> &'static State {
    static STATE: OnceLock<State> = OnceLock::new();
    STATE.get_or_init(|| {
        let start: Vec<usize> = DEFS.iter().map(from_config).collect();
        State { now: start.iter().map(|&c| AtomicUsize::new(c)).collect(), start }
    })
}

/// A setting's choice as pe2.toml has it (the nearest number for numbers).
fn from_config(def: &Def) -> usize {
    let c = crate::config::get();
    let found: Option<Value> = match def.id {
        Id::Scale => c.video.scale.map(|v| Value::Int(v.into())),
        Id::Interpolation => c.video.frame_interpolation.map(Value::Bool),
        Id::TextureFilter => c.video.texture_filter.as_deref().map(|s| Value::Str(leak(s))),
        Id::BackgroundFilter => c.video.background_filter.as_deref().map(|s| Value::Str(leak(s))),
        Id::Crt => c.video.crt.map(Value::Bool),
        Id::IntegerScaling => c.video.integer_scaling.map(Value::Bool),
        Id::Widescreen => c.video.widescreen.map(Value::Bool),
        Id::Fullscreen => c.video.fullscreen.map(Value::Bool),
        Id::HdFonts => c.video.hd_fonts.map(Value::Bool),
        Id::Volume => c.audio.volume.map(|v| Value::Int(v.into())),
        Id::Movement => c.input.movement.as_deref().map(|s| Value::Str(leak(s.trim()))),
        Id::QuickTurn => c.input.quick_turn.map(Value::Bool),
        Id::Vibration => c.input.vibration.map(Value::Bool),
        Id::StickWalk => c.input.stick_walk.map(Value::Int),
        Id::StickRun => c.input.stick_run.map(Value::Int),
        Id::TriggerPress => c.input.trigger_press.map(Value::Int),
        Id::MenuButton => c.input.menu_button.as_deref().map(|s| Value::Str(leak(s.trim()))),
        Id::AlwaysCritical => c.cheats.always_critical.map(Value::Bool),
        Id::InfiniteHp => c.cheats.infinite_hp.map(Value::Bool),
        Id::OneHitKill => c.cheats.one_hit_kill.map(Value::Bool),
        Id::InfiniteMp => c.cheats.infinite_mp.map(Value::Bool),
        Id::ExpMultiplier => c.cheats.exp_multiplier.map(|v| Value::Int(v.into())),
        Id::BpMultiplier => c.cheats.bp_multiplier.map(|v| Value::Int(v.into())),
        Id::InfiniteAmmo => c.cheats.infinite_ammo.as_ref().map(|a| match a {
            crate::config::AmmoCheat::Flag(false) => Value::Str("off"),
            crate::config::AmmoCheat::Flag(true) => Value::Str("no_reload"),
            crate::config::AmmoCheat::Mode(s) => Value::Str(leak(s.trim())),
        }),
        Id::RecoveryMultiplier => c.cheats.recovery_multiplier.map(|v| Value::Int(v.into())),
        Id::RestoreAfterBattle => c.cheats.restore_after_battle.map(Value::Bool),
        Id::FastCameraChanges => c.gameplay.fast_camera_changes.map(Value::Bool),
        Id::SkipIntro => c.gameplay.skip_intro.map(Value::Bool),
        Id::InstantText => c.gameplay.instant_text.map(Value::Bool),
        Id::FastDoors => c.gameplay.fast_doors.map(Value::Bool),
        Id::UnifiedBoxes => c.gameplay.unified_boxes.map(Value::Bool),
        Id::BiggerInventory => c.gameplay.bigger_inventory.map(Value::Bool),
        Id::FullToBox => c.gameplay.full_to_box.map(Value::Bool),
        Id::StackItems => c.gameplay.stack_items.map(Value::Bool),
        Id::SaveAnywhere => c.gameplay.save_anywhere.map(Value::Bool),
        Id::FullNewGamePlus => c.gameplay.full_new_game_plus.map(Value::Bool),
    };
    let Some(found) = found else { return def.default };
    let distance = |v: &Value| -> i64 {
        match (v, &found) {
            (Value::Bool(a), Value::Bool(b)) => i64::from(a != b),
            (Value::Int(a), Value::Int(b)) => (a - b).abs(),
            (Value::Str(a), Value::Str(b)) => i64::from(a != b),
            _ => i64::MAX,
        }
    };
    let best = (0..def.choices.len()).min_by_key(|&i| distance(&def.choices[i].1)).unwrap_or(def.default);
    if distance(&def.choices[best].1) == i64::MAX { def.default } else { best }
}

/// A text read once from pe2.toml, kept for as long as the game runs.
fn leak(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

fn def(id: Id) -> (usize, &'static Def) {
    DEFS.iter().enumerate().find(|(_, d)| d.id == id).expect("every setting is defined")
}

fn value(id: Id) -> Value {
    let (i, d) = def(id);
    d.choices[state().now[i].load(Ordering::Relaxed).min(d.choices.len() - 1)].1
}

/// A setting that is on or off.
pub fn flag(id: Id) -> bool {
    matches!(value(id), Value::Bool(true))
}

/// A setting that is a number.
pub fn number(id: Id) -> i64 {
    match value(id) {
        Value::Int(n) => n,
        _ => 0,
    }
}

/// A setting that is a word ("bilinear", "modern").
pub fn word(id: Id) -> &'static str {
    match value(id) {
        Value::Str(s) => s,
        _ => "",
    }
}

/// Sets a setting from elsewhere (Alt+Enter's full screen).
pub fn set_flag(id: Id, on: bool) {
    let (i, d) = def(id);
    if let Some(c) = d.choices.iter().position(|ch| matches!(ch.1, Value::Bool(b) if b == on)) {
        state().now[i].store(c, Ordering::Relaxed);
    }
}

/// The rows of category `category`: indices into DEFS.
fn rows(category: i32) -> Vec<usize> {
    DEFS.iter().enumerate().filter(|(_, d)| d.category as i32 == category).map(|(i, _)| i).collect()
}

/// What each category holds, shown in the help box of the game's menu.
const CATEGORY_HELP: [&str; 8] = [
    "Resolution, filters, 16:9 and full screen.",
    "The sound's volume.",
    "Movement, vibration and the\nanalog sticks and triggers.",
    "The key for each button.",
    "The controller button for each\nbutton.",
    "PE2PC's quality-of-life changes.",
    "Cheats. Off by default.",
    "Turn mods on or off and set\nwhich wins. Restart to apply.",
];

/// A row's help, shown in the help box of the game's menu: two short lines.
fn help(id: Id) -> &'static str {
    match id {
        Id::Scale => "How sharp the game is drawn,\nas a multiple of the console's.",
        Id::Interpolation => "Draws frames in between:\n60 fps motion.",
        Id::TextureFilter => "Smooths the 3D models' textures.",
        Id::BackgroundFilter => "Smooths the rooms' backgrounds.",
        Id::Crt => "Scanlines and the glow of a\nCRT television.",
        Id::IntegerScaling => "Scales by whole numbers only:\neven pixels, black borders.",
        Id::Widescreen => "Shows more of each room to\nthe sides, for 16:9 screens.",
        Id::Fullscreen => "Borderless full screen.",
        Id::HdFonts => "Redraws the menus' font and\ncaptions in high definition.",
        Id::Volume => "The sound's volume.",
        Id::Movement => "Tank: up walks forward. Modern:\nwhere you point, from the camera.",
        Id::QuickTurn => "Down and run together turn\nAya around.",
        Id::Vibration => "Lets the controller vibrate.",
        Id::StickWalk => "How far the left stick goes before\nAya walks (modern movement).",
        Id::StickRun => "How far the left stick goes before\nAya runs (modern movement).",
        Id::TriggerPress => "How far L2 and R2 go before\nthey count as pressed.",
        Id::MenuButton => "The controller buttons held\ntogether for this menu.",
        Id::FastCameraChanges => "Cuts between camera angles\nwithout waiting.",
        Id::SkipIntro => "Starts at the title screen,\nwithout the opening movies.",
        Id::InstantText => "Shows each message whole\nat once.",
        Id::FastDoors => "Shortens the door animations\nbetween rooms.",
        Id::UnifiedBoxes => "Every item box holds the\nsame items.",
        Id::BiggerInventory => "More rows in the inventory.",
        Id::FullToBox => "With a full inventory, a picked\nup item goes to the box.",
        Id::StackItems => "Items of a kind share one row.",
        Id::SaveAnywhere => "Save from this pause menu,\nwherever you are.",
        Id::FullNewGamePlus => "A replay keeps the items, PE,\nmaximum HP and MP and the BP.",
        Id::AlwaysCritical => "Every hit is a critical hit.",
        Id::InfiniteHp => "Aya takes no damage.",
        Id::OneHitKill => "Every enemy falls in one hit.",
        Id::InfiniteMp => "Parasite Energy costs no MP.",
        Id::InfiniteAmmo => "No reload: the magazine never\nempties. Spare rounds: reloads\ncost no carried rounds.",
        Id::ExpMultiplier => "Multiplies the EXP a battle\ngives.",
        Id::BpMultiplier => "Multiplies the BP a battle\ngives.",
        Id::RecoveryMultiplier => "Multiplies the HP and MP your\narmour recovers after a battle.",
        Id::RestoreAfterBattle => "Full HP and MP after each\nbattle won.",
    }
}

/// Texts handed to the game: made once each, kept while it runs (the menu
/// draws them every frame).
fn text(s: &str) -> *const u8 {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static TEXTS: OnceLock<Mutex<HashMap<String, CString>>> = OnceLock::new();
    let mut texts = TEXTS.get_or_init(Default::default).lock().unwrap();
    texts
        .entry(s.to_string())
        .or_insert_with(|| CString::new(crate::mods::strings::encode(s)).unwrap_or_default())
        .as_ptr()
        .cast()
}

/// Every text the menu's options show, for translators (the extract's
/// dumps/strings/pc/options.toml).
pub fn texts() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = vec!["OPTIONS", "(restart)"];
    out.extend(CATEGORIES);
    out.extend(CATEGORIES.iter().map(|c| leak(&c.to_uppercase())));
    out.extend(CATEGORY_HELP);
    out.extend(RESTART_TEXTS);
    out.extend(MODS_TEXTS);
    out.extend(MODS_ACTIONS.iter().flat_map(|a| [a.label(), a.help()]));
    out.push("Installed:");
    out.extend(BINDING_TEXTS);
    out.extend(BINDING_HEADERS);
    out.extend(BINDING_TEXTS[..2].iter().map(|t| leak(&t.to_uppercase())));
    out.extend(crate::controls::BUTTONS.iter().map(|b| b.label));
    out.extend(PAD_MENU_LABELS.iter().map(|l| l.1));
    out.push(leak(&MODS_TEXTS[MODS_NAME].to_uppercase()));
    for d in DEFS {
        out.push(d.label);
        out.extend(d.choices.iter().map(|c| c.0));
        out.push(help(d.id));
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|t| seen.insert(*t));
    out
}

// ---- the menu's side (src/main/pc/menu.c) ----

/// How many categories there are.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_categories() -> i32 {
    CATEGORY_HELP.len() as i32
}

/// Category `category`'s name: in the list ("Video"), or as a panel's title
/// ("VIDEO").
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_category(category: i32, title: i32) -> *const u8 {
    let _g = crate::runtime::irq::guard();
    let name = match category {
        MODS_CATEGORY => MODS_TEXTS[MODS_NAME],
        KEYS_CATEGORY => BINDING_TEXTS[KEYBOARD_NAME],
        PADS_CATEGORY => BINDING_TEXTS[CONTROLLER_NAME],
        _ => CATEGORIES.get(defs(category) as usize).copied().unwrap_or(""),
    };
    if title != 0 { text(&name.to_uppercase()) } else { text(name) }
}

/// How many rows category `category` has.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_count(category: i32) -> i32 {
    let _g = crate::runtime::irq::guard();
    if category == MODS_CATEGORY {
        return (mods_first() + mods_menu().rows.len()) as i32;
    }
    if let Some(device) = binding_device(category) {
        return binding_count(device);
    }
    rows(defs(category)).len() as i32
}

/// A row's label.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_label(category: i32, row: i32) -> *const u8 {
    let _g = crate::runtime::irq::guard();
    if category == MODS_CATEGORY {
        return match mods_row(row) {
            ModsRow::Use => text(MODS_TEXTS[MODS_USE]),
            ModsRow::Action(a) => text(a.label()),
            ModsRow::Mod(k) => mods_menu().rows.get(k).map_or_else(|| text(""), |m| text(&m.name)),
        };
    }
    if let Some(device) = binding_device(category) {
        return text(binding_label(device, row));
    }
    rows(defs(category)).get(row as usize).map_or_else(|| text(""), |&i| text(DEFS[i].label))
}

/// A category's help, for the game menu's help box.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_category_help(category: i32) -> *const u8 {
    let _g = crate::runtime::irq::guard();
    text(CATEGORY_HELP.get(category as usize).copied().unwrap_or(""))
}

/// A row's help, for the game menu's help box.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_help(category: i32, row: i32) -> *const u8 {
    let _g = crate::runtime::irq::guard();
    if category == MODS_CATEGORY {
        return match mods_row(row) {
            ModsRow::Use => text(MODS_TEXTS[MODS_USE_HELP]),
            ModsRow::Action(a) => match mods_status(a) {
                Some(status) => text(&format!("{}\n{status}", crate::mods::strings::translated(a.help()))),
                None => text(a.help()),
            },
            ModsRow::Mod(k) => mods_menu().rows.get(k).map_or_else(
                || text(""),
                |m| {
                    let hint = crate::mods::strings::translated(MODS_TEXTS[MODS_MOVE_HELP]);
                    if m.about.is_empty() { text(&hint) } else { text(&format!("{hint}\n{}", m.about)) }
                },
            ),
        };
    }
    if let Some(device) = binding_device(category) {
        return text(binding_help(device, row));
    }
    rows(defs(category)).get(row as usize).map_or_else(|| text(""), |&i| text(help(DEFS[i].id)))
}

/// A row's choice `choice` (its current one for -1), or NULL past the last:
/// for measuring them all.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_choice(category: i32, row: i32, choice: i32) -> *const u8 {
    let _g = crate::runtime::irq::guard();
    if category == MODS_CATEGORY {
        let on = match mods_row(row) {
            ModsRow::Action(a) => {
                return if choice < 0 { text(if mods_busy(a) { "..." } else { "" }) } else { std::ptr::null() };
            }
            _ => match mods_row_on(row) {
                Some(on) => on,
                None => return std::ptr::null(),
            },
        };
        let c = if choice < 0 { usize::from(on) } else { choice as usize };
        return ON_OFF.get(c).map_or(std::ptr::null(), |ch| text(ch.0));
    }
    if let Some(device) = binding_device(category) {
        return binding_choice(device, row, choice).map_or(std::ptr::null(), |t| text(&t));
    }
    let Some(&i) = rows(defs(category)).get(row as usize) else { return std::ptr::null() };
    let d = &DEFS[i];
    let c = if choice < 0 { state().now[i].load(Ordering::Relaxed) } else { choice as usize };
    d.choices.get(c).map_or(std::ptr::null(), |ch| text(ch.0))
}

/// Whether a row's change waits for a restart; with `ever`, whether one
/// could (to lay the row out).
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_needs_restart(category: i32, row: i32, ever: i32) -> i32 {
    let _g = crate::runtime::irq::guard();
    if category == MODS_CATEGORY {
        let m = mods_menu();
        return i32::from(match mods_row(row) {
            ModsRow::Use => ever != 0 || m.use_now != m.use_start,
            ModsRow::Action(_) => false,
            ModsRow::Mod(k) => m.rows.get(k).is_some_and(|r| ever != 0 || r.now != r.start || r.was_at != k),
        });
    }
    let Some(&i) = rows(defs(category)).get(row as usize) else { return 0 };
    i32::from(!DEFS[i].live && (ever != 0 || state().now[i].load(Ordering::Relaxed) != state().start[i]))
}

/// "(restart)", as the menu shows it beside such a change.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_restart_text() -> *const u8 {
    let _g = crate::runtime::irq::guard();
    text("(restart)")
}

/// Moves a row's choice by `delta`: two choices take turns, a scale (the
/// volume, the resolution) stops at its ends.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_change(category: i32, row: i32, delta: i32) {
    let _g = crate::runtime::irq::guard();
    if category == MODS_CATEGORY {
        let mut m = mods_menu();
        match mods_row(row) {
            ModsRow::Use => m.use_now = !m.use_now,
            ModsRow::Action(_) => {}
            ModsRow::Mod(k) => {
                if let Some(r) = m.rows.get_mut(k) {
                    r.now = !r.now;
                }
            }
        }
        return;
    }
    if binding_device(category).is_some() {
        return; // Confirm changes those (pc_options_activate)
    }
    let Some(&i) = rows(defs(category)).get(row as usize) else { return };
    let n = DEFS[i].choices.len() as i32;
    let now = state().now[i].load(Ordering::Relaxed) as i32;
    let next = if n == 2 { (now + delta).rem_euclid(n) } else { (now + delta).clamp(0, n - 1) };
    state().now[i].store(next as usize, Ordering::Relaxed);
}

/// Writes the settings into pe2.toml (a category's panel closed).
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_save() {
    let _g = crate::runtime::irq::guard();
    if let Err(e) = save() {
        eprintln!("pe2: settings: {e}");
    }
}

/// The restart prompt's texts: 0 its title, 1 "Later", 2 "Restart now",
/// 3 its help (in the game menu's help box).
const RESTART_TEXTS: [&str; 4] =
    ["RESTART THE GAME?", "Later", "Restart now", "Some changes need a restart.\nUnsaved progress is lost."];

#[unsafe(no_mangle)]
pub extern "C" fn pc_options_restart_prompt_text(which: i32) -> *const u8 {
    let _g = crate::runtime::irq::guard();
    text(RESTART_TEXTS.get(which as usize).copied().unwrap_or(""))
}

/// The restart settings' choices when the player last answered Later: the
/// prompt asks again only after another change.
static DECLINED: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

fn restart_choices() -> Vec<usize> {
    let s = state();
    let mut out: Vec<usize> = DEFS
        .iter()
        .enumerate()
        .map(|(i, d)| if d.live { s.start[i] } else { s.now[i].load(Ordering::Relaxed) })
        .collect();
    // The mods' (all wait for a restart): on, then each mod's place and on.
    let m = mods_menu();
    out.push(usize::from(m.use_now));
    out.extend(m.rows.iter().flat_map(|r| [r.was_at, usize::from(r.now)]));
    out
}

/// What restart_choices gives with nothing changed.
fn start_choices() -> Vec<usize> {
    let mut out = state().start.clone();
    let m = mods_menu();
    out.push(usize::from(m.use_start));
    let mut rows: Vec<&ModRow> = m.rows.iter().collect();
    rows.sort_by_key(|r| r.was_at);
    out.extend(rows.iter().flat_map(|r| [r.was_at, usize::from(r.start)]));
    out
}

/// Whether leaving the Options should ask to restart: a setting that takes
/// effect at start was changed, and not since a Later.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_restart_pending() -> i32 {
    let _g = crate::runtime::irq::guard();
    let now = restart_choices();
    let declined = DECLINED.lock().unwrap();
    i32::from(now != start_choices() && *declined != now)
}

/// The player answered Later.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_restart_later() {
    let _g = crate::runtime::irq::guard();
    *DECLINED.lock().unwrap() = restart_choices();
}

/// Restart now: the settings written, the game started again as it was
/// (its arguments, its folder, its environment: the discs, RecompLauncher's
/// data folder), and this one ended.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_restart() {
    if let Err(e) = save() {
        eprintln!("pe2: settings: {e}");
    }
    match restart() {
        Ok(()) => crate::logfile::exit(0),
        Err(e) => eprintln!("pe2: restart: {e}"),
    }
}

fn restart() -> std::io::Result<()> {
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command.args(std::env::args_os().skip(1));
    eprintln!("pe2: restarting to apply the settings");
    if !crate::has_console() {
        // As the launcher starts the game (launcher.rs `play`): no console
        // window, and the log in pe2.log, begun again once this game's log
        // has all been written (nothing more is, it ends next).
        use std::os::windows::process::CommandExt;
        use std::process::Stdio;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        crate::logfile::drain();
        command.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::null());
        match std::fs::File::create(crate::paths::user_file("pe2.log")).ok() {
            Some(file) => command.stderr(file),
            None => command.stderr(Stdio::null()),
        };
    }
    command.spawn().map(drop)
}

fn save() -> Result<(), String> {
    let path = crate::config::file_path();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    // Only what was changed here, in sections of their own.
    for (i, d) in DEFS.iter().enumerate() {
        let now = state().now[i].load(Ordering::Relaxed);
        if now == state().start[i] && doc.get(d.section).and_then(|t| t.get(d.key)).is_none() {
            continue;
        }
        if !doc.contains_table(d.section) {
            doc[d.section] = toml_edit::table();
        }
        let v = d.choices[now].1;
        doc[d.section][d.key] = match v {
            Value::Bool(b) => toml_edit::value(b),
            Value::Int(n) => toml_edit::value(n),
            Value::Str(s) => toml_edit::value(s),
        };
    }
    let mods = mods_menu();
    if mods.use_now != mods.use_start || doc.get("mods").and_then(|t| t.get("enabled")).is_some() {
        if !doc.contains_table("mods") {
            doc["mods"] = toml_edit::table();
        }
        doc["mods"]["enabled"] = toml_edit::value(mods.use_now);
    }
    save_mods(&mods)?;
    drop(mods);
    save_bindings(&mut doc);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&path, doc.to_string()).map_err(|e| format!("{}: {e}", path.display()))
}

// ---- the Keyboard and Controller categories: each button's key or controller button ----

/// The categories in the list: DEFS's, with Keyboard and Controller after
/// Controls and Mods last.
const KEYS_CATEGORY: i32 = 3;
const PADS_CATEGORY: i32 = 4;

/// A listed category's DEFS category, or -1 for one of its own.
fn defs(category: i32) -> i32 {
    match category {
        0..=2 => category,
        5 | 6 => category - 2,
        _ => -1,
    }
}

fn binding_device(category: i32) -> Option<crate::controls::Device> {
    match category {
        KEYS_CATEGORY => Some(crate::controls::Device::Keyboard),
        PADS_CATEGORY => Some(crate::controls::Device::Controller),
        _ => None,
    }
}

const KEYBOARD_NAME: usize = 0;
const CONTROLLER_NAME: usize = 1;
const BINDING_TEXTS: [&str; 8] = [
    "Keyboard",
    "Controller",
    "Press a key...",
    "Press a button...",
    "Confirm, then press the key.\nEsc cancels.",
    "Confirm, then press the button.\nEsc cancels.",
    "Default controls",
    "Puts back the default for\nevery button.",
];

/// The controller's buttons as the menu's font can show them.
const PAD_MENU_LABELS: [(&str, &str); 12] = [
    ("South", "A / Cross"),
    ("East", "B / Circle"),
    ("West", "X / Square"),
    ("North", "Y / Triangle"),
    ("LeftTrigger", "LB / L1"),
    ("RightTrigger", "RB / R1"),
    ("LeftTrigger2", "LT / L2"),
    ("RightTrigger2", "RT / R2"),
    ("LeftThumb", "Left stick click"),
    ("RightThumb", "Right stick click"),
    ("Select", "Back / Share"),
    ("Start", "Start / Options"),
];

/// The buttons' rows, then "Default controls".
fn binding_count(_device: crate::controls::Device) -> i32 {
    crate::controls::BUTTONS.len() as i32 + 1
}

fn binding_label(_device: crate::controls::Device, row: i32) -> &'static str {
    match crate::controls::BUTTONS.get(row as usize) {
        Some(b) => b.label,
        None if row as usize == crate::controls::BUTTONS.len() => BINDING_TEXTS[6],
        None => "",
    }
}

fn binding_help(device: crate::controls::Device, row: i32) -> &'static str {
    match (row as usize) < crate::controls::BUTTONS.len() {
        true if device == crate::controls::Device::Keyboard => BINDING_TEXTS[4],
        true => BINDING_TEXTS[5],
        false => BINDING_TEXTS[7],
    }
}

/// A key's or controller button's name as the menu shows it.
fn binding_name(device: crate::controls::Device, name: &str) -> String {
    match device {
        crate::controls::Device::Keyboard => crate::controls::key_label(name),
        crate::controls::Device::Controller => PAD_MENU_LABELS
            .iter()
            .find(|l| l.0 == name)
            .map_or_else(|| crate::controls::pad_label(name), |l| l.1.to_string()),
    }
}

/// A button row's choice: 0 its key or button, 1 the wait's prompt (both
/// measured); -1 what it shows now. "Default controls" shows none.
fn binding_choice(device: crate::controls::Device, row: i32, choice: i32) -> Option<String> {
    let i = row as usize;
    if i >= crate::controls::BUTTONS.len() {
        return (choice < 0).then(String::new);
    }
    let wait = if device == crate::controls::Device::Keyboard { BINDING_TEXTS[2] } else { BINDING_TEXTS[3] };
    let names = match device {
        crate::controls::Device::Keyboard => crate::controls::keys(),
        crate::controls::Device::Controller => crate::controls::pads(),
    };
    match choice {
        0 => Some(binding_name(device, &names[i])),
        1 => Some(wait.to_string()),
        c if c < 0 && crate::controls::waiting() == Some((device, i)) => Some(wait.to_string()),
        c if c < 0 => Some(binding_name(device, &names[i])),
        _ => None,
    }
}

/// Confirm on a row: wait for its new key or button, or put the defaults
/// back.
fn binding_change(device: crate::controls::Device, row: i32) {
    if (row as usize) < crate::controls::BUTTONS.len() {
        crate::controls::wait_for(device, row as usize);
    } else {
        crate::controls::restore_defaults(device);
    }
}

/// The Keyboard and Controller pages' column headers (0 the buttons', 1
/// the keys' or controller's); NULL for the other categories.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_header(category: i32, column: i32) -> *const u8 {
    let _g = crate::runtime::irq::guard();
    match (binding_device(category), column) {
        (Some(_), 0) => text(BINDING_HEADERS[0]),
        (Some(crate::controls::Device::Keyboard), 1) => text(BINDING_HEADERS[1]),
        (Some(crate::controls::Device::Controller), 1) => text(BINDING_HEADERS[2]),
        _ => std::ptr::null(),
    }
}

const BINDING_HEADERS: [&str; 3] = ["BUTTON", "KEY", "CONTROLLER"];

/// Confirm on a row: a button's row waits for its new key or button,
/// "Default controls" puts them back; other rows do nothing.
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_activate(category: i32, row: i32) {
    let _g = crate::runtime::irq::guard();
    if let Some(device) = binding_device(category) {
        binding_change(device, row);
    }
    if category == MODS_CATEGORY
        && let ModsRow::Action(a) = mods_row(row)
    {
        mods_activate(a);
    }
}

/// Writes the keys and controller buttons changed here into pe2.toml's
/// [input.keyboard] and [input.gamepad] (and any already written there).
fn save_bindings(doc: &mut toml_edit::DocumentMut) {
    let tables = [
        ("keyboard", crate::controls::start_keys(), crate::controls::keys()),
        ("gamepad", crate::controls::start_pads(), crate::controls::pads()),
    ];
    for (table, start, now) in tables {
        for (k, b) in crate::controls::BUTTONS.iter().enumerate() {
            let written = doc.get("input").and_then(|t| t.get(table)).and_then(|t| t.get(b.name)).is_some();
            if now[k] == start[k] && !written {
                continue;
            }
            if !doc.contains_table("input") {
                doc["input"] = toml_edit::table();
            }
            if doc["input"].get(table).is_none() {
                doc["input"][table] = toml_edit::table();
            }
            doc["input"][table][b.name] = toml_edit::value(now[k].as_str());
        }
    }
}

// ---- the Mods category (after DEFS's categories) ----

const MODS_CATEGORY: i32 = 7;
const MODS_NAME: usize = 0;
const MODS_USE: usize = 1;
const MODS_USE_HELP: usize = 2;
const MODS_MOVE_HELP: usize = 3;
const MODS_TEXTS: [&str; 4] = ["Mods", "Use mods", "Turns every mod on or off.", "L1, R1: move it up or down."];
/// At most this many mods listed (the menu measures its rows in a table).
const MODS_MAX: usize = 60;

/// A mod's row: shown highest priority first, as the game uses them.
struct ModRow {
    dir: std::path::PathBuf,
    name: String,
    about: String,
    start: bool,
    now: bool,
    /// Its place when the game started (the order the game runs with).
    was_at: usize,
}

struct ModsMenu {
    use_start: bool,
    use_now: bool,
    rows: Vec<ModRow>,
}

fn mods_menu() -> std::sync::MutexGuard<'static, ModsMenu> {
    static MENU: OnceLock<std::sync::Mutex<ModsMenu>> = OnceLock::new();
    MENU.get_or_init(|| {
        let on = crate::mods::enabled();
        let rows = crate::mods::installed()
            .into_iter()
            .take(MODS_MAX)
            .enumerate()
            .map(|(k, m)| {
                let about: Vec<String> = [m.author.clone(), m.description.clone()].into_iter().flatten().collect();
                ModRow {
                    name: match &m.version {
                        Some(v) => format!("{} {v}", m.name),
                        None => m.name.clone(),
                    },
                    about: about.join(" - "),
                    start: m.enabled,
                    now: m.enabled,
                    was_at: k,
                    dir: m.dir,
                }
            })
            .collect();
        std::sync::Mutex::new(ModsMenu { use_start: on, use_now: on, rows })
    })
    .lock()
    .unwrap()
}

/// A mods row's on or off ("Use mods" first), None past the last.
fn mods_row_on(row: i32) -> Option<bool> {
    let m = mods_menu();
    match mods_row(row) {
        ModsRow::Use => Some(m.use_now),
        ModsRow::Mod(k) => m.rows.get(k).map(|r| r.now),
        ModsRow::Action(_) => None,
    }
}

/// Writes each mod's mod.toml where something changed: on or off, and,
/// when the order changed, every mod's priority (the first highest), as
/// the launcher's Mods screen does (launcher.rs `save_mods`).
fn save_mods(m: &ModsMenu) -> Result<(), String> {
    let count = m.rows.len() as i64;
    let reordered = m.rows.iter().enumerate().any(|(k, r)| r.was_at != k);
    for (k, r) in m.rows.iter().enumerate() {
        if r.now == r.start && !reordered {
            continue;
        }
        let path = r.dir.join("mod.toml");
        let mut doc = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| t.parse::<toml_edit::DocumentMut>().ok())
            .unwrap_or_default();
        doc["enabled"] = toml_edit::value(r.now);
        if reordered {
            doc["priority"] = toml_edit::value(count - 1 - k as i64);
        }
        std::fs::write(&path, doc.to_string()).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// Moves a row up (`delta` -1) or down: a mod among the mods. Returns the
/// row it is now on, or -1 where nothing moves (any other row).
#[unsafe(no_mangle)]
pub extern "C" fn pc_options_move(category: i32, row: i32, delta: i32) -> i32 {
    let _g = crate::runtime::irq::guard();
    let ModsRow::Mod(from) = mods_row(row) else { return -1 };
    if category != MODS_CATEGORY {
        return -1;
    }
    let mut m = mods_menu();
    let to = from as i32 + delta.signum();
    if from >= m.rows.len() || to < 0 || to as usize >= m.rows.len() {
        return -1;
    }
    m.rows.swap(from, to as usize);
    (mods_first() as i32) + to
}

// ---- the Mods category's actions: the launcher's Mods screen, for those
// who never see it (RecompLauncher starts the game itself, #53) ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ModsAction {
    GameBanana,
    Install,
    Import,
    Folder,
}

impl ModsAction {
    fn label(self) -> &'static str {
        match self {
            ModsAction::GameBanana => "Find mods on GameBanana",
            ModsAction::Install => "Install a mod (.zip)",
            ModsAction::Import => "Import a language",
            ModsAction::Folder => "Open the mods folder",
        }
    }

    fn help(self) -> &'static str {
        match self {
            ModsAction::GameBanana => "Opens GameBanana's page in your\nbrowser: download a mod's .zip.",
            ModsAction::Install => "Choose a mod's .zip to install it.\nRestart to use it.",
            ModsAction::Import => "Your own European or Japanese\ndiscs, made into a mod.",
            ModsAction::Folder => "Opens the folder the mods are in.",
        }
    }
}

const MODS_ACTIONS: [ModsAction; 4] =
    [ModsAction::GameBanana, ModsAction::Install, ModsAction::Import, ModsAction::Folder];

/// The actions shown: Import only where the language importer is installed.
fn mods_actions() -> Vec<ModsAction> {
    MODS_ACTIONS.into_iter().filter(|&a| a != ModsAction::Import || importer().is_some()).collect()
}

/// The language importer next to pe2.exe, if it is there (as the launcher
/// finds it).
fn importer() -> Option<std::path::PathBuf> {
    let name = if cfg!(windows) { "pe2-lang-import.exe" } else { "pe2-lang-import" };
    let me = std::env::current_exe().ok()?;
    Some(me.parent()?.join(name)).filter(|p| p.is_file())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ModsRow {
    Use,
    Action(ModsAction),
    Mod(usize),
}

/// The row the mods start at: after "Use mods" and the actions.
fn mods_first() -> usize {
    1 + mods_actions().len()
}

fn mods_row(row: i32) -> ModsRow {
    let actions = mods_actions();
    match row {
        r if r <= 0 => ModsRow::Use,
        r if (r as usize) <= actions.len() => ModsRow::Action(actions[r as usize - 1]),
        r => ModsRow::Mod(r as usize - 1 - actions.len()),
    }
}

/// What an action is doing, and its last result.
type ModsJob = (Option<ModsAction>, Option<(ModsAction, String)>);
static MODS_JOB: std::sync::Mutex<ModsJob> = std::sync::Mutex::new((None, None));

fn mods_busy(a: ModsAction) -> bool {
    MODS_JOB.lock().unwrap().0 == Some(a)
}

fn mods_status(a: ModsAction) -> Option<String> {
    MODS_JOB.lock().unwrap().1.as_ref().filter(|s| s.0 == a).map(|s| s.1.clone())
}

fn mods_finish(a: ModsAction, status: Option<String>) {
    let mut job = MODS_JOB.lock().unwrap();
    job.0 = None;
    job.1 = status.map(|s| (a, s));
    drop(job);
    mods_reload();
}

/// Confirm on an action's row.
fn mods_activate(a: ModsAction) {
    let mut job = MODS_JOB.lock().unwrap();
    if job.0.is_some() {
        return;
    }
    let failed = move |e: String| eprintln!("pe2: mods: {e}");
    match a {
        ModsAction::GameBanana => crate::paths::open_url(MODS_PAGE, failed),
        ModsAction::Folder => {
            let dir = crate::mods::mods_dir();
            let _ = std::fs::create_dir_all(&dir);
            crate::paths::open_dir(dir, failed);
        }
        ModsAction::Install => {
            job.0 = Some(a);
            std::thread::spawn(move || {
                let zip = rfd::FileDialog::new().add_filter("Mod (.zip)", &["zip"]).pick_file();
                let status = zip.map(|zip| match crate::mods::install::install_zip(&zip) {
                    Ok(dir) => format!(
                        "{} {}",
                        crate::mods::strings::translated("Installed:"),
                        dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    ),
                    Err(e) => e,
                });
                mods_finish(a, status);
            });
        }
        ModsAction::Import => {
            let Some(importer) = importer() else { return };
            use std::process::Stdio;
            let mut command = std::process::Command::new(importer);
            command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            if let Ok(me) = std::env::current_exe() {
                command.arg("--pe2").arg(me);
            }
            match command.spawn() {
                Ok(mut child) => {
                    job.0 = Some(a);
                    std::thread::spawn(move || {
                        let _ = child.wait();
                        mods_finish(a, None);
                    });
                }
                Err(e) => eprintln!("pe2: mods: {e}"),
            }
        }
    }
}

const MODS_PAGE: &str = "https://gamebanana.com/games/26329";

/// The installed mods read again (after an install or an import): the
/// changes made here stay, and a new mod waits for a restart.
fn mods_reload() {
    let mut m = mods_menu();
    let installed = crate::mods::installed();
    for new in installed.into_iter().take(MODS_MAX) {
        if m.rows.iter().any(|r| r.dir == new.dir) {
            continue;
        }
        let about: Vec<String> = [new.author.clone(), new.description.clone()].into_iter().flatten().collect();
        let at = m.rows.len();
        m.rows.push(ModRow {
            name: match &new.version {
                Some(v) => format!("{} {v}", new.name),
                None => new.name.clone(),
            },
            about: about.join(" - "),
            // Not running: on waits for a restart.
            start: false,
            now: new.enabled,
            // Last, as if it had been there: the order stays as it was.
            was_at: at,
            dir: new.dir,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every setting has choices and a default among them, and every
    /// category rows.
    #[test]
    fn definitions_hold_together() {
        for d in DEFS {
            assert!(d.default < d.choices.len(), "{:?}", d.id);
            assert!(d.category < CATEGORIES.len(), "{:?}", d.id);
        }
        for c in 0..CATEGORIES.len() as i32 {
            assert!(!rows(c).is_empty());
        }
        assert_eq!(CATEGORY_HELP.len(), CATEGORIES.len() + 3, "Keyboard, Controller and Mods too");
        for c in 0..CATEGORY_HELP.len() as i32 {
            let own = [KEYS_CATEGORY, PADS_CATEGORY, MODS_CATEGORY].contains(&c);
            assert_eq!(own, defs(c) < 0, "{c}");
        }
    }
}
