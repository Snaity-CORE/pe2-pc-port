//! DualShock 4 and DualSense over Bluetooth in their extended reports,
//! read from the controller's HID reports ourselves.
//!
//! Over Bluetooth these controllers start with a short report (0x01) that
//! Windows' gamepad APIs read. A program that asks for more (Steam does, for
//! the gyro and the touchpad) switches them to the extended one (0x11 on a
//! DualShock 4, 0x31 on a DualSense), and they keep it until turned off:
//! after that, gilrs gets nothing from them. Here each Sony controller found
//! is opened (shared, so Steam and Windows keep theirs) and read on its own
//! thread. Only extended reports are taken: the short report and USB keep
//! going through gilrs as before. gamepad.rs uses the result while it is
//! fresh. No vibration this way.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gilrs::{Axis, Button};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
    HidP_GetCaps,
};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
};

const SONY: u16 = 0x054C;

/// The controllers read here, by product id.
fn model(product: u16) -> Option<&'static str> {
    match product {
        0x05C4 | 0x09CC => Some("DualShock 4"),
        0x0CE6 => Some("DualSense"),
        0x0DF2 => Some("DualSense Edge"),
        _ => None,
    }
}

/// How long a controller's last report counts (they send hundreds a
/// second, held still or not).
const FRESH: Duration = Duration::from_millis(500);

/// One extended report, in the layout both controllers share: sticks as
/// 0x00 = left/up .. 0xFF = right/down; `buttons[0]` the d-pad (low four
/// bits: 0 up, clockwise to 7, 8 none) with Square, Cross, Circle and
/// Triangle in bits 4-7; `buttons[1]` L1, R1, L2, R2, Share/Create,
/// Options, L3, R3; `buttons[2]` bit 0 PS.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pad {
    sticks: [u8; 4],
    l2: u8,
    r2: u8,
    buttons: [u8; 3],
}

impl Pad {
    /// A report as read, its id first; None for any other than the
    /// extended ones.
    fn parse(report: &[u8]) -> Option<Pad> {
        // Where the sticks, the buttons and the triggers start.
        let (sticks, buttons, triggers) = match report.first()? {
            // USB's layout (sticks at 1, buttons at 5, triggers at 8)
            // two bytes on; the DualSense's (1, 8, 5) one on.
            0x11 => (3, 7, 10),
            0x31 => (2, 9, 6),
            _ => return None,
        };
        let at = |i: usize| report.get(i).copied();
        Some(Pad {
            sticks: [at(sticks)?, at(sticks + 1)?, at(sticks + 2)?, at(sticks + 3)?],
            l2: at(triggers)?,
            r2: at(triggers + 1)?,
            buttons: [at(buttons)?, at(buttons + 1)?, at(buttons + 2)?],
        })
    }

    /// How far the triggers are pulled, left and right (0.0..1.0).
    pub fn triggers(&self) -> (f32, f32) {
        (f32::from(self.l2) / 255.0, f32::from(self.r2) / 255.0)
    }

    pub fn is_pressed(&self, b: Button) -> bool {
        let dpad = self.buttons[0] & 0x0F;
        let bit = |byte: usize, n: u8| self.buttons[byte] & (1 << n) != 0;
        match b {
            Button::DPadUp => matches!(dpad, 7 | 0 | 1),
            Button::DPadRight => matches!(dpad, 1..=3),
            Button::DPadDown => matches!(dpad, 3..=5),
            Button::DPadLeft => matches!(dpad, 5..=7),
            Button::West => bit(0, 4),
            Button::South => bit(0, 5),
            Button::East => bit(0, 6),
            Button::North => bit(0, 7),
            Button::LeftTrigger => bit(1, 0),
            Button::RightTrigger => bit(1, 1),
            Button::LeftTrigger2 => bit(1, 2),
            Button::RightTrigger2 => bit(1, 3),
            Button::Select => bit(1, 4),
            Button::Start => bit(1, 5),
            Button::LeftThumb => bit(1, 6),
            Button::RightThumb => bit(1, 7),
            Button::Mode => bit(2, 0),
            _ => false,
        }
    }

    /// A stick axis as gilrs has it (-1.0..1.0, up positive).
    pub fn value(&self, axis: Axis) -> f32 {
        let (byte, up) = match axis {
            Axis::LeftStickX => (self.sticks[0], false),
            Axis::LeftStickY => (self.sticks[1], true),
            Axis::RightStickX => (self.sticks[2], false),
            Axis::RightStickY => (self.sticks[3], true),
            _ => return 0.0,
        };
        let v = ((f32::from(byte) - 128.0) / 127.0).clamp(-1.0, 1.0);
        if up { -v } else { v }
    }

    /// The buttons that went down since `before`.
    pub fn pressed_since(&self, before: Option<Pad>) -> impl Iterator<Item = Button> + '_ {
        const ALL: [Button; 17] = [
            Button::DPadUp,
            Button::DPadRight,
            Button::DPadDown,
            Button::DPadLeft,
            Button::West,
            Button::South,
            Button::East,
            Button::North,
            Button::LeftTrigger,
            Button::RightTrigger,
            Button::LeftTrigger2,
            Button::RightTrigger2,
            Button::Select,
            Button::Start,
            Button::LeftThumb,
            Button::RightThumb,
            Button::Mode,
        ];
        ALL.into_iter().filter(move |&b| self.is_pressed(b) && !before.is_some_and(|p| p.is_pressed(b)))
    }
}

/// The last extended report of any controller, and when it came.
static LATEST: Mutex<Option<(Instant, Pad)>> = Mutex::new(None);
/// The device paths open now.
static OPEN: Mutex<Option<HashSet<Vec<u16>>>> = Mutex::new(None);

/// The last extended report, while fresh.
pub fn latest() -> Option<Pad> {
    let latest = LATEST.lock().ok()?;
    latest.filter(|(at, _)| at.elapsed() < FRESH).map(|(_, pad)| pad)
}

/// Looks for Sony controllers every two seconds, from a thread of its own
/// (once: the launcher and the game both ask).
pub fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(spawn);
}

fn spawn() {
    let spawned = std::thread::Builder::new().name("sony-hid".into()).spawn(|| {
        loop {
            for (path, name, length) in find() {
                let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
                if !open.get_or_insert_default().insert(path.clone()) {
                    continue;
                }
                drop(open);
                let _ =
                    std::thread::Builder::new().name("sony-hid-read".into()).spawn(move || read(path, name, length));
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    if let Err(e) = spawned {
        eprintln!("pe2: input: no direct reading of DualShock 4 and DualSense ({e})");
    }
}

/// Opens a HID device for reading, shared with everyone else.
fn open(path: &[u16]) -> Option<HANDLE> {
    let h = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    (h != INVALID_HANDLE_VALUE).then_some(h)
}

/// The Sony controllers present: device path (NUL-terminated), model and
/// input report length.
fn find() -> Vec<(Vec<u16>, &'static str, usize)> {
    let mut found = Vec::new();
    let mut guid = unsafe { std::mem::zeroed() };
    unsafe { HidD_GetHidGuid(&mut guid) };
    let set = unsafe {
        SetupDiGetClassDevsW(&guid, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)
    };
    if set == INVALID_HANDLE_VALUE as isize {
        return found;
    }
    for index in 0.. {
        let mut iface: SP_DEVICE_INTERFACE_DATA = unsafe { std::mem::zeroed() };
        iface.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        if unsafe { SetupDiEnumDeviceInterfaces(set, std::ptr::null(), &guid, index, &mut iface) } == 0 {
            break;
        }
        let mut needed = 0u32;
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(set, &iface, std::ptr::null_mut(), 0, &mut needed, std::ptr::null_mut())
        };
        if (needed as usize) < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() {
            continue;
        }
        // u32s for the structure's alignment.
        let mut buf = vec![0u32; (needed as usize).div_ceil(4)];
        let detail = buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        unsafe { (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
        if unsafe {
            SetupDiGetDeviceInterfaceDetailW(set, &iface, detail, needed, std::ptr::null_mut(), std::ptr::null_mut())
        } == 0
        {
            continue;
        }
        // The path follows cbSize, as UTF-16 up to its NUL.
        let start = unsafe { std::ptr::addr_of!((*detail).DevicePath).cast::<u16>() };
        let max = (needed as usize - 4) / 2;
        let wide = unsafe { std::slice::from_raw_parts(start, max) };
        let end = wide.iter().position(|&c| c == 0).unwrap_or(max);
        let mut path = wide[..end].to_vec();
        path.push(0);
        let Some(h) = open(&path) else { continue };
        let mut attrs: HIDD_ATTRIBUTES = unsafe { std::mem::zeroed() };
        attrs.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
        let ours = unsafe { HidD_GetAttributes(h, &mut attrs) } && attrs.VendorID == SONY;
        let name = model(attrs.ProductID).filter(|_| ours);
        let length = name.and_then(|_| input_length(h));
        unsafe { CloseHandle(h) };
        if let (Some(name), Some(length)) = (name, length) {
            found.push((path, name, length));
        }
    }
    unsafe { SetupDiDestroyDeviceInfoList(set) };
    found
}

/// A device's input report length, its id byte included.
fn input_length(h: HANDLE) -> Option<usize> {
    let mut data = 0;
    if !unsafe { HidD_GetPreparsedData(h, &mut data) } {
        return None;
    }
    let mut caps: HIDP_CAPS = unsafe { std::mem::zeroed() };
    let status = unsafe { HidP_GetCaps(data, &mut caps) };
    unsafe { HidD_FreePreparsedData(data) };
    (status >= 0 && caps.InputReportByteLength > 0).then_some(usize::from(caps.InputReportByteLength))
}

/// Reads one controller until it goes away.
fn read(path: Vec<u16>, name: &'static str, length: usize) {
    if let Some(h) = open(&path) {
        let mut buf = vec![0u8; length.max(64)];
        let mut told = false;
        loop {
            let mut got = 0u32;
            let ok = unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut got, std::ptr::null_mut()) };
            if ok == 0 {
                break;
            }
            let Some(pad) = Pad::parse(&buf[..got as usize]) else { continue };
            if !told {
                eprintln!("pe2: input: {name} over Bluetooth in its extended format, read directly");
                told = true;
            }
            if let Ok(mut latest) = LATEST.lock() {
                *latest = Some((Instant::now(), pad));
            }
        }
        unsafe { CloseHandle(h) };
    }
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    open.get_or_insert_default().remove(&path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dualshock4_extended_report() {
        let mut r = [0u8; 78];
        r[0] = 0x11;
        r[3..7].copy_from_slice(&[0x00, 0xFF, 0x80, 0x80]);
        r[7] = 0x20 | 2; // Cross, d-pad right
        r[8] = 0x01 | 0x20; // L1, Options
        r[9] = 0xFC | 0x01; // the report counter, PS
        r[10] = 0xFF;
        let p = Pad::parse(&r).unwrap();
        assert!(p.is_pressed(Button::South) && p.is_pressed(Button::DPadRight) && !p.is_pressed(Button::DPadUp));
        assert!(p.is_pressed(Button::LeftTrigger) && p.is_pressed(Button::Start) && p.is_pressed(Button::Mode));
        assert!(!p.is_pressed(Button::East) && !p.is_pressed(Button::Select));
        assert_eq!(p.triggers(), (1.0, 0.0));
        assert!(p.value(Axis::LeftStickX) < -0.99 && p.value(Axis::LeftStickY) < -0.99);
        assert!(p.value(Axis::RightStickX).abs() < 0.01);
    }

    #[test]
    fn dualsense_extended_report() {
        let mut r = [0u8; 78];
        r[0] = 0x31;
        r[2..6].copy_from_slice(&[0x80, 0x00, 0xFF, 0x80]);
        r[6] = 0x80;
        r[9] = 0x80 | 8; // Triangle, d-pad released
        r[10] = 0x10 | 0x80; // Create, R3
        let p = Pad::parse(&r).unwrap();
        assert!(p.is_pressed(Button::North) && p.is_pressed(Button::Select) && p.is_pressed(Button::RightThumb));
        assert!(!p.is_pressed(Button::DPadUp) && !p.is_pressed(Button::DPadLeft));
        assert!(p.value(Axis::LeftStickY) > 0.99 && p.value(Axis::RightStickX) > 0.99);
        assert!((p.triggers().0 - 0.5).abs() < 0.01);
        assert!(p.pressed_since(None).next().is_some() && p.pressed_since(Some(p)).next().is_none());
    }

    #[test]
    fn short_and_usb_reports_stay_with_gilrs() {
        assert_eq!(Pad::parse(&[0x01; 64]), None);
        assert_eq!(Pad::parse(&[0x11, 0, 0]), None);
        assert_eq!(Pad::parse(&[]), None);
    }
}
