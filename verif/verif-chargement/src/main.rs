//! Load test for the mods folder, to run before installing a mod.
//!
//! `verif-chargement <mods folder or mod file>...` loads each .asi and .dll
//! (but ViceHook.dll) in a process of its own, beside a stand-in ViceHook
//! (`faux-vicehook`, built next to this program). In that process it:
//! - starts threads with a 32 KiB stack before and after, as the game does
//!   (the mod's DllMain runs on each: a big frame there crashed the game),
//! - runs the mod's scripts for 300 frames, natives answering 0, then again
//!   with natives answering 1, so the mods see a player and run their code,
//! - checks the process is still alive at the end.
//!
//! A crash shows as the process's exit code (0xC00000FD: stack overflow,
//! 0xC0000005: bad memory access, 0xC0000409: abort). It does not replace a
//! game session: the game's real natives and hooks are not there.
//!
//! `VERIF_DETAIL=1` shows every line the mods wrote; `VERIF_IMAGES` sets the
//! number of frames (300 by default). An internal error a mod logs is a
//! failure, even if the mod stopped cleanly; `VERIF_ERREUR_ATTENDUE=1` turns
//! that around, for the test mod that fails on purpose.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

const CHILD: &str = "--un";
const TIMEOUT: Duration = Duration::from_secs(40);
/// Files copied beside the mod: the settings it may read.
const SIDE_FILES: [&str; 3] = ["ReglagesMods.ini", "NativeSettings.xml", "KeepMyHUD.ini"];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some(CHILD) {
        return child(&args[1..]);
    }
    if args.is_empty() {
        eprintln!("usage : verif-chargement <dossier mods ou fichier>...");
        return ExitCode::from(2);
    }
    let mods = candidates(&args);
    if mods.is_empty() {
        eprintln!("aucun .asi ni .dll a verifier");
        return ExitCode::from(2);
    }
    let mut failed = 0;
    for m in &mods {
        for natives in ["0", "1"] {
            let (ok, detail) = run_one(m, natives);
            let name = m.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            println!("{} {name} (natifs a {natives}) : {detail}", if ok { "OK    " } else { "ECHEC " });
            if !ok {
                failed += 1;
            }
        }
    }
    println!("{} essai(s), {failed} echec(s)", mods.len() * 2);
    if failed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Every .asi and .dll named, or found in a folder named, but ViceHook.dll.
fn candidates(args: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for a in args {
        let p = PathBuf::from(a);
        let files: Vec<PathBuf> = if p.is_dir() {
            std::fs::read_dir(&p).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
        } else {
            vec![p]
        };
        out.extend(files.into_iter().filter(|f| {
            let ext = f.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
            matches!(ext.as_deref(), Some("asi" | "dll")) && name != "vicehook.dll"
        }));
    }
    out.sort();
    out
}

/// Runs one mod in a child process; says whether it lived and how.
fn run_one(module: &Path, natives: &str) -> (bool, String) {
    let Ok(me) = std::env::current_exe() else { return (false, "programme introuvable".into()) };
    let fake = me.with_file_name("ViceHook.dll");
    if !fake.is_file() {
        return (false, format!("faux ViceHook absent : {}", fake.display()));
    }
    let dir = std::env::temp_dir().join(format!("verif-mods-{}-{natives}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    if let Err(e) = prepare(&dir, module, &fake) {
        return (false, format!("preparation impossible : {e}"));
    }
    // Output to a file, not a pipe: a talkative mod would fill the pipe and
    // block, since it is read only at the end.
    let out_path = dir.join("sortie.txt");
    let (Ok(out), Ok(err)) = (std::fs::File::create(&out_path), std::fs::File::create(dir.join("erreurs.txt"))) else {
        return (false, "fichier de sortie impossible".into());
    };
    let child = Command::new(&me)
        .args([CHILD, &dir.join(module.file_name().unwrap_or_default()).to_string_lossy()])
        .env("VERIF_NATIFS", natives)
        .current_dir(&dir)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .spawn();
    let Ok(mut child) = child else { return (false, "lancement impossible".into()) };
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                break None;
            }
        }
    };
    let _ = child.wait();
    let output = std::fs::read_to_string(&out_path).unwrap_or_default()
        + &std::fs::read_to_string(dir.join("erreurs.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    let summary = output.lines().rev().find(|l| l.starts_with("bilan :")).unwrap_or("").to_owned();
    // VERIF_DETAIL=1: every line the mod wrote, not just the summary.
    let summary = if std::env::var("VERIF_DETAIL").is_ok_and(|v| v == "1") {
        format!("{summary}\n{}", output.lines().filter(|l| !l.starts_with("bilan :")).collect::<Vec<_>>().join("\n"))
    } else {
        summary
    };
    match status.and_then(|s| s.code()) {
        // The summary line too: a mod that ends the process itself is no pass.
        Some(0) if summary.starts_with("bilan :") => (true, summary),
        Some(0) => (false, "le processus s'est termine sans bilan : le mod l'a arrete lui-meme ?".into()),
        Some(6) => (false, summary),
        Some(code) => {
            let tail: Vec<&str> = output.lines().rev().take(8).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            (false, format!("arret brutal, code {:#010x} ({})\n{}", code as u32, meaning(code as u32), tail.join("\n")))
        }
        None => (false, format!("bloque plus de {} s", TIMEOUT.as_secs())),
    }
}

fn meaning(code: u32) -> &'static str {
    match code {
        0xC00000FD => "depassement de pile",
        0xC0000005 => "acces memoire interdit",
        0xC0000409 => "arret force, souvent une erreur interne non rattrapee",
        0xC000001D => "instruction illegale",
        _ => "voir le code Windows",
    }
}

fn prepare(dir: &Path, module: &Path, fake: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::copy(fake, dir.join("ViceHook.dll"))?;
    std::fs::copy(module, dir.join(module.file_name().unwrap_or_default()))?;
    if let Some(folder) = module.parent() {
        for side in SIDE_FILES {
            let from = folder.join(side);
            if from.is_file() {
                std::fs::copy(&from, dir.join(side))?;
            }
        }
    }
    Ok(())
}

// ---- The child process: one mod ----

type Counts = unsafe extern "C" fn(*mut usize, *mut usize, *mut usize, *mut usize);

fn load(path: &Path) -> Result<*mut core::ffi::c_void, String> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: A NUL-terminated path. Loading runs the module's DllMain.
    let h = unsafe { windows_sys::Win32::System::LibraryLoader::LoadLibraryW(wide.as_ptr()) };
    if h.is_null() { Err(format!("LoadLibrary a refuse {}", path.display())) } else { Ok(h) }
}

/// Threads with a 32 KiB stack, as some of the game's: DllMain runs on each.
fn small_threads() {
    let threads: Vec<_> = (0..16)
        .filter_map(|_| std::thread::Builder::new().stack_size(32 * 1024).spawn(|| ()).ok())
        .collect();
    for t in threads {
        let _ = t.join();
    }
}

fn child(args: &[String]) -> ExitCode {
    let Some(module) = args.first().map(PathBuf::from) else { return ExitCode::from(2) };
    let fake = match load(&module.with_file_name("ViceHook.dll")) {
        Ok(h) => h,
        Err(e) => {
            println!("bilan : {e}");
            return ExitCode::from(3);
        }
    };
    // SAFETY: Our stand-in exports it with this signature.
    let counts: Option<Counts> = unsafe {
        windows_sys::Win32::System::LibraryLoader::GetProcAddress(fake.cast(), c"verifCounts".as_ptr().cast())
    }
    .map(|f| unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Counts>(f) });
    let Some(counts) = counts else {
        println!("bilan : ViceHook.dll n'est pas le faux ViceHook");
        return ExitCode::from(3);
    };
    small_threads();
    if let Err(e) = load(&module) {
        println!("bilan : {e}");
        return ExitCode::from(4);
    }
    small_threads();
    let start = Instant::now();
    let (mut registered, mut done, mut ended, mut errors) = (0, 0, 0, 0);
    loop {
        // SAFETY: Four valid pointers.
        unsafe { counts(&mut registered, &mut done, &mut ended, &mut errors) };
        let elapsed = start.elapsed();
        if (registered > 0 && done + ended == registered) || (registered == 0 && elapsed > Duration::from_secs(3)) || elapsed > Duration::from_secs(20) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    small_threads();
    let expected = std::env::var("VERIF_ERREUR_ATTENDUE").is_ok_and(|v| v == "1");
    println!(
        "bilan : charge, {registered} script(s) : {done} ont tourne {} images, {ended} se sont arretes d'eux-memes, {errors} erreur(s) interne(s){} ; threads a petite pile sans souci",
        std::env::var("VERIF_IMAGES").unwrap_or_else(|_| "300".into()),
        if expected { " (attendue)" } else { "" }
    );
    use std::io::Write;
    let _ = std::io::stdout().flush();
    // Leave at once: the scripts wait in scriptWait for good.
    std::process::exit(if done + ended != registered {
        5
    } else if (errors > 0) != expected {
        6
    } else {
        0
    })
}
