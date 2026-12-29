//! Host executable: owns the window, renderer, audio, input and the virtual
//! PSX runtime, and drives the decompiled game code (linked as a C static
//! library, see build.rs).

mod codefix;
mod config;
mod controls;
mod disc;
mod discord;
mod gamepad;
mod gfx;
mod icon;
mod launcher;
mod logfile;
mod mods;
mod paths;
mod pause_menu;
mod present;
mod runtime;
mod settings;
mod sony_hid;
mod splash;
mod video;
mod xinput;

use std::path::PathBuf;
use std::process::ExitCode;

mod ffi {
    unsafe extern "C" {
        pub fn pc_boot_load(exe: *const u8, size: usize) -> i32;
        pub fn pc_boot_run() -> i32;
        pub fn pc_libtest(spec: *const std::ffi::c_char) -> i32;
    }
}

const USAGE: &str = "usage: pe2 [disc 1 image] [disc 2 image]\n\
                     Images are your own Parasite Eve II (USA) dumps, as .cue or .chd (or the\n\
                     Brazilian Portuguese fan translation's).\n\
                     Without arguments, the launcher opens; with --play, pe2.toml's [discs]\n\
                     disc1 and disc2 are played. --extract [parts] [images] saves the discs'\n\
                     contents to dumps/ in the data folder, for making mods: all of them, or\n\
                     the parts named, separated by commas (files, backgrounds, textures,\n\
                     music, movies, texts).\n\
                     --indexed-check <file.idx.png>... checks indexed texture replacements;\n\
                     --indexed-scale <file.idx.png> <factor> <folder> enlarges one, each\n\
                     texel repeated (its values stay the same palette indices);\n\
                     --indexed-from-upscale <picture or folder> <folder> turns enlarged\n\
                     colour previews (dumps/textures/<name>.png made larger, by an AI\n\
                     upscaler say) into indexed replacements.\n\
                     --pieces-from-backgrounds <mod folder> [images] cuts the rooms' pieces\n\
                     drawn over backgrounds from the mod's enlarged backgrounds;\n\
                     --upscale-prepare <work folder> [extract folder] puts there the\n\
                     textures to enlarge, and --upscale-finish <work folder> <mod folder>\n\
                     makes the enlarged ones the mod's textures; --mod-check <mod folder>\n\
                     <out folder> shows the mod's textures and backgrounds next to the\n\
                     game's, with what PE2PC would refuse.";

/// Started from Explorer, the process is alone on a console of its own:
/// let it go, so no empty console window stays behind the game. Started
/// from a terminal, the console is shared and keeps the logs.
fn drop_own_console() {
    use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
    let mut ids = [0u32; 2];
    // SAFETY: a two-entry buffer for the list.
    unsafe {
        if GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) == 1 {
            FreeConsole();
        }
    }
}

/// Whether the process has a console (for the game the launcher starts).
pub fn has_console() -> bool {
    // SAFETY: plain query.
    unsafe { !windows_sys::Win32::System::Console::GetConsoleWindow().is_null() }
}

/// `--indexed-check` and `--indexed-scale` (mods/indexed.rs): answers the
/// exit code, or None for other arguments.
fn indexed_tool(args: &[PathBuf]) -> Option<ExitCode> {
    use mods::indexed;
    match args.first()?.to_str()? {
        "--indexed-check" if args.len() > 1 => {
            let mut failed = false;
            for path in &args[1..] {
                let stem = path.file_name().and_then(|n| n.to_str()).unwrap_or("").trim_end_matches(".idx.png");
                let sheet = stem.rsplit_once('-').map_or(stem, |n| n.0);
                match indexed::read(path) {
                    Ok(t) => println!(
                        "{}: ok, sheet {sheet}, {}-bit, {}x{} texels, {}x{} ({}x)",
                        path.display(),
                        [4, 8][t.depth as usize],
                        t.native.0,
                        t.native.1,
                        t.size.0,
                        t.size.1,
                        t.scale()
                    ),
                    Err(e) => {
                        println!("{}: {e}", path.display());
                        failed = true;
                    }
                }
            }
            Some(if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS })
        }
        "--indexed-scale" if args.len() == 4 => {
            let factor = args[2].to_str().and_then(|f| f.parse::<u32>().ok());
            let result = indexed::read(&args[1]).and_then(|t| match factor {
                Some(f) => indexed::upscale(&t, f),
                None => Err(format!("{} is no whole factor", args[2].display())),
            });
            // The input's sheet name (its hash or its place), kept.
            let stem = args[1].file_name().and_then(|n| n.to_str()).unwrap_or("").trim_end_matches(".idx.png");
            let name = stem.rsplit_once('-').map_or(stem, |n| n.0).to_string();
            match result.and_then(|t| indexed::write_named(&args[3], &name, &t, None)) {
                Ok(out) => {
                    println!("{}", out.display());
                    Some(ExitCode::SUCCESS)
                }
                Err(e) => {
                    eprintln!("pe2: {}: {e}", args[1].display());
                    Some(ExitCode::FAILURE)
                }
            }
        }
        "--indexed-from-upscale" if args.len() == 3 => {
            let (done, failed) = from_upscale(&args[1], &args[2]);
            println!("{done} indexed replacements written in {}, {failed} failed", args[2].display());
            Some(if failed > 0 || done == 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS })
        }
        "--indexed-check" | "--indexed-scale" | "--indexed-from-upscale" => {
            eprintln!("{USAGE}");
            Some(ExitCode::FAILURE)
        }
        _ => None,
    }
}

/// `--indexed-from-upscale`: each enlarged picture at `source` (a picture,
/// or a folder of them) made an indexed replacement in `out`. A picture
/// named as a ramp picture of `dumps/textures-ramp/` (`<sheet>-<4|8>bit.png`)
/// is read against that ramp; one named as a colour preview of
/// `dumps/textures/` (`<sheet>.png`, `<sheet>-<palette>.png`) against that
/// preview, at its depth (its width: 256 4-bit, 128 8-bit). The sheet's
/// indices come from `dumps/textures-indexed/`. Pictures in folders inside
/// `source` (the extract's: characters/aya...) are made in the same folders
/// inside `out`. One replacement per sheet and depth: the first picture of
/// it wins. Answers how many were written and how many failed.
fn from_upscale(source: &std::path::Path, out: &std::path::Path) -> (usize, usize) {
    use mods::indexed;
    let dumps = paths::user_dir().join("dumps");
    let mut pictures: Vec<PathBuf> =
        if source.is_dir() { mods::files_under(source) } else { vec![source.to_path_buf()] };
    // The colour previews, in whatever folder the extract filed them.
    let previews: std::collections::HashMap<String, PathBuf> = mods::files_under(&dumps.join("textures"))
        .into_iter()
        .filter_map(|p| Some((p.file_stem()?.to_str()?.to_string(), p)))
        .collect();
    pictures.retain(|p| {
        p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png"))
            && !p.to_string_lossy().to_ascii_lowercase().ends_with(".idx.png")
    });
    pictures.sort();
    let (mut done, mut failed) = (0, 0);
    let mut sheets = std::collections::HashSet::new();
    for picture in pictures {
        let Some(name) = picture.file_stem().and_then(|s| s.to_str()) else { continue };
        let result = (|| -> Result<Option<PathBuf>, String> {
            // The sheet's name (its place, or its hash) and its extract.
            let read_native = |sheet: &str, depth: u32| {
                indexed::read(
                    &dumps.join("textures-indexed").join(format!("{}.idx.png", indexed::stem_named(sheet, depth))),
                )
            };
            // A ramp picture's colours are its sheet's indices' greys; a
            // colour preview's are read from it.
            let sheet = match indexed::parse_stem(name) {
                Some(_) => name.rsplit_once('-').map_or(name, |n| n.0),
                None => name.split('-').next().unwrap_or(""),
            };
            if mods::parse_sheet_name(sheet).is_none() {
                return Err("not named as a sheet (<sheet>-<4|8>bit.png, <sheet>.png or <sheet>-<palette>.png)".into());
            }
            let (native, preview) = match indexed::parse_stem(name) {
                Some((_, depth)) => {
                    let native = read_native(sheet, depth)?;
                    let ramp = indexed::ramp(&native);
                    (native, ramp)
                }
                None => {
                    let preview = previews
                        .get(name)
                        .ok_or("no preview of it in dumps/textures (extract first)".to_string())
                        .and_then(|p| mods::read_png(p, true).map_err(|e| format!("{}: {e}", p.display())))?;
                    let depth = match preview.width {
                        256 => 0,
                        128 => 1,
                        w => return Err(format!("its preview is {w} wide: not a 4- or 8-bit sheet")),
                    };
                    (read_native(sheet, depth)?, preview.rgba)
                }
            };
            let key = (native.sheet, native.depth);
            if sheets.contains(&key) {
                return Ok(None);
            }
            let upscaled = mods::read_png(&picture, true)?;
            let made = indexed::from_upscale(
                &native,
                &indexed::Rgba { width: native.size.0, height: native.size.1, pixels: &preview },
                &indexed::Rgba { width: upscaled.width, height: upscaled.height, pixels: &upscaled.rgba },
            )?;
            sheets.insert(key);
            let folder = picture.parent().and_then(|p| p.strip_prefix(source).ok()).unwrap_or(std::path::Path::new(""));
            indexed::write_named(&out.join(folder), sheet, &made, Some(&format!("from the enlarged {name}.png")))
                .map(Some)
        })();
        match result {
            Ok(Some(path)) => {
                done += 1;
                println!("{}", path.display());
            }
            Ok(None) => println!("{}: skipped, its sheet is already done", picture.display()),
            Err(e) => {
                failed += 1;
                println!("{}: {e}", picture.display());
            }
        }
    }
    (done, failed)
}

/// `--pieces-from-backgrounds <mod folder> [images]` (mods/kit.rs): the
/// rooms' pieces cut from the mod's enlarged backgrounds, with the discs
/// given, else pe2.toml's.
fn pieces_tool(args: &[PathBuf]) -> ExitCode {
    let Some(mod_dir) = args.first() else {
        eprintln!("pe2: --pieces-from-backgrounds <mod folder> [disc 1 image] [disc 2 image]");
        return ExitCode::FAILURE;
    };
    let mut images = args[1..].to_vec();
    if images.is_empty() {
        let discs = &config::get().discs;
        images.extend(discs.disc1.iter().chain(discs.disc2.iter()).cloned());
    }
    if images.is_empty() {
        eprintln!("pe2: no disc images: give them, or set them in Setup");
        return ExitCode::FAILURE;
    }
    match mods::kit::pieces_from_backgrounds(&images, mod_dir) {
        Ok(report) => {
            for path in &report.written {
                println!("{}", path.display());
            }
            for why in &report.refused {
                println!("not used: {why}");
            }
            for path in &report.kept {
                println!("kept (already there): {}", path.display());
            }
            println!(
                "{} sheets of rooms' pieces written from {} backgrounds, {} kept",
                report.written.len(),
                report.backgrounds,
                report.kept.len()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("pe2: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `--upscale-prepare <work folder> [extract folder]` and
/// `--upscale-finish <work folder> <mod folder>` (mods/kit.rs), with the
/// extract in the data folder's dumps/: the exit code, or None for other
/// arguments.
fn upscale_tool(args: &[PathBuf]) -> Option<ExitCode> {
    let dumps = paths::user_dir().join("dumps");
    let result = match (args.first()?.to_str()?, args.len()) {
        ("--upscale-prepare", 2 | 3) => {
            let only = args.get(2).and_then(|o| o.to_str()).map(|o| o.trim_matches(['/', '\\']).replace('\\', "/"));
            mods::kit::prepare(&dumps, &args[1], only.as_deref())
        }
        ("--upscale-finish", 3) => mods::kit::finish(&dumps, &args[1], &args[2]),
        ("--mod-check", 3) => mods::kit::check(&dumps, &args[1], &args[2]),
        ("--upscale-prepare" | "--upscale-finish" | "--mod-check", _) => {
            eprintln!(
                "pe2: --upscale-prepare <work folder> [extract folder] | --upscale-finish <work folder> <mod folder> | --mod-check <mod folder> <out folder>"
            );
            return Some(ExitCode::FAILURE);
        }
        _ => return None,
    };
    Some(match result {
        Ok(report) => {
            for path in &report.written {
                println!("{}", path.display());
            }
            for why in &report.refused {
                println!("not made: {why}");
            }
            println!("{} written, {} not", report.written.len(), report.refused.len());
            if report.refused.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Err(e) => {
            eprintln!("pe2: {e}");
            ExitCode::FAILURE
        }
    })
}

/// What is wrong with the disc images, if one is not the Parasite Eve II
/// (USA) disc it is given as: another game's, the other disc, or one that
/// cannot be read. In the launcher's language (English or Portuguese).
fn wrong_disc(images: &[PathBuf], discs: &mut [Box<dyn disc::Disc>]) -> Option<String> {
    let language = config::get().general.language.clone().unwrap_or_default();
    let text = WRONG_DISC.iter().find(|t| t.0 == language).unwrap_or(&WRONG_DISC[0]);
    for (n, (image, d)) in images.iter().zip(discs.iter_mut()).enumerate() {
        let file = image.file_name().map_or_else(|| image.display().to_string(), |f| f.to_string_lossy().into_owned());
        let what = match disc::iso9660::boot_executable(d.as_mut()) {
            Ok((name, _)) => match disc::iso9660::pe2_disc(&name) {
                Some(k) if k == n => continue,
                Some(k) => text.2.replace("{k}", &(k + 1).to_string()),
                None => text.3.replace("{exe}", &name),
            },
            Err(e) => text.4.replace("{error}", &e.to_string()),
        };
        let head = text.1.replace("{n}", &(n + 1).to_string()).replace("{file}", &file);
        return Some(format!("{head}: {what}. {}", text.5));
    }
    None
}

/// `wrong_disc`'s message in each of the launcher's languages: its code;
/// disc {n} ({file}) is not the game's; it is disc {k}; another game's
/// ({exe}); unreadable ({error}); what to do.
const WRONG_DISC: [(&str, &str, &str, &str, &str, &str); 6] = [
    (
        "en",
        "Disc {n} ({file}) is not Parasite Eve II (USA)'s disc {n}",
        "it is disc {k}",
        "it is another game's ({exe})",
        "it cannot be read ({error})",
        "Choose your Parasite Eve II (USA) disc images in PE2PC's launcher (Settings), or in the launcher you start it from.",
    ),
    (
        "pt",
        "O disco {n} ({file}) não é o disco {n} do Parasite Eve II (USA)",
        "é o disco {k}",
        "é de outro jogo ({exe})",
        "não pôde ser lido ({error})",
        "Escolha as imagens dos discos do Parasite Eve II (USA) no launcher do PE2PC (Configurações), ou no launcher de onde você o inicia.",
    ),
    (
        "fr",
        "Le disque {n} ({file}) n'est pas le disque {n} de Parasite Eve II (USA)",
        "c'est le disque {k}",
        "c'est celui d'un autre jeu ({exe})",
        "il ne peut pas être lu ({error})",
        "Choisissez les images des disques de Parasite Eve II (USA) dans le launcher de PE2PC (Réglages), ou dans le launcher depuis lequel vous le lancez.",
    ),
    (
        "es",
        "El disco {n} ({file}) no es el disco {n} de Parasite Eve II (USA)",
        "es el disco {k}",
        "es de otro juego ({exe})",
        "no se puede leer ({error})",
        "Elige las imágenes de los discos de Parasite Eve II (USA) en el launcher de PE2PC (Ajustes), o en el launcher desde el que lo inicias.",
    ),
    (
        "de",
        "Disc {n} ({file}) ist nicht Disc {n} von Parasite Eve II (USA)",
        "sie ist Disc {k}",
        "sie gehört zu einem anderen Spiel ({exe})",
        "sie kann nicht gelesen werden ({error})",
        "Wähle die Disc-Images von Parasite Eve II (USA) im Launcher von PE2PC (Einstellungen) oder in dem Launcher, mit dem du es startest.",
    ),
    (
        "it",
        "Il disco {n} ({file}) non è il disco {n} di Parasite Eve II (USA)",
        "è il disco {k}",
        "è di un altro gioco ({exe})",
        "non può essere letto ({error})",
        "Scegli le immagini dei dischi di Parasite Eve II (USA) nel launcher di PE2PC (Impostazioni), o nel launcher da cui lo avvii.",
    ),
];

/// Shows `text` in a message box (the game has no window yet).
fn show_error(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (text, caption) = (wide(text), wide("PE2PC"));
    // SAFETY: valid NUL-terminated strings, no owner window.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), MB_OK | MB_ICONERROR | MB_SETFOREGROUND)
    };
}

fn main() -> ExitCode {
    drop_own_console();
    logfile::start();
    let mut images: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if let Some(code) = indexed_tool(&images) {
        return code;
    }
    if images.first().is_some_and(|a| a.as_os_str() == "--pieces-from-backgrounds") {
        return pieces_tool(&images[1..]);
    }
    if let Some(code) = upscale_tool(&images) {
        return code;
    }
    // `--extract [parts] [images]`: all parts unless named (files.rs Parts).
    let extract = images.first().is_some_and(|a| a.as_os_str() == "--extract");
    let mut parts = mods::files::Parts::ALL;
    if extract {
        images.remove(0);
        if let Some(named) = images.first().and_then(|a| a.to_str()).filter(|a| !a.contains(['.', '/', '\\'])) {
            let Some(named) = mods::files::Parts::parse(named) else {
                eprintln!("pe2: --extract {named}: parts are all, {}", mods::files::Parts::NAMES);
                return ExitCode::FAILURE;
            };
            parts = named;
            images.remove(0);
        }
    }
    // No arguments: the launcher, except for the unattended and test runs
    // the PE2_* variables drive. It plays with `--play`.
    let unattended =
        ["PE2_INPUT", "PE2_REPLAY", "PE2_LIBTEST", "PE2_SELFTEST"].iter().any(|v| std::env::var_os(v).is_some());
    if images.is_empty() && !unattended && !extract {
        return launcher::run();
    }
    if images.len() == 1 && images[0].as_os_str() == "--play" {
        images.clear();
    }
    eprintln!("pe2: PE2PC {} ({})", env!("CARGO_PKG_VERSION"), env!("PE2_COMMIT"));
    eprintln!("pe2: data folder: {}", paths::user_dir().display());
    if images.is_empty() {
        let discs = &config::get().discs;
        images.extend(discs.disc1.iter().chain(discs.disc2.iter()).cloned());
    }
    if images.is_empty() || images.len() > 2 {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    }

    let mut discs = Vec::new();
    for image in &images {
        match disc::open(image) {
            Ok(d) => discs.push(d),
            Err(err) => {
                eprintln!("pe2: {}: {err}", image.display());
                return ExitCode::FAILURE;
            }
        }
    }
    for (n, (image, d)) in images.iter().zip(&discs).enumerate() {
        let tracks = d.tracks().len();
        eprintln!(
            "pe2: disc {}: {} ({tracks} track{}, {} sectors)",
            n + 1,
            image.file_name().map_or_else(|| image.display().to_string(), |f| f.to_string_lossy().into_owned()),
            if tracks == 1 { "" } else { "s" },
            d.total_sectors()
        );
    }
    // Another game's disc, or the discs swapped, would run code that is not
    // there: say so instead (the launcher checks them too, other launchers
    // do not).
    let tests = ["PE2_LIBTEST", "PE2_SELFTEST"].iter().any(|v| std::env::var_os(v).is_some());
    if !extract
        && !tests
        && let Some(problem) = wrong_disc(&images, &mut discs)
    {
        eprintln!("pe2: {problem}");
        if !unattended {
            show_error(&problem);
        }
        return ExitCode::FAILURE;
    }
    let disc1 = &mut discs[0];
    let (exe_name, exe) = match disc::iso9660::boot_executable(disc1.as_mut()) {
        Ok(found) => found,
        Err(err) => {
            eprintln!("pe2: {}: {err}", images[0].display());
            return ExitCode::FAILURE;
        }
    };

    // SAFETY: `exe` outlives the call, which copies it into PSX memory.
    let status = unsafe { ffi::pc_boot_load(exe.as_ptr(), exe.len()) };
    if status != 0 {
        let reason = match status {
            -1 => "could not map PSX memory at 0x80000000 / 0x1F800000",
            -2 => "not a valid PS-X EXE",
            -3 => "no thunk table for the main image",
            _ => "unknown error",
        };
        eprintln!("pe2: boot failed ({status}): {reason}");
        return ExitCode::FAILURE;
    }
    // A translation's changes to the code, in the data (codefix.rs).
    codefix::apply(&exe);
    // The extract runs the game's sound code for its songs (music.rs).
    if extract {
        let out = paths::user_file("dumps");
        return match mods::files::extract(&mut discs, &out, parts) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("pe2: extract: {}: {e}", out.display());
                ExitCode::FAILURE
            }
        };
    }
    if let Ok(spec) = std::env::var("PE2_LIBTEST") {
        let spec = std::ffi::CString::new(spec).unwrap_or_default();
        // SAFETY: the executable is loaded; `spec` is NUL-terminated.
        let failures = unsafe { ffi::pc_libtest(spec.as_ptr()) };
        return if failures == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    if std::env::var_os("PE2_SELFTEST").is_some() {
        let failures = runtime::selftest::run(runtime::library_address);
        return if failures == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    // The disc's executable supplies the game's data (tables, text, initial
    // values) at its PlayStation addresses; its MIPS code is never run.
    eprintln!("pe2: game data: {exe_name} from disc 1 ({} KB), loaded into PlayStation memory", exe.len() / 1024);
    eprintln!("pe2: game code: native, starting the game");
    mods::start(&images);
    runtime::replay::start();
    runtime::start(discs);
    video::start();
    gamepad::start();
    discord::start();
    // The PE2PC screen first (splash.rs).
    splash::wait();

    // SAFETY: memory and thunks are set up by pc_boot_load.
    let ret = unsafe { ffi::pc_boot_run() };
    eprintln!("pe2: main() returned {ret}");
    ExitCode::SUCCESS
}
