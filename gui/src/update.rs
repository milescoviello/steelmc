//! A slim line above the tabs when a newer release is out. Quiet: it looks at most once a day, says nothing when
//! offline or up to date, and Not now hides it until the next version. Update runs steelmc-update, which fetches and
//! checks the new package; the package manager asks for the password.

use crate::runner::Runner;
use crate::theme::{ACCENT, EDGE, TEXT, body_font};
use crate::widgets::button::{Button, flat};
use crate::widgets::paint::fill;
use eframe::egui::{Align, Align2, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};

pub const HEIGHT: f32 = 31.0;

/// Where the app learns of a new release, off the GUI thread: a slow network must never hold up a page.
pub trait Updates: Send {
    /// The version to offer, if there is one.
    fn check(&mut self) -> Option<String>;
}

/// steelmc-update running: its exit status once it's done (None until then; Some(None) when it was killed).
pub trait Running {
    fn exit_status(&mut self) -> Option<Option<i32>>;
}

impl Running for std::process::Child {
    fn exit_status(&mut self) -> Option<Option<i32>> {
        match self.try_wait() {
            Ok(Some(status)) => Some(status.code()),
            Ok(None) => None,
            Err(_) => Some(None),
        }
    }
}

/// Starts steelmc-update with these arguments.
pub type Launch = Box<dyn FnMut(&[&str]) -> std::io::Result<Box<dyn Running>>>;

pub struct UpdateBar {
    runner: Runner<Box<dyn Updates>, UpdateBar>,
    dismiss: Box<dyn FnMut(&str)>,
    launch: Launch,
    running: Option<Box<dyn Running>>,
    pub version: Option<String>,
    pub shown: bool,
    pub text: String,
    pub update_shown: bool,
    pub update_enabled: bool,
    pub later: String,
}

impl UpdateBar {
    pub fn new(
        runner: Runner<Box<dyn Updates>, UpdateBar>,
        dismiss: Box<dyn FnMut(&str)>,
        launch: Launch,
    ) -> UpdateBar {
        UpdateBar {
            runner,
            dismiss,
            launch,
            running: None,
            version: None,
            shown: false,
            text: String::new(),
            update_shown: true,
            update_enabled: true,
            later: "Not now".to_owned(),
        }
    }

    pub fn look(&mut self) {
        self.runner.submit(|updates| {
            let found = updates.check();
            Box::new(move |bar: &mut UpdateBar| bar.offer(found))
        });
    }

    fn offer(&mut self, version: Option<String>) {
        if let Some(version) = version {
            self.text = format!("SteelMC {version} is out.");
            self.version = Some(version);
            self.update_enabled = true;
            self.shown = true;
        }
    }

    pub fn not_now(&mut self) {
        if let Some(version) = &self.version {
            (self.dismiss)(version);
        }
        self.shown = false;
    }

    pub fn start_update(&mut self) {
        self.update_enabled = false;
        self.text = format!("Updating to {}...", self.version.as_deref().unwrap_or(""));
        match (self.launch)(&["--yes", "--graphical"]) {
            Ok(running) => self.running = Some(running),
            Err(_) => self.finished(1),
        }
    }

    pub fn finished(&mut self, code: i32) {
        self.running = None;
        if code == 0 {
            self.text = format!("Updated to {}. Reopen SteelMC to use it.", self.version.as_deref().unwrap_or(""));
            self.update_shown = false;
            "OK".clone_into(&mut self.later);
        } else {
            "The update didn't finish. steelmc-update in a terminal shows why.".clone_into(&mut self.text);
            self.update_enabled = true;
        }
    }

    /// What finished: the check, or steelmc-update. True while steelmc-update runs, so the window looks again soon.
    pub fn tick(&mut self) -> bool {
        loop {
            let done = self.runner.finished();
            if done.is_empty() {
                break;
            }
            for apply in done {
                apply(self);
            }
        }
        if let Some(status) = self.running.as_mut().and_then(|r| r.exit_status()) {
            self.finished(status.unwrap_or(1));
        }
        self.running.is_some()
    }

    /// The bar across the top of `ui`, when it's shown; how tall it was.
    pub fn show(&mut self, ui: &mut Ui) -> f32 {
        if !self.shown {
            return 0.0;
        }
        let r = Rect::from_min_size(ui.max_rect().min, vec2(ui.max_rect().width(), HEIGHT));
        fill(ui.painter(), r, EDGE);
        fill(ui.painter(), Rect::from_min_max(pos2(r.left(), r.bottom() - 1.0), r.max), ACCENT);
        ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, &self.text, body_font(), TEXT);
        let inner = Rect::from_min_max(pos2(r.left() + 12.0, r.top() + 4.0), pos2(r.right() - 8.0, r.bottom() - 5.0));
        ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::right_to_left(Align::Center)), |ui| {
            if flat(ui, &self.later).clicked() {
                self.not_now();
            }
            if self.update_shown && Button::new("Update").small().enabled(self.update_enabled).show(ui).clicked() {
                self.start_update();
            }
        });
        ui.allocate_rect(r, Sense::hover());
        HEIGHT
    }
}

/// steelmc-update beside this program (where make install and the packages put both), or on PATH.
pub fn launch_steelmc_update(args: &[&str]) -> std::io::Result<Box<dyn Running>> {
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("steelmc-update")));
    let program =
        beside.filter(|p| p.is_file()).map_or_else(|| "steelmc-update".into(), std::path::PathBuf::into_os_string);
    let child = std::process::Command::new(program).args(args).spawn()?;
    Ok(Box::new(child))
}

/// The newest release on GitHub, looked at at most once a day as steelmc-update's app check decides.
pub struct Releases;

impl Updates for Releases {
    fn check(&mut self) -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
        let state = steelmc_update::app::state_path();
        let root = steelmc_update::real::install_root(&exe);
        let look = steelmc_update::app::Look {
            state_file: &state,
            now,
            root: &root,
            probe: &exe,
            installed: steelmc_devices::VERSION,
            turned_off: steelmc_update::app::turned_off(),
        };
        steelmc_update::app::check_for_app(&look, &mut steelmc_update::real::Real::new())
    }
}

/// Not now, kept in steelmc-update's state file. If it can't be written the banner comes back next time, so say so.
pub fn dismiss(version: &str) {
    if let Err(e) = steelmc_update::app::dismiss(&steelmc_update::app::state_path(), version) {
        eprintln!("steelmc: couldn't keep Not now for {version} ({e}); the update notice will show again");
    }
}
