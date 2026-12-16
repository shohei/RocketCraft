//! Finds newer releases on GitHub and puts them in place of the running app.
//!
//! The only request made without a click asks GitHub for the latest release. A package is used
//! only when its size and SHA-256 match what GitHub's API states for it. The old version stays
//! until the new one is complete, and comes back if the exchange fails.
use crate::app::App;
use crate::theme;
use eframe::egui::{self, RichText};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The repository that holds the releases. It has to be public: requests carry no credentials.
macro_rules! repo {
    () => {
        "shohei/RocketCraft-releases"
    };
}
const LATEST: &str = concat!("https://api.github.com/repos/", repo!(), "/releases/latest");
const PAGE: &str = concat!("https://github.com/", repo!(), "/releases/latest");
const DOWNLOADS: &str = concat!("https://github.com/", repo!(), "/releases/download/");
/// Packages are about 12 MB.
const LARGEST: u64 = 500 << 20;
const DAY: Duration = Duration::from_secs(24 * 3600);

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    /// For this system; `None` when the release has no usable one.
    pub package: Option<Package>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    name: String,
    url: String,
    size: u64,
    sha256: String,
}

#[derive(Clone, Default)]
pub enum State {
    #[default]
    Unknown,
    Checking,
    Latest,
    Available(Release),
    Installing(Release),
    /// In place; runs from the next start.
    Installed(String),
    Failed(String, Option<Release>),
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    done: AtomicU64,
}

impl Shared {
    fn set(&self, s: State) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }
}

#[derive(Default)]
pub struct Updater {
    shared: Arc<Shared>,
    /// Whether the window is open.
    pub open: bool,
    /// Check without being asked. `None` where that never happens: tests, screenshots, debug builds.
    pub auto: Option<bool>,
    ask: bool,
    next: Option<Instant>,
    /// Stops the running installation.
    cancel: Arc<AtomicBool>,
    /// Close the app as soon as the new version is in place.
    restart: bool,
    /// Start the new version when the app exits.
    pub relaunch: bool,
}

impl Updater {
    pub fn new(auto: bool) -> Updater {
        clean();
        Updater { auto: auto.then(wants_checks), ..Default::default() }
    }

    pub fn state(&self) -> State {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    #[cfg(test)]
    pub fn set(&self, s: State) {
        self.shared.set(s);
    }

    /// Check now, and show the answer whatever it is.
    pub fn check(&mut self) {
        self.open = true;
        self.ask = true;
    }

    fn start_check(&mut self, ctx: &egui::Context, asked: bool) {
        let before = self.state();
        if matches!(before, State::Checking | State::Installing(_) | State::Installed(_)) {
            return;
        }
        self.shared.set(State::Checking);
        let (shared, ctx) = (self.shared.clone(), ctx.clone());
        std::thread::spawn(move || {
            shared.set(match latest() {
                Ok(r) if newer(&r.version, env!("CARGO_PKG_VERSION")) => State::Available(r),
                Ok(_) => State::Latest,
                Err(e) if asked => State::Failed(e, None),
                // Offline is normal. Keep what an earlier check found.
                Err(_) => before,
            });
            ctx.request_repaint();
        });
    }

    fn install(&mut self, ctx: &egui::Context, r: Release) {
        let Some(package) = r.package.clone() else { return };
        self.shared.done.store(0, Ordering::Relaxed);
        self.cancel = Default::default();
        self.shared.set(State::Installing(r.clone()));
        self.restart = true;
        let (shared, cancel, ctx) = (self.shared.clone(), self.cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            let progress = |n| {
                let go = !cancel.load(Ordering::Relaxed);
                if go {
                    shared.done.store(n, Ordering::Relaxed);
                    ctx.request_repaint();
                }
                go
            };
            let result = Target::current().and_then(|t| install(&package, &r.version, &t, &progress));
            shared.set(match result {
                Ok(()) => State::Installed(r.version),
                // The window already went back to the offer.
                Err(_) if cancel.load(Ordering::Relaxed) => return,
                Err(e) => State::Failed(e, Some(r)),
            });
            ctx.request_repaint();
        });
    }

    /// Start the new version; called as the app exits.
    pub fn exit(&mut self) {
        if std::mem::take(&mut self.relaunch) {
            if let Err(e) = Target::current().and_then(|t| t.start()) {
                eprintln!("{e}");
            }
        }
    }
}

/// Runs every frame: starts checks, and restarts once the new version is in place.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let u = &mut app.updater;
    let due = u.auto == Some(true) && u.next.is_none_or(|t| Instant::now() >= t);
    if due || u.ask {
        u.next = Some(Instant::now() + DAY);
        let asked = std::mem::take(&mut u.ask);
        u.start_check(ctx, asked);
    }
    if u.restart && matches!(u.state(), State::Installed(_)) {
        u.restart = false;
        restart(app, ctx);
    }
}

fn restart(app: &mut App, ctx: &egui::Context) {
    app.updater.relaunch = true;
    app.updater.open = false;
    // Asks about unsaved projects first.
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}

/// The button in the title bar, shown while there is something to do.
pub fn pill(app: &mut App, ui: &mut egui::Ui) {
    let text = match app.updater.state() {
        State::Available(r) | State::Failed(_, Some(r)) => format!("Update to {}", r.version),
        State::Installing(_) => "Updating...".into(),
        State::Installed(_) => "Restart to update".into(),
        _ => return,
    };
    let b = egui::Button::new(RichText::new(text).size(12.0).color(theme::TEXT)).fill(theme::ACCENT_DARK).corner_radius(10.0);
    if ui.add(b).on_hover_text("A newer version of RocketCraft is available.").clicked() {
        app.updater.open = true;
    }
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.updater.open || app.closing.is_some() {
        return;
    }
    let state = app.updater.state();
    let modal = egui::Modal::new("update".into()).show(ctx, |ui| {
        ui.set_width(400.0);
        let title = |ui: &mut egui::Ui, s: &str| {
            ui.label(RichText::new(s).strong().size(16.0));
            ui.add_space(6.0);
        };
        let mut close = false;
        match &state {
            State::Unknown | State::Checking => {
                title(ui, "Checking for updates...");
                ui.spinner();
            }
            State::Latest => {
                title(ui, "RocketCraft is up to date");
                ui.label(theme::dim(concat!("Version ", env!("CARGO_PKG_VERSION"))));
            }
            State::Available(r) => {
                title(ui, &format!("RocketCraft {} is available", r.version));
                ui.label(theme::dim(concat!("You have version ", env!("CARGO_PKG_VERSION"), ".")));
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(plain(&r.notes));
                });
                ui.add_space(8.0);
                let can = Target::current().and_then(|_| r.package.as_ref().map(|_| ()).ok_or("This release has no package for your system.".into()));
                if let Err(e) = &can {
                    theme::notice(ui, theme::WARN, e);
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    if can.is_ok() {
                        let b = egui::Button::new(RichText::new("Update and restart").strong()).fill(theme::ACCENT_DARK);
                        if ui.add(b).on_hover_text("Unsaved projects are asked about first.").clicked() {
                            app.updater.install(ctx, r.clone());
                        }
                    }
                    page(ui);
                    close |= ui.button("Later").clicked();
                });
            }
            State::Installing(r) => {
                title(ui, &format!("Updating to {}", r.version));
                let (done, all) = (app.updater.shared.done.load(Ordering::Relaxed), r.package.as_ref().map_or(1, |p| p.size));
                let text = if done < all { format!("{:.1} of {:.1} MB", done as f64 / 1e6, all as f64 / 1e6) } else { "Installing...".into() };
                ui.add(egui::ProgressBar::new(done as f32 / all.max(1) as f32).text(text).fill(theme::ACCENT_DARK));
                ui.add_space(8.0);
                if ui.add_enabled(done < all, egui::Button::new("Cancel")).clicked() {
                    app.updater.cancel.store(true, Ordering::Relaxed);
                    app.updater.restart = false;
                    app.updater.shared.set(State::Available(r.clone()));
                }
            }
            State::Installed(v) => {
                title(ui, &format!("RocketCraft {v} is installed"));
                ui.label("It runs from the next start.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Restart now").clicked() {
                        restart(app, ctx);
                    }
                    close |= ui.button("Later").clicked();
                });
            }
            State::Failed(e, r) => {
                title(ui, if r.is_some() { "The update was not installed" } else { "Could not check for updates" });
                theme::notice(ui, theme::WARN, e);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Try again").clicked() {
                        match r {
                            Some(r) => app.updater.install(ctx, r.clone()),
                            None => app.updater.ask = true,
                        }
                    }
                    page(ui);
                    close |= ui.button("Close").clicked();
                });
            }
        }
        if let Some(on) = &mut app.updater.auto {
            ui.add_space(8.0);
            if ui.checkbox(on, "Check for updates when RocketCraft starts").changed() {
                let saved = settings().ok_or("No settings folder.".to_string()).and_then(|p| save_checks(&p, *on));
                if let Err(e) = saved {
                    app.toast = Some((format!("The setting was not saved: {e}"), true, f64::NAN));
                }
            }
        }
        if matches!(state, State::Latest) {
            ui.add_space(8.0);
            close |= ui.button("Close").clicked();
        }
        close
    });
    if modal.inner || modal.should_close() {
        app.updater.open = false;
    }
}

fn page(ui: &mut egui::Ui) {
    if ui.button("Open download page").clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(PAGE));
    }
}

/// Release notes without Markdown marks and the table of files.
fn plain(notes: &str) -> String {
    let mut out: Vec<String> = vec![];
    for line in notes.lines().map(str::trim_end).filter(|l| !l.starts_with('|')) {
        let line = line.trim_start_matches('#').replace("**", "").replace('`', "");
        let line = line.strip_prefix("- ").map_or(line.clone(), |l| format!("•  {l}"));
        if !(line.is_empty() && out.last().is_none_or(|l| l.is_empty())) {
            out.push(line);
        }
    }
    out.join("\n").trim().into()
}

// ---- settings ----

fn settings() -> Option<PathBuf> {
    let var = |k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    Some(base?.join("RocketCraft").join("settings.json"))
}

fn wants_checks() -> bool {
    settings().is_none_or(|p| read_checks(&p))
}

fn read_checks(path: &Path) -> bool {
    let v: Option<Value> = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    v.and_then(|v| v["check_for_updates"].as_bool()).unwrap_or(true)
}

fn save_checks(path: &Path, on: bool) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    std::fs::write(path, json!({ "check_for_updates": on }).to_string()).map_err(|e| e.to_string())
}

// ---- GitHub ----

fn get(url: &str, limit: Duration) -> Result<ureq::Body, String> {
    let answer = Duration::from_secs(15);
    // A connection sometimes goes silent; a second one usually works.
    ask(url, limit, answer).or_else(|_| ask(url, limit, answer))
}

/// `answer` limits each wait before the body starts, `limit` everything.
fn ask(url: &str, limit: Duration, answer: Duration) -> Result<ureq::Body, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_resolve(Some(answer))
        .timeout_connect(Some(answer))
        .timeout_send_request(Some(answer))
        .timeout_recv_response(Some(answer))
        .timeout_global(Some(limit))
        .user_agent("RocketCraft")
        .build()
        .into();
    match agent.get(url).call() {
        Ok(r) => Ok(r.into_body()),
        Err(ureq::Error::StatusCode(403 | 429)) => Err("GitHub is limiting requests from this network. Try again in an hour.".into()),
        Err(ureq::Error::StatusCode(404)) => Err("GitHub has no public release of RocketCraft.".into()),
        Err(e) => Err(format!("GitHub did not answer: {e}")),
    }
}

fn latest() -> Result<Release, String> {
    let text = get(LATEST, Duration::from_secs(30))?.read_to_string().map_err(|e| e.to_string())?;
    let suffix = if cfg!(target_os = "macos") {
        "-macos-universal.dmg"
    } else if cfg!(windows) {
        "-windows-x64.zip"
    } else {
        "(none)"
    };
    parse(&text, suffix)
}

fn parse(text: &str, suffix: &str) -> Result<Release, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("Unexpected answer from GitHub: {e}"))?;
    let tag = v["tag_name"].as_str().unwrap_or_default();
    let version = tag.strip_prefix('v').unwrap_or(tag).to_string();
    if numbers(&version).is_none() {
        return Err("Unexpected answer from GitHub: no version.".into());
    }
    let package = v["assets"].as_array().into_iter().flatten().find_map(|a| {
        let p = Package {
            name: a["name"].as_str()?.into(),
            url: a["browser_download_url"].as_str()?.into(),
            size: a["size"].as_u64()?,
            sha256: a["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase(),
        };
        (p.name == format!("RocketCraft-{version}{suffix}") && p.url.starts_with(DOWNLOADS) && p.size <= LARGEST).then_some(p)
    });
    Ok(Release { version, notes: v["body"].as_str().unwrap_or_default().into(), package })
}

fn numbers(v: &str) -> Option<[u64; 3]> {
    let parts: Vec<u64> = v.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn newer(a: &str, b: &str) -> bool {
    numbers(a) > numbers(b)
}

/// Copies `from` to `to`, and fails unless it is exactly the stated package.
fn receive(mut from: impl Read, to: &Path, p: &Package, progress: &dyn Fn(u64) -> bool) -> Result<(), String> {
    let mut file = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let (mut hash, mut done, mut buf) = (Sha256::new(), 0u64, vec![0u8; 1 << 16]);
    loop {
        let n = from.read(&mut buf).map_err(|e| format!("The download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > p.size {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        if !progress(done) {
            return Err("Cancelled.".into());
        }
    }
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if done != p.size || sum != p.sha256 {
        return Err("The download does not match the release, so it was discarded.".into());
    }
    Ok(())
}

// ---- installing ----

/// What the update replaces.
enum Target {
    /// `RocketCraft.app`.
    Bundle(PathBuf),
    /// `RocketCraft.exe`; `rocketcraft-cli.exe` beside it is replaced too.
    Exe(PathBuf),
}

impl Target {
    fn current() -> Result<Target, String> {
        Target::of(&std::env::current_exe().map_err(|e| e.to_string())?)
    }

    fn of(exe: &Path) -> Result<Target, String> {
        if cfg!(windows) {
            return Ok(Target::Exe(exe.into()));
        }
        let app = exe.ancestors().nth(3).filter(|p| p.extension().is_some_and(|e| e == "app"));
        let app = app.ok_or("This copy was not installed from a release, so it cannot update itself.")?;
        if app.starts_with("/Volumes") || app.components().any(|c| c.as_os_str() == "AppTranslocation") {
            return Err("Move RocketCraft to the Applications folder and open it from there to update it.".into());
        }
        Ok(Target::Bundle(app.into()))
    }

    fn start(&self) -> Result<(), String> {
        let mut c = match self {
            Target::Bundle(app) => {
                let mut c = std::process::Command::new("/usr/bin/open");
                c.arg("-n").arg(app);
                c
            }
            Target::Exe(exe) => std::process::Command::new(exe),
        };
        c.spawn().map(|_| ()).map_err(|e| format!("The new version did not start: {e}"))
    }
}

const TEMP: &str = ".rocketcraft-update-";

/// A folder of our own, removed when dropped.
struct Temp(PathBuf);

impl Temp {
    /// In `dir`, so that moving things out of it is a rename.
    fn new(dir: &Path) -> Result<Temp, String> {
        // A cancelled run may still be using its folder.
        static RUN: AtomicU64 = AtomicU64::new(0);
        let p = dir.join(format!("{TEMP}{}-{}", std::process::id(), RUN.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir(&p).map_err(|e| format!("Cannot write to {}: {e}", dir.display()))?;
        Ok(Temp(p))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn install(p: &Package, version: &str, target: &Target, progress: &dyn Fn(u64) -> bool) -> Result<(), String> {
    let (Target::Bundle(path) | Target::Exe(path)) = target;
    let temp = Temp::new(path.parent().ok_or("The app has no folder.")?)?;
    let file = temp.0.join("package");
    receive(get(&p.url, Duration::from_secs(900))?.into_reader(), &file, p, progress)?;
    match target {
        Target::Bundle(app) => {
            let new = temp.0.join("new.app");
            unpack_dmg(&file, &temp.0.join("disk"), &new, version)?;
            exchange(&[(app.clone(), new)], |p| temp.0.join(p.file_name().unwrap_or_default()))
        }
        Target::Exe(exe) => {
            let mut files = vec![(exe.clone(), temp.0.join("new.exe"))];
            unpack_exe(&file, "RocketCraft.exe", &files[0].1)?;
            let cli = exe.with_file_name("rocketcraft-cli.exe");
            if cli.exists() {
                files.push((cli, temp.0.join("new-cli.exe")));
                unpack_exe(&file, "rocketcraft-cli.exe", &files[1].1)?;
            }
            // A running program can be renamed but not deleted; the next start does that.
            exchange(&files, old_exe)
        }
    }
}

fn old_exe(p: &Path) -> PathBuf {
    p.with_extension("exe.old")
}

/// Delete what earlier updates left behind: the replaced programs on Windows, and the folder of
/// an update that was cut off.
fn clean() {
    if let Ok(Target::Bundle(path) | Target::Exe(path)) = Target::current() {
        for e in path.parent().and_then(|d| d.read_dir().ok()).into_iter().flatten().flatten() {
            let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a > Duration::from_secs(3600)));
            if old && e.file_name().to_string_lossy().starts_with(TEMP) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    if cfg!(windows) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::remove_file(old_exe(&exe));
            let _ = std::fs::remove_file(old_exe(&exe.with_file_name("rocketcraft-cli.exe")));
        }
    }
}

/// Puts each `(current, new)` in place, moving the current one to `aside`. All or nothing.
fn exchange(files: &[(PathBuf, PathBuf)], aside: impl Fn(&Path) -> PathBuf) -> Result<(), String> {
    let mut done: Vec<&PathBuf> = vec![];
    for (current, new) in files {
        let old = aside(current);
        let _ = std::fs::remove_file(&old);
        let step = std::fs::rename(current, &old).and_then(|()| {
            std::fs::rename(new, current).inspect_err(|_| {
                let _ = std::fs::rename(&old, current);
            })
        });
        if let Err(e) = step {
            for c in done {
                let _ = std::fs::rename(c, c.with_extension("failed"));
                let _ = std::fs::rename(aside(c), c);
                let _ = std::fs::remove_file(c.with_extension("failed"));
            }
            return Err(format!("{} could not be replaced: {e}", current.display()));
        }
        done.push(current);
    }
    Ok(())
}

fn unpack_exe(zip: &Path, name: &str, to: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let inside = z.file_names().find(|n| n.rsplit('/').next() == Some(name)).map(String::from);
    let mut entry = z.by_name(&inside.ok_or(format!("The package has no {name}."))?).map_err(|e| e.to_string())?;
    let mut out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    std::io::copy(&mut entry, &mut out).map(|_| ()).map_err(|e| e.to_string())
}

fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<String, String> {
    let o = std::process::Command::new(program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim().into())
    } else {
        Err(format!("{program}: {}", String::from_utf8_lossy(&o.stderr).trim()))
    }
}

/// Copies the app out of a disk image, and checks that it is whole and the expected version.
fn unpack_dmg(dmg: &Path, mount: &Path, to: &Path, version: &str) -> Result<(), String> {
    std::fs::create_dir_all(mount).map_err(|e| e.to_string())?;
    let hdiutil = "/usr/bin/hdiutil";
    run(hdiutil, &["attach".as_ref(), "-quiet".as_ref(), "-nobrowse".as_ref(), "-readonly".as_ref(), "-mountpoint".as_ref(), mount.as_ref(), dmg.as_ref()])?;
    let copied = run("/usr/bin/ditto", &[mount.join("RocketCraft.app").as_ref(), to.as_ref()]);
    let detached = run(hdiutil, &["detach".as_ref(), "-quiet".as_ref(), "-force".as_ref(), mount.as_ref()]);
    copied.and(detached)?;
    run("/usr/bin/codesign", &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), to.as_ref()])?;
    let plist = to.join("Contents/Info.plist");
    let found = run("/usr/bin/plutil", &["-extract".as_ref(), "CFBundleShortVersionString".as_ref(), "raw".as_ref(), plist.as_ref()])?;
    if found != version {
        return Err(format!("The package holds version {found}, not {version}."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("rocketcraft-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn answer(tag: &str, url: &str) -> String {
        let name = format!("RocketCraft-{}-windows-x64.zip", tag.trim_start_matches('v'));
        json!({ "tag_name": tag, "body": "**New**\n- `x`\n\n| a |\n|---|\n\nEnd", "assets": [
            { "name": "other.zip", "browser_download_url": url, "size": 1, "digest": "sha256:00" },
            { "name": name, "browser_download_url": url, "size": 3, "digest": "sha256:AB" },
        ]})
        .to_string()
    }

    #[test]
    fn releases_are_read_and_compared() {
        let url = format!("{DOWNLOADS}v1.10.0/x.zip");
        let r = parse(&answer("v1.10.0", &url), "-windows-x64.zip").unwrap();
        assert_eq!((r.version.as_str(), r.package.as_ref().unwrap().sha256.as_str()), ("1.10.0", "ab"));
        assert_eq!(plain(&r.notes), "New\n•  x\n\nEnd");
        assert!(newer("1.10.0", "1.9.9") && !newer("1.9.9", "1.9.9") && !newer("0.1.2", "0.2.0"));
        assert!(parse(&answer("v1.10.0", &url), "-macos-universal.dmg").unwrap().package.is_none());
        assert!(parse(&answer("v1.10.0", "https://example.com/x.zip"), "-windows-x64.zip").unwrap().package.is_none());
        assert!(parse("{}", "").is_err() && parse("<html>", "").is_err());
    }

    #[test]
    fn only_the_stated_package_is_accepted() {
        let dir = folder("receive");
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let p = |size, sha: &str| Package { name: String::new(), url: String::new(), size, sha256: sha.into() };
        let to = dir.join("f");
        assert_eq!(receive(&b"abc"[..], &to, &p(3, abc), &|_| true), Ok(()));
        assert!(receive(&b"abd"[..], &to, &p(3, abc), &|_| true).is_err());
        assert!(receive(&b"abcd"[..], &to, &p(3, abc), &|_| true).is_err());
        assert!(receive(&b"ab"[..], &to, &p(3, abc), &|_| true).is_err());
        assert!(receive(&b"abc"[..], &to, &p(3, abc), &|_| false).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn programs_are_exchanged_together_or_not_at_all() {
        let dir = folder("exchange");
        let at = |n: &str| dir.join(n);
        let read = |n: &str| std::fs::read_to_string(at(n)).unwrap();
        let mut z = zip::ZipWriter::new(std::fs::File::create(at("p.zip")).unwrap());
        for (n, text) in [("RocketCraft.exe", "new"), ("rocketcraft-cli.exe", "new cli")] {
            z.start_file(format!("RocketCraft-9/{n}"), zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        std::fs::write(at("a.exe"), "old").unwrap();
        std::fs::write(at("b.exe"), "old cli").unwrap();
        let files = [(at("a.exe"), at("a.new")), (at("b.exe"), at("b.new"))];

        unpack_exe(&at("p.zip"), "RocketCraft.exe", &at("a.new")).unwrap();
        assert!(exchange(&files, old_exe).is_err(), "b.new is missing");
        assert_eq!((read("a.exe"), read("b.exe")), ("old".into(), "old cli".into()));

        unpack_exe(&at("p.zip"), "RocketCraft.exe", &at("a.new")).unwrap();
        unpack_exe(&at("p.zip"), "rocketcraft-cli.exe", &at("b.new")).unwrap();
        exchange(&files, old_exe).unwrap();
        assert_eq!((read("a.exe"), read("b.exe")), ("new".into(), "new cli".into()));
        assert_eq!(read("a.exe.old"), "old");
        assert!(unpack_exe(&at("p.zip"), "missing.exe", &at("c")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_silent_server_does_not_hold_the_update() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}/", l.local_addr().unwrap());
        std::thread::spawn(move || l.incoming().collect::<Vec<_>>());
        let begin = Instant::now();
        assert!(ask(&url, Duration::from_secs(60), Duration::from_secs(1)).is_err());
        assert!(begin.elapsed() < Duration::from_secs(5), "{:?}", begin.elapsed());
    }

    #[test]
    fn the_setting_is_kept() {
        let dir = folder("settings");
        let file = dir.join("sub/settings.json");
        assert!(read_checks(&file), "on until turned off");
        save_checks(&file, false).unwrap();
        assert!(!read_checks(&file));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
#[cfg(test)]
mod online {
    #[test]
    #[ignore = "asks GitHub"]
    fn github_answers() {
        let r = super::latest().unwrap();
        println!("{} {:?}", r.version, r.package);
        assert!(r.package.is_some() || cfg!(target_os = "linux"));
    }
}
