//! The interface layer: packets the game's interface code linked (marked
//! through the fork's pc/ui_layer.h: text, windows, captions, the HUD), told
//! apart from the scene when a list is drawn, so the 16:9 view can keep the
//! interface whole in a 4:3 frame while it enlarges the scene.
//!
//! A packet is marked when it is linked and the mark is used up when the
//! list holding it is drawn. Packet memory is used again every frame, for
//! anything, so a mark not used within a few lists lapses.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Packet address (24 bits) -> the list count when it was marked.
static MARKS: Mutex<Option<HashMap<u32, u32>>> = Mutex::new(None);
/// Fades' packets (pcrt_FadePrim): drawn over the scene and the interface
/// layer both. Address (24 bits) -> the list count when marked.
static FADES: Mutex<Option<HashMap<u32, u32>>> = Mutex::new(None);
/// Lists drawn so far.
static LISTS: AtomicU32 = AtomicU32::new(0);
/// How many lists a mark waits for its own.
const LAPSE: u32 = 4;
/// Whether the interface is drawn apart from the scene in the list being
/// drawn (`begin_list`).
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether every packet of the list being drawn is the interface's (the
/// game's menu over its frozen frame).
static ALL: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    /// The fork's main/pc/menu.c: playing in the field.
    fn pc_game_in_field() -> i32;
    /// The fork's main/pc/menu.c: the game's menu up over its held frame.
    fn pc_game_all_ui() -> i32;
}

/// Whether the interface is wanted apart from the scene: the 16:9 view.
pub fn wanted() -> bool {
    crate::present::widescreen()
}

/// A list starts being drawn: whether its interface goes apart from the
/// scene (wanted, and the game in the field; elsewhere, the title, menus,
/// loading screens, the picture stays as the game draws it).
pub fn begin_list() -> bool {
    // SAFETY: reads the game's display state, on the game's thread.
    let active = wanted() && unsafe { pc_game_in_field() } != 0;
    ACTIVE.store(active, Ordering::Relaxed);
    // SAFETY: as above.
    ALL.store(active && unsafe { pc_game_all_ui() } != 0, Ordering::Relaxed);
    active
}

/// Open pcrt_UiSceneBegin calls: while any, nothing is marked.
static SCENE: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn pcrt_UiSceneBegin() {
    SCENE.fetch_add(1, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
pub extern "C" fn pcrt_UiSceneEnd() {
    let _ = SCENE.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
}

fn mark(p: u32) {
    if SCENE.load(Ordering::Relaxed) > 0 {
        return;
    }
    let now = LISTS.load(Ordering::Relaxed);
    MARKS.lock().unwrap().get_or_insert_with(HashMap::new).insert(p & 0x00FF_FFFF, now);
}

#[unsafe(no_mangle)]
pub extern "C" fn pcrt_UiPrim(p: *const u32) {
    mark(p as u32);
}

/// addPrims: the packets from `p0` to `p1`, following their links.
#[unsafe(no_mangle)]
pub extern "C" fn pcrt_UiPrims(p0: *const u32, p1: *const u32) {
    let mut node = p0;
    for _ in 0..256 {
        mark(node as u32);
        if node == p1 {
            break;
        }
        // SAFETY: a chain of packets the game built, ending at p1.
        node = super::link_ptr(unsafe { node.read() });
    }
}

/// A fade's packet: over the whole picture, scene and interface both.
#[unsafe(no_mangle)]
pub extern "C" fn pcrt_FadePrim(p: *const u32) {
    let now = LISTS.load(Ordering::Relaxed);
    FADES.lock().unwrap().get_or_insert_with(HashMap::new).insert(p as u32 & 0x00FF_FFFF, now);
}

/// Where a packet being drawn goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Scene,
    Interface,
    /// A fade: into the scene, and into the interface layer as a tint.
    Both,
}

/// A packet linked from a file of the interface that belongs to the scene.
#[unsafe(no_mangle)]
pub extern "C" fn pcrt_ScenePrim(p: *const u32) {
    if let Some(m) = MARKS.lock().unwrap().as_mut() {
        m.remove(&(p as u32 & 0x00FF_FFFF));
    }
}

/// Where the packet at `p`, being drawn, goes (its mark is used up).
pub fn take(p: u32) -> Layer {
    if !ACTIVE.load(Ordering::Relaxed) {
        return Layer::Scene;
    }
    let p = p & 0x00FF_FFFF;
    let now = LISTS.load(Ordering::Relaxed);
    let fade =
        FADES.lock().unwrap().as_mut().and_then(|m| m.remove(&p)).is_some_and(|at| now.wrapping_sub(at) <= LAPSE);
    let mut marks = MARKS.lock().unwrap();
    let marked = marks.as_mut().and_then(|m| m.remove(&p)).is_some_and(|at| now.wrapping_sub(at) <= LAPSE);
    if fade {
        Layer::Both
    } else if marked || ALL.load(Ordering::Relaxed) {
        Layer::Interface
    } else {
        Layer::Scene
    }
}

/// A list was drawn: marks older than LAPSE lists go.
pub fn list_done() {
    let now = LISTS.fetch_add(1, Ordering::Relaxed) + 1;
    for marks in [&MARKS, &FADES] {
        if let Some(m) = marks.lock().unwrap().as_mut() {
            m.retain(|_, &mut at| now.wrapping_sub(at) <= LAPSE);
        }
    }
}
