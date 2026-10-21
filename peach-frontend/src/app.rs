//! Application state machine: which screen is up, the running game session, and the per-frame
//! update/render split that `main.rs` drives.
//!
//! Screens: Library (01), the game window with its pause panel (`screens::game`), Save states
//! (03), Settings (04). Only the game window, playing, advances the emulator.
//!
//! Each pass of the main loop is one refresh: the session presents one field (`Session::step`:
//! the oldest one the frame queue finished, `runner`), then `pace` sleeps to the next refresh.
//!
//! Files: save states and the resume point beside the disc (`<stem>.sN.state`, the launcher
//! contract's names; an `.m3u`'s stem is the playlist's); the backup RAM in
//! `<data dir>/peach/internal.bup` (`bup`), one for every game, written (after its `.bak`) a
//! moment after the game's last change to it, on reset and on quit; screenshots in
//! `<pictures>/Peach`; the library index, captures and covers in `<cache>/peach`.

use crate::audio::AudioOut;
use crate::config::{self, AUDIO_PACE_MAX_ADJUST, Cli, FAST_FORWARD_PRESENT, TITLE_REFRESH};
use crate::debug_ui::{self, Hotkey, HotkeyMap, TitleInfo};
use crate::glue::{Console, Machine, Options, PEACH_SLOTS};
use crate::input::{Controllers, PORTS, PadReport};
use crate::library::Library;
use crate::pacing::{FpsCounter, Pacer, paced_period};
use crate::runner::{DEPTH, Field, Runner};
use crate::screens::game::{GameScreen, Mode, Outcome, View};
use crate::screens::library::{LibraryOutcome, LibraryScreen};
use crate::screens::settings::{SettingsCtx, SettingsOutcome, SettingsScreen};
use crate::screens::states::{StatesCtx, StatesOutcome, StatesScreen};
use crate::settings::{AudioMode, PictureSize, ResumeMode, Settings};
use crate::slots::{self, SlotSet};
use crate::ui::fmt::frames_to_secs;
use crate::ui::input::{KeyMap, PadMap, UiInput};
use crate::ui::{self, Canvas, Fonts};
use crate::window::Video;
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    Library,
    Game,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Library,
    Game,
    SaveStates { back: Back },
    Settings { back: Back },
}

pub const TOAST_TIME: Duration = Duration::from_millis(1500);
/// How long a notice the player must not miss stays up (the backup RAM's recovery).
pub const NOTICE_TIME: Duration = Duration::from_secs(8);

/// A slot error or `broken` reason that means "written by another state version": basket-app
/// words it "state format N, this build reads M", the core "a state from version N".
fn old_version(why: &str) -> bool {
    why.contains("state format") || why.contains("save state version") || why.contains("a state from version")
}

/// The title a disc file gives the game: the library's display name of its file name, else the
/// file stem.
pub fn game_title(rom: &Path) -> String {
    let file = rom.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match crate::library::names::from_file_name(&file) {
        Some(n) => n.title,
        None => rom.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Saturn".into()),
    }
}

/// The backup RAM's file and when it is owed a write.
pub struct BupFile {
    pub path: PathBuf,
    /// The session field of the game's last change to the RAM not yet in the file.
    pending: Option<u64>,
    pub writes: u64,
}

/// A loaded game and everything that runs it.
pub struct Session {
    /// The console and its frame queue.
    pub runner: Runner,
    pub rom: PathBuf,
    pub game: String,
    /// The backup RAM's file.
    pub bup: BupFile,
    pub slots: SlotSet,
    pub audio: Option<AudioOut>,
    pub pacer: Pacer,
    pub fps: FpsCounter,
    pub paused: bool,
    /// Fast-forward is switched on (Tab); it runs only while not paused.
    pub ff_on: bool,
    pub fast: bool,
    was_fast: bool,
    /// Fields shown in this session (also the backup RAM's write clock).
    pub frames: u64,
    /// The field on screen.
    pub field: Field,
    last_present: Instant,
    last_title: Instant,
    /// PEACH_SH2_ENGINE=step (peach-core reads it at power-on): the reference CPU engine, for
    /// checks only. The frontend offers no way to pick it; when the variable selects it, the
    /// title bar says so for the whole run and a notice says so at the start.
    reference_engine: bool,
    pub started: Instant,
    /// The toast, when it went up and how long it stays.
    pub toast: Option<(String, Instant, Duration)>,
    /// Wall time between the last two fields shown.
    pub paced_ms: f64,
    last_step: Option<Instant>,
    /// Fields after the game's last backup RAM change before its file is written (Settings ›
    /// Saves).
    pub autosave_frames: u64,
    /// The resume question is up, over this picture (0RGB, the 4:3 picture where the last
    /// session quit).
    pub resume_prompt: Option<Vec<u32>>,
    /// When the backup RAM's file was last written (the file's time at start).
    pub save_written: Option<SystemTime>,
    /// How the machine runs (region, render worker, slice).
    pub options: Options,
}

impl Session {
    /// Boot `rom` with the backup RAM from `bup` (the RAM as it powers on until the first write),
    /// with a frame queue of `depth` fields (0 or `runner::DEPTH`), the standard options.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new(rom: &Path, bup: PathBuf, audio_mode: AudioMode, device: Option<&str>, volume: u8, depth: usize) -> Result<Self> {
        Self::with_options(rom, bup, audio_mode, device, volume, depth, Options::standard())
    }

    /// [`Session::new`] running with `opts`.
    pub fn with_options(
        rom: &Path,
        bup: PathBuf,
        audio_mode: AudioMode,
        device: Option<&str>,
        volume: u8,
        depth: usize,
        opts: Options,
    ) -> Result<Self> {
        let mut console = Console::open_with(rom, opts)?;
        let game = match game_title(rom) {
            t if t.is_empty() => console.header_name(),
            t => t,
        };
        println!("disc: {game} [{}]", console.code());
        let loaded = crate::bup::load(&bup);
        if let Some(data) = &loaded.data {
            console.insert_backup(data);
            println!("backup RAM: {}", bup.display());
        }
        let save_written = std::fs::metadata(&bup).and_then(|m| m.modified()).ok();
        let slots = crate::glue::scan_slots(rom);
        let audio = if audio_mode == AudioMode::Off {
            None
        } else {
            match AudioOut::open_on(config::AUDIO_RATE as f64, audio_mode == AudioMode::Muted, device, config::AUDIO_BUFFERING) {
                Ok(a) => {
                    a.set_gain(crate::audio::volume_gain(volume));
                    Some(a)
                }
                Err(e) => {
                    eprintln!("warning: audio unavailable ({e:#}); running without sound");
                    None
                }
            }
        };
        let field = shown_field(&console);
        let now = Instant::now();
        let mut s = Session {
            runner: Runner::new(console, depth),
            rom: rom.to_path_buf(),
            game,
            bup: BupFile { path: bup, pending: None, writes: 0 },
            slots,
            audio,
            pacer: Pacer::new(),
            fps: FpsCounter::new(),
            paused: false,
            ff_on: false,
            fast: false,
            was_fast: false,
            frames: 0,
            field,
            last_present: now,
            last_title: now,
            reference_engine: std::env::var("PEACH_SH2_ENGINE").as_deref() == Ok("step"),
            started: now,
            toast: None,
            paced_ms: 0.0,
            last_step: None,
            autosave_frames: 60,
            resume_prompt: None,
            save_written,
            options: opts,
        };
        if s.reference_engine {
            s.show_notice("PEACH_SH2_ENGINE=step: the reference CPU engine (for checks, slow)");
        }
        if let Some(n) = loaded.notice {
            s.show_notice(n);
        }
        Ok(s)
    }

    /// Show the next field: the oldest one the queue finished (a frame step while paused), with
    /// its sound. False when none was ready (the last one stays up).
    pub fn step(&mut self) -> bool {
        let field = if self.paused {
            self.runner.step_field()
        } else {
            // fast forward waits for the next field instead of spinning
            let wait = if self.fast { config::frame_period() } else { Duration::ZERO };
            match self.runner.next_field(wait) {
                Some(f) => f,
                None => return false,
            }
        };
        let t0 = Instant::now();
        if let Some(last) = self.last_step {
            self.paced_ms = t0.duration_since(last).as_secs_f64() * 1000.0;
        }
        self.last_step = Some(t0);
        self.present(field);
        true
    }

    fn present(&mut self, field: Field) {
        self.frames += 1;
        if let Some(a) = &mut self.audio
            && !self.fast
        {
            a.push(&field.audio);
        }
        self.take_writes(&field);
        if self.bup.pending.is_some_and(|f| self.frames.saturating_sub(f) >= self.autosave_frames.max(1)) {
            self.flush_save();
        }
        self.field = field;
        self.fps.tick();
    }

    /// A field's backup RAM change starts (or restarts) the file's wait.
    fn take_writes(&mut self, field: &Field) {
        if field.bup_written {
            self.bup.pending = Some(self.frames);
        }
    }

    /// Write the backup RAM's file when the game changed the RAM since its last write.
    pub fn flush_save(&mut self) {
        self.bup.pending = None;
        let Some(data) = self.runner.with(|c| c.take_backup()) else { return };
        if let Err(e) = self.write_bup(&data) {
            eprintln!("backup RAM save failed: {e:#}");
        }
    }

    fn write_bup(&mut self, data: &[u8]) -> Result<()> {
        crate::bup::write(&self.bup.path, data)?;
        self.bup.writes += 1;
        self.save_written = Some(SystemTime::now());
        println!("backup RAM written: {}", self.bup.path.display());
        Ok(())
    }

    /// Write the backup RAM's file now (F6), changed or not.
    pub fn write_save_now(&mut self) -> Result<()> {
        self.bup.pending = None;
        let data = self.runner.with(|c| {
            c.take_backup();
            c.backup()
        });
        self.write_bup(&data)
    }

    /// Audio queue reset after a state load or a fast-forward edge.
    pub fn resync(&mut self) {
        if let Some(a) = &mut self.audio {
            a.flush();
        }
        self.pacer.reset();
        self.fps.reset();
    }

    /// Apply the fast-forward switch: it runs while switched on and not paused.
    pub fn update_fast(&mut self) {
        self.fast = self.ff_on && !self.paused;
        if self.fast != self.was_fast {
            self.resync();
            self.was_fast = self.fast;
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused != paused {
            self.paused = paused;
            if !paused {
                self.pacer.reset();
                self.fps.reset();
            }
        }
        self.runner.set_running(!paused);
        self.update_fast();
    }

    /// Run with `opts` (Settings › System): the slice and the render worker change between
    /// fields (the worker coming back on goes through a save state); the region applies at the
    /// next reset.
    pub fn set_options(&mut self, opts: Options) {
        if opts == self.options {
            return;
        }
        self.options = opts;
        self.runner.with(|c| c.set_options(opts));
        self.machine_changed();
    }

    /// The frame queue on or off.
    pub fn set_queue(&mut self, on: bool) {
        self.runner.set_depth(if on { DEPTH } else { 0 });
        self.runner.set_running(!self.paused);
    }

    /// The two controllers (their types, and which are plugged in) for the fields that start
    /// from now on.
    pub fn set_controllers(&mut self, c: Controllers) {
        self.runner.set_controllers(c);
    }

    /// The machine changed under the queue (a state, a reset, an option change): the fields
    /// queued from before are dropped and the picture is the machine's.
    fn machine_changed(&mut self) {
        // what the dropped fields wrote to the backup RAM is in the machine still, and owed to
        // its file
        for f in self.runner.clear() {
            self.take_writes(&f);
        }
        self.field = self.runner.with(|c| shown_field(c));
        self.resync();
    }

    /// Power-cycle (the backup RAM stays, and is written first).
    pub fn reset(&mut self) {
        self.flush_save();
        if let Err(e) = self.runner.with(|c| c.reset()) {
            eprintln!("reset: {e:#}");
        }
        self.machine_changed();
    }

    pub fn show_toast(&mut self, text: impl Into<String>) {
        let text = text.into();
        println!("{text}");
        self.toast = Some((text, Instant::now(), TOAST_TIME));
    }

    /// A toast that stays up for [`NOTICE_TIME`].
    pub fn show_notice(&mut self, text: impl Into<String>) {
        let text = text.into();
        eprintln!("{text}");
        self.toast = Some((text, Instant::now(), NOTICE_TIME));
    }

    /// The toast still showing at `now`.
    pub fn toast_at(&mut self, now: Instant) -> Option<&str> {
        if let Some((_, t, d)) = &self.toast
            && now.duration_since(*t) >= *d
        {
            self.toast = None;
        }
        self.toast.as_ref().map(|(s, _, _)| s.as_str())
    }

    /// Save the machine into `slot` (the machine as the queue has it: up to two fields past the
    /// picture on screen; the slot's thumbnail is its own frame).
    pub fn save_slot(&mut self, slot: u8) -> Result<()> {
        let rom = self.rom.clone();
        let meta = self.runner.with(|c| {
            let play = frames_to_secs(c.frame_count(), config::fps());
            PEACH_SLOTS.save(&Machine::saving(c), &rom, slot, play)
        })?;
        self.slots.set(meta);
        Ok(())
    }

    /// `--slot N`: load `slot` into the freshly booted machine. A failed load leaves the boot
    /// untouched (the core swaps in the decoded state only on success), so play goes on from it.
    pub fn load_start_slot(&mut self, slot: u8) -> bool {
        match self.load_slot(slot) {
            Ok(()) => {
                println!("loaded slot {slot}");
                true
            }
            Err(e) => {
                eprintln!("error: slot {slot}: {e}; starting from a fresh boot");
                // Not blocking: the game boots fresh and says why in the status line.
                let why = match &e {
                    slots::SlotError::Missing => format!("Slot {slot} is empty"),
                    _ if old_version(&e.to_string()) => format!("Slot {slot} is from another version of Peach; started fresh"),
                    _ => format!("Couldn't load slot {slot}; started fresh"),
                };
                self.show_toast(why);
                false
            }
        }
    }

    pub fn load_slot(&mut self, slot: u8) -> Result<(), slots::SlotError> {
        let rom = self.rom.clone();
        let meta = self.runner.with(|c| PEACH_SLOTS.load(&mut Machine::new(c), &rom, slot))?;
        self.slots.set(meta);
        self.machine_changed();
        Ok(())
    }

    /// Keep the place on quitting (`RESUME_SLOT`, never one of the eight).
    pub fn save_resume(&mut self) -> Result<()> {
        let rom = self.rom.clone();
        self.runner.with(|c| {
            let play = frames_to_secs(c.frame_count(), config::fps());
            PEACH_SLOTS.save(&Machine::saving(c), &rom, crate::glue::RESUME_SLOT, play)
        })?;
        Ok(())
    }

    /// The picture of a loadable resume state, if there is one (0RGB).
    pub fn resume_picture(&self) -> Option<Vec<u32>> {
        match PEACH_SLOTS.read_meta(&self.rom, crate::glue::RESUME_SLOT) {
            Ok(m) if m.broken.is_none() => Some(crate::pixels::bgr555_frame_0rgb(&m.frame_full)),
            Ok(m) => {
                let why = m.broken.unwrap_or_default();
                eprintln!("resume: {why}");
                None
            }
            Err(_) => None,
        }
    }

    /// Go back to where the last session quit.
    pub fn load_resume(&mut self) -> Result<(), slots::SlotError> {
        let rom = self.rom.clone();
        self.runner.with(|c| PEACH_SLOTS.load(&mut Machine::new(c), &rom, crate::glue::RESUME_SLOT))?;
        self.machine_changed();
        Ok(())
    }

    /// At the start of a game: resume straight away, or ask, when there is a place to resume.
    pub fn offer_resume(&mut self, mode: ResumeMode) {
        if mode == ResumeMode::Off {
            return;
        }
        let Some(picture) = self.resume_picture() else {
            // A resume point this build cannot load (another state format, or damaged): the
            // game starts fresh and says so, without asking or stopping.
            if let Ok(m) = PEACH_SLOTS.read_meta(&self.rom, crate::glue::RESUME_SLOT)
                && let Some(why) = m.broken
            {
                self.show_toast(if old_version(&why) {
                    "Couldn't resume: the save state is from another version of Peach"
                } else {
                    "Couldn't resume: the save state is damaged"
                });
            }
            return;
        };
        if mode == ResumeMode::Always {
            self.answer_resume(true);
        } else {
            self.set_paused(true);
            self.resume_prompt = Some(picture);
        }
    }

    /// The answer: resume (true) or start over; play starts either way.
    pub fn answer_resume(&mut self, resume: bool) {
        self.resume_prompt = None;
        if resume {
            match self.load_resume() {
                Ok(()) => self.show_toast("Resumed where you left off"),
                Err(e) => {
                    eprintln!("resume: {e}");
                    self.show_toast(if old_version(&e.to_string()) {
                        "Couldn't resume: the save state is from another version of Peach"
                    } else {
                        "Couldn't resume"
                    });
                }
            }
        }
        self.set_paused(false);
    }

    pub fn title(&self) -> String {
        debug_ui::format_title(&TitleInfo { game: &self.game, fps: self.fps.fps, paused: self.paused, fast_forward: self.fast, reference_engine: self.reference_engine })
    }
}

/// The console's current picture as a field (a new session, a state just loaded).
fn shown_field(c: &Console) -> Field {
    let (f, w, h) = c.frame();
    Field { frame: f.to_vec(), w, h, audio: Vec::new(), frames: c.frame_count(), bup_written: false }
}

/// Run-time options: the command line plus what the settings file resolved to.
#[derive(Clone, Debug)]
pub struct RunOptions {
    pub fullspeed: bool,
    pub exit_after: Option<u64>,
    /// Fixed picture scale (`--window-scale N` or Settings › Picture size); None = largest that fits.
    pub scale: Option<u32>,
    /// `--window-scale N` was given: the window opens at exactly the picture's size (plus the chrome).
    pub exact_window: bool,
    /// `--fullscreen`: borderless at the display size for this run (the window size isn't saved).
    pub fullscreen: bool,
    /// `--exit-on-quit`: Quit to library ends the program instead of opening the library.
    pub exit_on_quit: bool,
}

pub struct App {
    pub screen: Screen,
    pub session: Option<Session>,
    pub keymap: KeyMap,
    pub padmap: PadMap,
    pub hotkeys: HotkeyMap,
    pub opts: RunOptions,
    pub canvas: Canvas,
    pub quit: bool,
    /// Per port, the gamepads' sticks after this pass's poll (`Gamepads::axes`) and their button
    /// mask (`PadPoll::mask`), and the ports that have a pad with their right triggers
    /// (`input::PadWatch`), for the controllers.
    pub pad_axes: [[i16; 4]; PORTS],
    pub pad_masks: [u16; PORTS],
    pub pad_watch: PadReport,
    /// Current slot (1..=8): what in-game F5/F7 act on; the last slot used in any menu.
    pub slot_cursor: u8,
    pub library: Library,
    library_screen: LibraryScreen,
    pub game_screen: GameScreen,
    /// The window title names the game; in the library it is set once.
    title_is_library: bool,
    pub settings: Settings,
    settings_path: Option<PathBuf>,
    settings_screen: SettingsScreen,
    audio_devices: Vec<String>,
    /// Settings changed: re-apply to the video/audio/session on the next loop iteration.
    pub settings_dirty: bool,
    /// Fast-forward speed limit as a multiple of real time (None = as fast as the host allows).
    pub ff_limit: Option<u32>,
    /// The save-states screen while it is open, and (without a session) the game it shows.
    states: Option<StatesScreen>,
    states_rom: Option<(PathBuf, String, SlotSet)>,
    /// Frame step requested while paused (N).
    step: bool,
    pad_pause: crate::input::PadPause,
    /// Full screen on/off was asked for (F11, the head's button); `main` reopens the window.
    pub fullscreen_request: bool,
    /// The picture the window shows (the field, or the resume point's picture).
    pic: Vec<u32>,
    /// The backup RAM's file (`<data dir>/peach/internal.bup`).
    bup_path: PathBuf,
}

/// The folder name under the user's config, data and cache dirs.
pub const APP_DIR: &str = "peach";

impl App {
    pub fn new(cli: &Cli) -> Result<Self> {
        let settings_path = Settings::default_path();
        let settings = settings_path.as_deref().map(Settings::load).unwrap_or_default();
        Self::with_settings(cli, settings, settings_path)
    }

    /// An app over `settings` (`settings_path` None: nothing is written, for tests).
    pub fn with_settings(cli: &Cli, mut settings: Settings, settings_path: Option<PathBuf>) -> Result<Self> {
        settings.apply_cli(cli);
        let scale = match (cli.window_scale, settings.picture) {
            (Some(n), _) => Some(n),
            (None, PictureSize::Fixed(n)) => Some(n),
            (None, PictureSize::Largest) => None,
        };
        let opts = RunOptions {
            fullspeed: cli.fullspeed,
            exit_after: cli.exit_after,
            scale,
            exact_window: cli.window_scale.is_some(),
            fullscreen: cli.fullscreen,
            exit_on_quit: cli.exit_on_quit,
        };
        let keymap = settings.to_keymap();
        let padmap = settings.to_padmap();
        let hotkeys = settings.to_hotkeys();
        let ff_limit = settings.ff_limit.factor();
        let folders = Self::library_folders(&settings, cli.rom.as_deref());
        let cache = if settings_path.is_some() { Self::cache_dir() } else { None };
        let library = Library::new(folders, cache, std::sync::Arc::new(crate::glue::SaturnPlatform::default()));
        // tests (no settings file) keep their backup RAM in a folder of their own
        let bup_path = match (&settings_path, Self::bup_path()) {
            (Some(_), Some(p)) => p,
            _ => std::env::temp_dir().join(format!("peach-bup-{}", std::process::id())).join(crate::bup::FILE_NAME),
        };
        let mut app = App {
            screen: Screen::Library,
            session: None,
            keymap,
            padmap,
            hotkeys,
            opts,
            canvas: Canvas::new(ui::tokens::layout::DESIGN_W, ui::tokens::layout::DESIGN_H, Fonts::new()),
            quit: false,
            pad_axes: [[0; 4]; PORTS],
            pad_masks: [0; PORTS],
            pad_watch: PadReport::keyboard(),
            slot_cursor: 1,
            library,
            library_screen: LibraryScreen::new(),
            game_screen: GameScreen::new(),
            title_is_library: false,
            settings,
            settings_path,
            settings_screen: SettingsScreen::new(),
            audio_devices: AudioOut::list_devices(),
            settings_dirty: false,
            ff_limit,
            states: None,
            states_rom: None,
            step: false,
            pad_pause: crate::input::PadPause::default(),
            fullscreen_request: false,
            pic: Vec::new(),
            bup_path,
        };
        app.library_screen.set_tab(app.settings.library_tab);
        if let Some(rom) = &cli.rom {
            app.start_game(rom, cli.offers_resume())?;
            app.library_screen.select(rom);
            if let Some(n) = cli.slot {
                app.slot_cursor = n;
                if let Some(s) = app.session.as_mut() {
                    s.load_start_slot(n);
                }
            }
        }
        Ok(app)
    }

    /// `<cache dir>/peach`: the library index, title captures, covers and the window icon.
    pub fn cache_dir() -> Option<PathBuf> {
        dirs::cache_dir().map(|d| d.join(APP_DIR))
    }

    /// `<data dir>/peach/internal.bup`: the backup RAM, one for every game.
    pub fn bup_path() -> Option<PathBuf> {
        dirs::data_dir().map(|d| d.join(APP_DIR).join(crate::bup::FILE_NAME))
    }

    /// `<pictures>/Peach` (else `<cache>/peach/screenshots`): F12's screenshots.
    pub fn screenshots_dir() -> PathBuf {
        dirs::picture_dir()
            .map(|d| d.join(config::APP_NAME))
            .or_else(|| Self::cache_dir().map(|d| d.join("screenshots")))
            .unwrap_or_else(|| PathBuf::from("screenshots"))
    }

    /// Settings folders, then the command-line disc's folder, else `./Games` when it exists.
    fn library_folders(settings: &Settings, rom: Option<&Path>) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = settings.library_folders.clone();
        if let Some(parent) = rom.and_then(|r| r.parent()) {
            let p = if parent.as_os_str().is_empty() { PathBuf::from(".") } else { parent.to_path_buf() };
            if !folders.contains(&p) {
                folders.push(p);
            }
        }
        if folders.is_empty() {
            let games = PathBuf::from("Games");
            if games.is_dir() {
                folders.push(games);
            }
        }
        folders
    }

    fn update_library(&mut self, input: &UiInput) -> Result<()> {
        self.library.poll();
        match self.library_screen.update(input, &self.library) {
            LibraryOutcome::None => {}
            LibraryOutcome::Quit => self.quit = true,
            LibraryOutcome::Play(p) => {
                if let Err(e) = self.start_game(&p, true) {
                    eprintln!("cannot start {}: {e:#}", p.display());
                }
            }
            LibraryOutcome::ResumeLatest(p) => match self.start_game(&p, false) {
                Ok(()) => {
                    let latest = self.session.as_ref().and_then(|s| s.slots.latest().map(|m| m.slot));
                    if let (Some(n), Some(s)) = (latest, self.session.as_mut()) {
                        self.slot_cursor = n;
                        match s.load_slot(n) {
                            Ok(()) => println!("resumed slot {n}"),
                            Err(e) => eprintln!("state load failed: {e}"),
                        }
                    }
                }
                Err(e) => eprintln!("cannot start {}: {e:#}", p.display()),
            },
            LibraryOutcome::OpenStates(p) => self.open_states(Back::Library, Some(&p)),
            LibraryOutcome::TabChanged(t) => {
                self.settings.library_tab = t;
                self.save_settings();
            }
            LibraryOutcome::OpenFolder(p) => Self::open_folder(&p),
            LibraryOutcome::OpenSettings => {
                self.open_settings(Back::Library);
                // folders are added on the System spread
                self.settings_screen.show_spread(1);
            }
        }
        Ok(())
    }

    /// Show a folder in the desktop's file manager (explorer / open / xdg-open).
    fn open_folder(p: &Path) {
        if !p.is_dir() {
            eprintln!("open folder: {} does not exist", p.display());
            return;
        }
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if let Err(e) = std::process::Command::new(program).arg(p).spawn() {
            eprintln!("open folder: {e}");
        }
    }

    /// Boot `rom` and switch to the game window. `offer_resume`: a plain start (not one that
    /// loads a slot straight away) picks up where the last session quit, per Settings › Resume.
    pub fn start_game(&mut self, rom: &Path, offer_resume: bool) -> Result<()> {
        let depth = if self.settings.frame_queue { DEPTH } else { 0 };
        let opts = self.settings.options();
        let (audio, device, volume) = (self.settings.audio, self.settings.audio_device.as_deref(), self.settings.volume);
        let mut s = Session::with_options(rom, self.bup_path.clone(), audio, device, volume, depth, opts)?;
        s.autosave_frames = self.settings.autosave_frames;
        self.game_screen = GameScreen::new();
        if offer_resume {
            s.offer_resume(self.settings.resume);
            if s.resume_prompt.is_some() {
                self.game_screen.mode = Mode::Resume;
            }
        }
        s.set_paused(s.resume_prompt.is_some());
        self.title_is_library = false;
        self.slot_cursor = s.slots.latest().map(|m| m.slot).unwrap_or(1);
        self.session = Some(s);
        self.screen = Screen::Game;
        Ok(())
    }

    /// Flush saves and drop the session (Quit to library); back to the library.
    pub fn end_game(&mut self) {
        if let Some(mut s) = self.session.take() {
            self.finish_session(&mut s);
            self.library_screen.select(&s.rom);
            self.library_screen.refresh_slots();
        }
        self.title_is_library = false;
        self.screen = Screen::Library;
    }

    /// A session ends (Quit, or the window closing): keep the place for Resume, write the
    /// backup RAM, count the play time.
    fn finish_session(&mut self, s: &mut Session) {
        s.set_paused(true);
        // a session still at the question has not played: keep the place it would resume
        if self.settings.resume != ResumeMode::Off
            && s.frames > 0
            && s.resume_prompt.is_none()
            && let Err(e) = s.save_resume()
        {
            eprintln!("resume state: {e:#}");
        }
        s.flush_save();
        self.library.record_played(&s.rom, frames_to_secs(s.frames, config::fps()));
    }

    /// Initial window size: `--window-scale N` means a 320x240 picture at N plus the head and the
    /// foot, else the remembered size, else the 1280x800 design size.
    pub fn initial_window_size(&self) -> (usize, usize) {
        use crate::screens::game::{FOOT_H, HEAD_H};
        match (self.opts.exact_window, self.opts.scale, self.settings.window) {
            (true, Some(s), _) => {
                let (w, h) = (320, 240);
                ((w * s).max(640) as usize, (h * s + (HEAD_H + FOOT_H) as u32) as usize)
            }
            (_, _, Some((w, h))) if w >= 480 && h >= 400 => (w as usize, h as usize),
            _ => (ui::tokens::layout::DESIGN_W as usize, ui::tokens::layout::DESIGN_H as usize),
        }
    }

    /// Push the current settings into the audio and the session; persist them.
    pub fn apply_settings(&mut self) {
        self.settings_dirty = false;
        self.opts.scale = match self.settings.picture {
            PictureSize::Fixed(n) => Some(n),
            PictureSize::Largest => None,
        };
        self.ff_limit = self.settings.ff_limit.factor();
        if let Some(s) = self.session.as_mut() {
            s.autosave_frames = self.settings.autosave_frames;
            s.set_queue(self.settings.frame_queue);
            // the worker and the slice change now; the region at the next reset
            s.set_options(self.settings.options());
            let gain = crate::audio::volume_gain(self.settings.volume);
            match self.settings.audio {
                AudioMode::Off => {
                    s.audio = None;
                }
                mode => {
                    let want_device = self.settings.audio_device.clone();
                    let reopen = s.audio.is_none()
                        || s.audio.as_ref().map(|a| a.device_name() != want_device.as_deref().unwrap_or("")).unwrap_or(false)
                            && want_device.is_some();
                    if reopen {
                        match AudioOut::open_on(
                            config::AUDIO_RATE as f64,
                            mode == AudioMode::Muted,
                            want_device.as_deref(),
                            config::AUDIO_BUFFERING,
                        ) {
                            Ok(a) => s.audio = Some(a),
                            Err(e) => eprintln!("warning: audio unavailable ({e:#})"),
                        }
                        s.resync();
                    }
                    if let Some(a) = s.audio.as_mut() {
                        a.set_muted(mode == AudioMode::Muted);
                        a.set_gain(gain);
                    }
                }
            }
        }
        self.keymap = self.settings.to_keymap();
        self.padmap = self.settings.to_padmap();
        self.hotkeys = self.settings.to_hotkeys();
        let rom = self.session.as_ref().map(|s| s.rom.clone());
        let folders = Self::library_folders(&self.settings, rom.as_deref());
        if folders != self.library.folders() {
            self.library = Library::new(folders, Self::cache_dir(), std::sync::Arc::new(crate::glue::SaturnPlatform::default()));
            self.library_screen = LibraryScreen::new();
        }
        self.save_settings();
    }

    fn save_settings(&self) {
        if let Some(p) = &self.settings_path
            && let Err(e) = self.settings.save(p)
        {
            eprintln!("warning: settings not saved: {e:#}");
        }
    }

    /// Open the settings manual from the game or the library.
    pub fn open_settings(&mut self, back: Back) {
        if let Some(s) = self.session.as_mut() {
            s.set_paused(true);
        }
        self.settings_screen.reset();
        let dir = self.session.as_ref().and_then(|s| s.rom.parent().map(|p| p.to_path_buf()));
        self.settings_screen.set_game_dir(dir);
        self.screen = Screen::Settings { back };
    }

    fn update_settings(&mut self, input: &UiInput, back: Back) {
        let outcome = {
            let mut ctx = SettingsCtx {
                settings: &mut self.settings,
                keymap: &mut self.keymap,
                padmap: &mut self.padmap,
                hotkeys: &mut self.hotkeys,
                audio_devices: &self.audio_devices,
                bup_path: &self.bup_path,
                rebinding: false,
            };
            self.settings_screen.update(input, &mut ctx)
        };
        match outcome {
            SettingsOutcome::None => {}
            SettingsOutcome::Changed => {
                self.settings.from_keymap(&self.keymap);
                self.settings.from_padmap(&self.padmap);
                self.settings.from_hotkeys(&self.hotkeys);
                self.settings_dirty = true;
            }
            SettingsOutcome::Back => {
                self.settings_screen.reset();
                self.go_back(back);
            }
            SettingsOutcome::OpenFolder(p) => Self::open_folder(&p),
        }
    }

    /// One iteration: react to input, advance the emulator if it is running.
    pub fn update(&mut self, input: &UiInput, video: &Video) -> Result<()> {
        self.step = false;
        // full screen works on every screen but Settings (where keys may be being rebound);
        // the game window handles its own
        if matches!(self.screen, Screen::Library | Screen::SaveStates { .. }) && self.hotkeys.pressed(input).contains(&Hotkey::FullScreen) {
            self.fullscreen_request = true;
        }
        match self.screen {
            Screen::Game => self.update_game(input, video.is_fullscreen())?,
            Screen::Library => self.update_library(input)?,
            Screen::SaveStates { back } => self.update_states(input, back)?,
            Screen::Settings { back } => self.update_settings(input, back),
        }
        Ok(())
    }

    /// Open the save-states screen for the running game (or for `rom` from the library).
    pub fn open_states(&mut self, back: Back, rom: Option<&Path>) {
        if let Some(s) = self.session.as_mut() {
            s.set_paused(true);
            self.states_rom = None;
        } else if let Some(rom) = rom {
            self.states_rom = Some((rom.to_path_buf(), game_title(rom), PEACH_SLOTS.scan(rom)));
        } else {
            return;
        }
        self.states = Some(StatesScreen::new(self.slot_cursor));
        self.screen = Screen::SaveStates { back };
    }

    fn update_states(&mut self, input: &UiInput, back: Back) -> Result<()> {
        let Some(mut screen) = self.states.take() else {
            self.go_back(back);
            return Ok(());
        };
        let outcome = {
            let (slots, game, running) = match (&self.session, &self.states_rom) {
                (Some(s), _) => (&s.slots, s.game.as_str(), true),
                (None, Some((_, name, slots))) => (slots, name.as_str(), false),
                (None, None) => {
                    self.go_back(back);
                    return Ok(());
                }
            };
            let ctx = StatesCtx { slots, game, running };
            let mut o = screen.update(input, &ctx);
            if o == StatesOutcome::None && !screen.dialog_open() && input.pressed(minifb::Key::Escape) {
                o = StatesOutcome::Back;
            }
            o
        };
        self.slot_cursor = screen.selected().clamp(1, 8);
        let mut keep = true;
        match outcome {
            StatesOutcome::None => {}
            StatesOutcome::Back => {
                keep = false;
                self.go_back(back);
            }
            StatesOutcome::Load(n) => {
                self.slot_cursor = n;
                if self.session.is_none()
                    && let Some((rom, _, _)) = self.states_rom.take()
                {
                    self.start_game(&rom, false)?;
                }
                if let Some(s) = self.session.as_mut() {
                    match s.load_slot(n) {
                        Ok(()) => {
                            println!("state loaded from slot {n}");
                            s.set_paused(false);
                            self.game_screen.play();
                            keep = false;
                            self.screen = Screen::Game;
                        }
                        Err(e) => eprintln!("state load failed: {e}"),
                    }
                }
            }
            StatesOutcome::SaveOver(n) => {
                self.slot_cursor = n;
                if let Some(s) = self.session.as_mut() {
                    match s.save_slot(n) {
                        Ok(()) => println!("state saved to slot {n}"),
                        Err(e) => eprintln!("state save failed: {e:#}"),
                    }
                }
            }
            StatesOutcome::Delete(n) => {
                let rom = self.session.as_ref().map(|s| s.rom.clone()).or_else(|| self.states_rom.as_ref().map(|(r, _, _)| r.clone()));
                if let Some(rom) = rom {
                    match slots::delete(&rom, n) {
                        Ok(()) => {
                            println!("deleted slot {n}");
                            if let Some(s) = self.session.as_mut() {
                                s.slots.clear(n);
                            }
                            if let Some((_, _, set)) = self.states_rom.as_mut() {
                                set.clear(n);
                            }
                        }
                        Err(e) => eprintln!("{e:#}"),
                    }
                }
            }
        }
        self.states = if keep { Some(screen) } else { None };
        Ok(())
    }

    /// Back to where a screen was opened from: the game (paused if its pause panel is up) or
    /// the library.
    fn go_back(&mut self, back: Back) {
        self.screen = match back {
            Back::Game if self.session.is_some() => {
                let playing = self.game_screen.mode == Mode::Playing;
                if let Some(s) = self.session.as_mut() {
                    s.set_paused(!playing);
                }
                Screen::Game
            }
            _ => Screen::Library,
        };
    }

    /// Quit to library (or out of the program with `--exit-on-quit`).
    fn quit_to_library(&mut self) {
        self.end_game();
        if self.opts.exit_on_quit {
            self.quit = true;
        }
    }

    /// What the game window shows, into `self.pic`: the resume point's picture while the
    /// question is up, else the field on screen. Returns its size.
    fn compose(&mut self) -> (usize, usize) {
        let Some(s) = self.session.as_ref() else { return (0, 0) };
        self.pic.clear();
        if let Some(p) = &s.resume_prompt {
            self.pic.extend_from_slice(p);
            return (config::SCREEN_W, config::SCREEN_H);
        }
        self.pic.extend_from_slice(&s.field.frame);
        (s.field.w, s.field.h)
    }

    /// The game window's view of the session (`compose` has filled `self.pic`).
    #[allow(clippy::too_many_arguments)]
    fn view<'a>(
        pic: &'a [u32],
        (pic_w, pic_h): (usize, usize),
        s: &'a Session,
        toast: Option<&'a str>,
        slot: u8,
        settings: &Settings,
        opts: &RunOptions,
        fullscreen: bool,
    ) -> View<'a> {
        View {
            pic,
            pic_w,
            pic_h,
            game: &s.game,
            fps: s.fps.fps,
            queue: s.runner.depth() > 0,
            slots: &s.slots,
            slot,
            fast: s.fast,
            ff_label: settings.ff_limit.label(),
            fit: settings.screen,
            fixed_scale: opts.scale,
            save_written: s.save_written,
            toast,
            fullscreen,
        }
    }

    /// The game window's frame: `fullscreen` for the head's button.
    fn update_game(&mut self, input: &UiInput, fullscreen: bool) -> Result<()> {
        let mut hotkeys: Vec<Hotkey> = self.hotkeys.pressed(input);
        let now = Instant::now();
        // the controller route to the pause panel: Guide, or Z+START held 1 s
        if self.pad_pause.update(&input.pad_buttons, input.game_mask, now) && !hotkeys.contains(&Hotkey::Pause) {
            hotkeys.push(Hotkey::Pause);
        }
        let ff_pressed = input.pressed(self.hotkeys.fast_forward);
        let slot = self.slot_cursor;
        if self.session.is_none() {
            return Ok(());
        }
        let mode = self.game_screen.mode.clone();
        let size = self.compose();

        // --- what the panels and the head's buttons ask for ---------------------------------
        let outcome = {
            let s = self.session.as_mut().expect("session");
            let toast = s.toast_at(now).map(str::to_string);
            let s = self.session.as_ref().expect("session");
            let view = Self::view(&self.pic, size, s, toast.as_deref(), slot, &self.settings, &self.opts, fullscreen);
            self.game_screen.update(input, &view)
        };
        let mut outcomes = vec![outcome];

        // --- hotkeys --------------------------------------------------------------------------
        match mode {
            Mode::Playing | Mode::Paused => {
                let paused = mode == Mode::Paused;
                for hk in &hotkeys {
                    outcomes.push(match hk {
                        Hotkey::Pause if paused => Outcome::Resume,
                        Hotkey::Pause => Outcome::Pause,
                        Hotkey::SaveState => Outcome::SaveState,
                        Hotkey::LoadState | Hotkey::SaveStates if paused => Outcome::LoadStates,
                        Hotkey::FullScreen => Outcome::FullScreen,
                        Hotkey::FrameStep if paused => {
                            self.step = true;
                            Outcome::None
                        }
                        _ => Outcome::None,
                    });
                }
                if ff_pressed {
                    outcomes.push(Outcome::ToggleFast);
                }
            }
            Mode::Resume => {}
        }
        for o in outcomes {
            if self.handle_outcome(o, now) {
                return Ok(());
            }
        }

        // --- the hotkeys that act on the running game -------------------------------------------
        let mut states = false;
        let shots = Self::screenshots_dir();
        let Some(s) = self.session.as_mut() else { return Ok(()) };
        if self.game_screen.mode == Mode::Playing {
            for hk in &hotkeys {
                match hk {
                    Hotkey::DumpIo => s.runner.with(debug_ui::dump_io),
                    Hotkey::Screenshot => match s.runner.with(|c| debug_ui::screenshot(c, &shots)) {
                        Ok(p) => {
                            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            s.show_toast(format!("Screenshot {name}"));
                        }
                        Err(e) => eprintln!("screenshot failed: {e:#}"),
                    },
                    Hotkey::SaveNow => match s.write_save_now() {
                        Ok(()) => s.show_toast("Backup RAM written"),
                        Err(e) => {
                            eprintln!("backup RAM save failed: {e:#}");
                            s.show_toast("Backup RAM not written");
                        }
                    },
                    Hotkey::LoadState => match s.load_slot(slot) {
                        Ok(()) => s.show_toast(format!("Loaded slot {slot}")),
                        Err(e) => {
                            eprintln!("state load failed: {e}");
                            s.show_toast(format!("Slot {slot}: {e}"));
                        }
                    },
                    Hotkey::Reset => {
                        s.reset();
                        s.show_toast("Reset");
                    }
                    Hotkey::SaveStates => states = true,
                    _ => {}
                }
            }
        }
        if states {
            self.open_states(Back::Game, None);
            return Ok(());
        }
        let Some(s) = self.session.as_mut() else { return Ok(()) };
        let playing = self.game_screen.mode == Mode::Playing;
        s.set_paused(!playing);
        let keys = self.keymap.mask(|k| input.down.contains(&k));
        let half = input.is_down(minifb::Key::LeftShift);
        let held = crate::input::controllers(self.settings.pad_types, keys, half, self.pad_masks, self.pad_axes, &self.pad_watch);
        // paused, nothing is held, but nothing is unplugged either
        s.set_controllers(if playing { held } else { held.released() });
        if (!s.paused || self.step) && s.step() && self.opts.exit_after.is_some_and(|n| s.frames >= n) {
            self.quit = true;
        }
        Ok(())
    }

    /// Act on what the game window asked for. True when the screen changed (stop this frame).
    fn handle_outcome(&mut self, o: Outcome, now: Instant) -> bool {
        let slot = self.slot_cursor;
        let Some(s) = self.session.as_mut() else { return true };
        match o {
            Outcome::None => {}
            Outcome::Pause => {
                s.set_paused(true);
                self.game_screen.pause();
            }
            Outcome::Resume => {
                s.set_paused(false);
                self.game_screen.play();
            }
            Outcome::SaveState => match s.save_slot(slot) {
                Ok(()) => s.show_toast(format!("Saved to slot {slot}")),
                Err(e) => {
                    eprintln!("state save failed: {e:#}");
                    s.show_toast(format!("Save failed: {e}"));
                }
            },
            Outcome::LoadStates => {
                self.open_states(Back::Game, None);
                return true;
            }
            Outcome::LoadSlot(n) => {
                self.slot_cursor = n;
                match s.load_slot(n) {
                    Ok(()) => {
                        s.show_toast(format!("Loaded slot {n}"));
                        s.set_paused(false);
                        self.game_screen.play();
                    }
                    Err(e) => s.show_toast(format!("Slot {n}: {e}")),
                }
            }
            Outcome::SelectSlot(n) => self.slot_cursor = n.clamp(1, 8),
            Outcome::ToggleFast => {
                s.ff_on = !s.ff_on;
                s.update_fast();
                let label = self.settings.ff_limit.label();
                s.show_toast(if s.ff_on { format!("Fast forward {label} on") } else { "Fast forward off".to_string() });
            }
            Outcome::Controls => {
                self.open_settings(Back::Game);
                self.settings_screen.show_spread(0);
                return true;
            }
            Outcome::SetFit(f) => {
                if self.settings.screen != f {
                    self.settings.screen = f;
                    self.save_settings();
                }
            }
            Outcome::SetQueue(on) => {
                if self.settings.frame_queue != on {
                    self.settings.frame_queue = on;
                    s.set_queue(on);
                    s.show_toast(if on { "Frame queue on: 2 fields ahead" } else { "Frame queue off" });
                    self.save_settings();
                }
            }
            Outcome::QuitToLibrary => {
                self.quit_to_library();
                return true;
            }
            Outcome::FullScreen => self.fullscreen_request = true,
            Outcome::AnswerResume(yes) => {
                s.answer_resume(yes);
                self.game_screen.play();
            }
        }
        let _ = now;
        false
    }

    /// Draw the game window into the canvas (also used by the render tests).
    pub fn render_game(&mut self, w: u32, h: u32, fullscreen: bool) {
        self.canvas.resize(w, h);
        if self.session.is_none() {
            return;
        }
        let size = self.compose();
        let toast = self.session.as_mut().expect("session").toast_at(Instant::now()).map(str::to_string);
        let s = self.session.as_ref().expect("session");
        let view = Self::view(&self.pic, size, s, toast.as_deref(), self.slot_cursor, &self.settings, &self.opts, fullscreen);
        self.game_screen.render(&mut self.canvas, &view);
    }

    /// Draw the current screen and present it.
    pub fn render(&mut self, video: &mut Video) -> Result<()> {
        let (w, h) = video.size();
        match self.screen {
            Screen::Game => {
                let Some(s) = self.session.as_mut() else { return Ok(()) };
                if !s.fast || s.last_present.elapsed() >= FAST_FORWARD_PRESENT {
                    self.render_game(w as u32, h as u32, video.is_fullscreen());
                    video.present_canvas(&self.canvas)?;
                    if let Some(s) = self.session.as_mut() {
                        s.last_present = Instant::now();
                    }
                } else {
                    video.poll();
                }
                if let Some(s) = self.session.as_mut()
                    && s.last_title.elapsed() >= TITLE_REFRESH
                {
                    video.set_title(&s.title());
                    s.last_title = Instant::now();
                }
            }
            Screen::SaveStates { .. } => {
                self.canvas.resize(w as u32, h as u32);
                let (slots, game, running) = match (&self.session, &self.states_rom) {
                    (Some(s), _) => (&s.slots, s.game.as_str(), true),
                    (None, Some((_, name, slots))) => (slots, name.as_str(), false),
                    (None, None) => return Ok(()),
                };
                let ctx = StatesCtx { slots, game, running };
                if let Some(screen) = self.states.as_mut() {
                    screen.render(&mut self.canvas, &ctx);
                }
                video.present_canvas(&self.canvas)?;
            }
            Screen::Settings { .. } => {
                self.canvas.resize(w as u32, h as u32);
                let ctx = SettingsCtx {
                    settings: &mut self.settings,
                    keymap: &mut self.keymap,
                    padmap: &mut self.padmap,
                    hotkeys: &mut self.hotkeys,
                    audio_devices: &self.audio_devices,
                    bup_path: &self.bup_path,
                    rebinding: false,
                };
                self.settings_screen.render(&mut self.canvas, &ctx);
                video.present_canvas(&self.canvas)?;
            }
            Screen::Library => {
                self.canvas.resize(w as u32, h as u32);
                self.library.poll();
                self.library_screen.render(&mut self.canvas, &self.library);
                video.present_canvas(&self.canvas)?;
                if !self.title_is_library {
                    video.set_title(config::APP_NAME);
                    self.title_is_library = true;
                }
            }
        }
        Ok(())
    }

    /// Sleep until the next refresh is due.
    pub fn pace(&mut self) {
        match (self.screen, self.session.as_mut()) {
            (Screen::Game, Some(s)) if !s.paused => {
                if self.opts.fullspeed {
                    return;
                }
                let base_period = config::frame_period();
                if s.fast {
                    if let Some(n) = self.ff_limit.filter(|n| *n > 1) {
                        s.pacer.wait(base_period / n);
                    }
                    return;
                }
                let period = match (&s.audio, self.settings.pacing) {
                    (Some(a), crate::settings::Pacing::AudioClocked) => {
                        paced_period(base_period, a.fill(), a.target_fill(), AUDIO_PACE_MAX_ADJUST)
                    }
                    _ => base_period,
                };
                s.pacer.wait(period);
            }
            (_, s) => {
                if let Some(s) = s {
                    s.pacer.reset();
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    }

    /// Final save flush, remembered window size and the exit statistics line.
    pub fn shutdown(&mut self, window: (usize, usize)) {
        if !self.opts.exact_window && !self.opts.fullscreen {
            self.settings.window = Some((window.0 as u32, window.1 as u32));
            self.save_settings();
        }
        if let Some(mut s) = self.session.take() {
            self.finish_session(&mut s);
            let audio_stats = match &s.audio {
                Some(a) => format!("audio underruns {}, dropped frames {}", a.underruns(), a.dropped()),
                None => "no audio".to_string(),
            };
            let wall = s.started.elapsed().as_secs_f64();
            println!(
                "exit after {} fields in {wall:.2}s (avg {:.2} fps); frame queue {} (late refreshes {}); late frames {}; sleep margin {:?}; {audio_stats}",
                s.frames,
                s.frames as f64 / wall.max(1e-9),
                s.runner.depth(),
                s.runner.late,
                s.pacer.late_frames,
                s.pacer.margin()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glue::tests::{disc_in, temp_dir, write_backup};
    use crate::input::{PadIn, PadType};

    /// A session on `rom` with its backup RAM in `<rom's folder>/data/internal.bup`.
    fn session(rom: &Path, depth: usize) -> Session {
        Session::new(rom, bup_of(rom), AudioMode::Off, None, 10, depth).unwrap()
    }

    fn bup_of(rom: &Path) -> PathBuf {
        rom.with_file_name("data").join(crate::bup::FILE_NAME)
    }

    fn rom_in(tag: &str) -> (PathBuf, PathBuf) {
        let dir = temp_dir(&format!("app-{tag}"));
        let rom = disc_in(&dir, "VDP2 Test (World).cue");
        (dir, rom)
    }

    /// Show `n` fields, waiting for each (a test machine is not a 59.83 Hz display).
    fn play(s: &mut Session, n: usize) {
        s.set_paused(false);
        for _ in 0..n {
            let t = Instant::now();
            while !s.step() {
                assert!(t.elapsed() < Duration::from_secs(30), "no field");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// The sound stays on the presenter's clock over a long run: each refresh plays the shown
    /// field's frames (as many as its emulated time), the DAC drains at its real rate, and the
    /// presenter's period is the audio-clocked pacing's (`pace`). Over an hour the ring stays near
    /// its target: the presenter settles on the machine's own field rate and nothing drifts.
    #[test]
    fn audio_holds_the_presenter_clock() {
        let mut c = crate::glue::tests::console();
        let mut per_field = Vec::new();
        let mut out = Vec::new();
        for _ in 0..120 {
            c.run_frame();
            out.clear();
            c.drain_audio(&mut out);
            per_field.push(out.len());
        }
        let per_field = &per_field[60..]; // steady play
        let rate = config::AUDIO_RATE as f64;
        let target = (config::AUDIO_BUFFERING.target_secs * rate) as usize;
        let base = config::frame_period();
        let hour = (3600.0 * config::fps()) as usize;
        let run = |k: f64| {
            let (mut fill, mut min, mut max) = (target as f64, f64::MAX, 0f64);
            for i in 0..hour {
                fill += per_field[i % per_field.len()] as f64 * k;
                let period = paced_period(base, fill.max(0.0) as usize, target, AUDIO_PACE_MAX_ADJUST);
                fill -= rate * period.as_secs_f64();
                if i > 600 {
                    min = min.min(fill);
                    max = max.max(fill);
                }
            }
            (min, max)
        };
        let field = per_field.iter().max().copied().unwrap() as f64;
        let near = |(min, max): (f64, f64)| min > target as f64 - 2.0 * field && max < target as f64 + 2.0 * field;
        assert!(near(run(1.0)), "fill {:?} around {target}", run(1.0));
        // the check bites: sound 3 % faster than the clock (beyond the pacing's 2 %) runs away
        assert!(!near(run(1.03)), "a 3 % drift is caught");
    }

    #[test]
    fn titles_come_from_the_file_name() {
        assert_eq!(game_title(Path::new("C:/Games/Guardian Heroes (USA).cue")), "Guardian Heroes");
        assert_eq!(game_title(Path::new("C:/Games/Panzer Dragoon Saga (USA).m3u")), "Panzer Dragoon Saga");
        assert_eq!(game_title(Path::new("hello.cue")), "hello");
    }

    #[test]
    fn start_slot_loads_a_saved_state_and_an_empty_one_keeps_the_boot() {
        let (dir, rom) = rom_in("slot");
        for depth in [0, DEPTH] {
            let mut s = session(&rom, depth);
            assert!(!s.load_start_slot(4), "empty slot");
            assert_eq!(s.runner.with(|c| c.frame_count()), 0, "the boot is untouched");
            play(&mut s, 30);
            s.set_paused(true);
            s.save_slot(4).unwrap();
            let frame = s.runner.with(|c| c.frame_count());
            let mut fresh = session(&rom, depth);
            assert!(fresh.load_start_slot(4));
            assert_eq!(fresh.runner.with(|c| c.frame_count()), frame, "booted from slot 4");
            assert_eq!(fresh.field.frames, frame, "the picture is the state's");
            let mut e = session(&rom, depth);
            assert!(!e.load_start_slot(5));
            assert_eq!(e.toast.as_ref().map(|t| t.0.as_str()), Some("Slot 5 is empty"));
            let _ = slots::delete(&rom, 4);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quitting_keeps_the_place_and_the_next_start_offers_it() {
        let (dir, rom) = rom_in("resume");
        let mut s = session(&rom, DEPTH);
        s.offer_resume(ResumeMode::Ask);
        assert!(s.resume_prompt.is_none() && !s.paused, "nothing to resume yet");
        play(&mut s, 40);
        s.set_paused(true);
        s.save_resume().unwrap();
        let place = s.runner.with(|c| c.frame_count());
        assert!(s.slots.slots.iter().all(|m| m.is_none()), "not one of the eight slots");
        assert!(crate::slots::slot_path(&rom, 9).is_file(), "<disc>.s9.state");

        let mut ask = session(&rom, DEPTH);
        ask.offer_resume(ResumeMode::Ask);
        assert!(ask.paused, "the game waits for the answer");
        let pic = ask.resume_prompt.clone().expect("the picture at quitting");
        assert_eq!(pic.len(), config::SCREEN_W * config::SCREEN_H);
        ask.answer_resume(true);
        assert!(!ask.paused && ask.resume_prompt.is_none());
        ask.set_paused(true);
        assert_eq!(ask.field.frames, place, "resumed");

        let mut fresh = session(&rom, DEPTH);
        fresh.offer_resume(ResumeMode::Ask);
        fresh.answer_resume(false);
        fresh.set_paused(true);
        assert_eq!(fresh.field.frames, 0, "Start over boots fresh");

        let mut always = session(&rom, 0);
        always.offer_resume(ResumeMode::Always);
        assert!(always.resume_prompt.is_none() && !always.paused);
        assert_eq!(always.runner.with(|c| c.frame_count()), place);

        let mut off = session(&rom, 0);
        off.offer_resume(ResumeMode::Off);
        assert!(off.resume_prompt.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn states_from_another_version_start_fresh_with_a_notice() {
        let (dir, rom) = rom_in("oldstates");
        let mut s = session(&rom, 0);
        play(&mut s, 5);
        let old = crate::slots::SlotFormat { core_version: crate::glue::STATE_VERSION + 1, ..PEACH_SLOTS };
        s.runner.with(|c| old.save(&Machine::saving(c), &rom, crate::glue::RESUME_SLOT, 1)).unwrap();
        for mode in [ResumeMode::Ask, ResumeMode::Always] {
            let mut r = session(&rom, 0);
            r.offer_resume(mode);
            assert!(r.resume_prompt.is_none() && !r.paused, "{mode:?}: no question, play starts");
            assert_eq!(r.runner.with(|c| c.frame_count()), 0, "{mode:?}: a fresh boot");
            let toast = r.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
            assert!(toast.contains("another version of Peach"), "{mode:?}: {toast:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The backup RAM a game changes lands in its file (and its `.bak`) a moment after the last
    /// change (and on reset), never beside the disc; a state load never rolls it back, the next
    /// session loads it, and every game shares it.
    #[test]
    fn a_session_writes_its_backup_ram_after_the_last_change() {
        for depth in [DEPTH, 0] {
            let dir = temp_dir(&format!("app-bup-{depth}"));
            let rom = disc_in(&dir, "Backup Test (USA).cue");
            let mut s = session(&rom, depth);
            assert_eq!(s.game, "Backup Test");
            assert!(s.save_written.is_none(), "depth {depth}: no file yet");
            s.autosave_frames = 5;
            play(&mut s, 3);
            s.set_paused(true);
            s.save_slot(1).unwrap();
            // what a game's save leaves in the RAM, noticed by the next field it runs
            s.runner.clear();
            s.runner.with(|c| write_backup(c, 0x100, 0x5A));
            play(&mut s, 1);
            s.set_paused(true);
            assert!(!s.bup.path.is_file(), "depth {depth}: not at once");
            play(&mut s, 3);
            s.set_paused(true);
            assert!(!s.bup.path.is_file(), "depth {depth}: still waiting a moment after the last change");
            play(&mut s, 2);
            s.set_paused(true);
            let bup = std::fs::read(&s.bup.path).expect("the file, a moment after the change");
            assert_eq!((bup.len(), bup[0x100]), (crate::bup::BUP_LEN, 0x5A), "depth {depth}");
            assert_eq!(std::fs::read(crate::bup::bak_path(&s.bup.path)).unwrap(), bup, "depth {depth}: the .bak first");
            assert!(s.save_written.is_some(), "the foot says when");
            assert_eq!(s.bup.writes, 1);
            // a reset writes what is owed first
            s.runner.with(|c| write_backup(c, 0x200, 0x6B));
            s.reset();
            assert_eq!(std::fs::read(&s.bup.path).unwrap()[0x200], 0x6B, "depth {depth}: the reset wrote it first");
            assert!(s.load_slot(1).is_ok());
            assert_eq!(s.runner.with(|c| c.backup()[0x100]), 0x5A, "depth {depth}: an older state does not roll it back");
            drop(s);
            let mut again = session(&rom, 0);
            assert!(again.save_written.is_some(), "the file's time at start");
            assert_eq!(again.runner.with(|c| c.backup()[0x200]), 0x6B, "depth {depth}: the next session reads it");
            assert!(!again.runner.with(|c| c.backup_dirty()), "loading is not a write");
            // another game in the same folder shares it
            let other = disc_in(&dir, "Another Game (Japan).cue");
            let mut o = Session::new(&other, bup_of(&rom), AudioMode::Off, None, 10, 0).unwrap();
            assert_eq!(o.runner.with(|c| c.backup()[0x100]), 0x5A, "depth {depth}: one RAM for every game");
            let names: Vec<String> =
                std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            assert!(names.iter().all(|n| !n.contains(".bup")), "nothing beside the disc: {names:?}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Guardian Heroes (USA)'s own save goes through the frontend and survives a restart
    /// (PEACH_ROMS; skipped when unset; read only). A session plays, with the default keys
    /// (Enter, the arrows, C) through `input::controllers`, the title, OPTION MODE, DIP Switch,
    /// LEVEL set to HARD with Right, and Start out of both menus, which saves GUARDIAN_HE
    /// through the backup library. The session writes `internal.bup` as it does on quit
    /// (`flush_save`). A new session on the same file then shows DIP Switch with LEVEL HARD
    /// without Right being pressed: the same picture as the first session's after its Right.
    #[test]
    fn guardian_heroes_saves_through_the_frontend_and_keeps_it_after_a_restart() {
        let Some(roms) = peach_test::roms_dir() else {
            eprintln!("PEACH_ROMS unset: skipped");
            return;
        };
        let dir = "Guardian Heroes (USA)";
        let cue = roms.join(dir).join(format!("{dir}.cue"));
        let data = temp_dir("app-gh-bup");
        let bup = data.join(crate::bup::FILE_NAME);
        use minifb::Key;
        // (first frame, frames held, key) in the machine's frame count
        type Script = &'static [(u32, u32, Key)];
        const TO_DIP: Script = &[(8800, 10, Key::Enter), (8900, 8, Key::Down), (8960, 8, Key::Down), (9020, 10, Key::Enter), (9200, 10, Key::C)];
        const HARD_AND_OUT: Script = &[(9320, 8, Key::Right), (9680, 10, Key::Enter), (9900, 10, Key::Enter)];
        let keymap = crate::input::default_keymap();
        let types = Settings::default().pad_types;
        // plays to `frames`, returning the picture's hash at each frame of `looks`
        let run = |s: &mut Session, script: &[Script], frames: u32, looks: &[u32]| -> Vec<u64> {
            s.set_paused(true);
            let mut seen = Vec::new();
            for f in 1..=frames {
                let down: Vec<Key> = script.iter().flat_map(|p| p.iter()).filter(|(t, n, _)| (*t..t + n).contains(&f)).map(|p| p.2).collect();
                let keys = keymap.mask(|k| down.contains(&k));
                s.set_controllers(crate::input::controllers(types, keys, false, [0; 2], [[0; 4]; 2], &crate::input::PadReport::keyboard()));
                assert!(s.step(), "frame {f}");
                if looks.contains(&f) {
                    let p = s.runner.with(|c| c.saturn.picture());
                    seen.push(peach_test::frame_hash(p.width, p.height, &p.rgba));
                }
            }
            seen
        };
        let mut s = Session::new(&cue, bup.clone(), AudioMode::Off, None, 10, 0).unwrap();
        let first = run(&mut s, &[TO_DIP, HARD_AND_OUT], 10200, &[9300, 9400]);
        assert_ne!(first[0], first[1], "Right changed LEVEL");
        s.flush_save();
        let file = std::fs::read(&bup).expect("internal.bup written");
        assert!(file.windows(11).any(|w| w == b"GUARDIAN_HE"), "GH's save is in the file");
        drop(s);
        let mut again = Session::new(&cue, bup.clone(), AudioMode::Off, None, 10, 0).unwrap();
        assert!(again.runner.with(|c| c.backup()) == file, "the next session reads it");
        let second = run(&mut again, &[TO_DIP], 9400, &[9300, 9400]);
        assert_eq!(second[1], first[1], "the restarted game shows LEVEL HARD on DIP Switch");
        assert_ne!(second[1], first[0], "not LEVEL NORMAL");
        let _ = std::fs::remove_dir_all(&data);
    }

    /// An unreadable `internal.bup` loads its `.bak` and the game window says so; with neither,
    /// the RAM starts empty and says that too.
    #[test]
    fn an_unreadable_backup_ram_loads_its_bak_with_a_notice() {
        let (dir, rom) = rom_in("bup-recover");
        let path = bup_of(&rom);
        crate::bup::write(&path, &vec![0x33u8; crate::bup::BUP_LEN]).unwrap();
        std::fs::write(&path, b"damaged").unwrap();
        let mut s = session(&rom, 0);
        assert_eq!(s.runner.with(|c| c.backup()[0]), 0x33, "the .bak's data");
        let toast = s.toast_at(Instant::now()).map(str::to_string).unwrap_or_default();
        assert!(toast.contains("backup copy"), "{toast:?}");
        assert!(s.toast_at(Instant::now() + TOAST_TIME * 2).is_some(), "a notice outlasts a toast");
        assert!(s.toast_at(Instant::now() + NOTICE_TIME + TOAST_TIME).is_none());
        std::fs::write(crate::bup::bak_path(&path), b"damaged too").unwrap();
        let mut e = session(&rom, 0);
        assert_eq!(e.runner.with(|c| c.backup()[0]), 0, "empty");
        assert!(e.toast.as_ref().is_some_and(|t| t.0.contains("starts empty")));
        assert_eq!(std::fs::read(&path).unwrap(), b"damaged", "loading overwrites nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F6 writes the backup RAM now, changed or not.
    #[test]
    fn writing_the_backup_ram_now() {
        let (dir, rom) = rom_in("bupnow");
        let mut s = session(&rom, 0);
        s.write_save_now().unwrap();
        assert_eq!(std::fs::read(&s.bup.path).unwrap().len(), crate::bup::BUP_LEN);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The render worker and the slice change mid-game: the field count and the picture carry on.
    #[test]
    fn the_options_change_mid_game() {
        let (dir, rom) = rom_in("options");
        let mut s = session(&rom, DEPTH);
        play(&mut s, 35);
        s.set_paused(true);
        let at = s.runner.with(|c| c.frame_count());
        s.set_options(Options { worker: false, slice: Some(256), ..Options::standard() });
        assert_eq!(s.runner.with(|c| (c.frame_count(), c.options().slice)), (at, Some(256)), "the game carries on where it was");
        s.set_options(Options::standard());
        assert_eq!(s.runner.with(|c| c.frame_count()), at);
        assert_eq!(s.field.frames, at, "the picture is the machine's");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Player 2 reaches port 2 from their pad, as the port's type says; a port with no pad is
    /// unplugged.
    #[test]
    fn every_player_reaches_the_game() {
        let (dir, rom) = rom_in("players");
        let rom_s = rom.to_string_lossy().into_owned();
        let mut settings = Settings::default();
        settings.frame_queue = false;
        settings.pad_types = [PadType::Saturn, PadType::ThreeD];
        let mut app = App::with_settings(&cli(&[&rom_s, "--no-audio", "--no-resume"]), settings, None).unwrap();
        app.pad_masks = [0, crate::input::B];
        app.pad_axes[1] = [32767, 0, 0, 0];
        app.pad_watch = PadReport { connected: 0b10, triggers: [0.0, 0.5] };
        let held = UiInput { down: vec![minifb::Key::Z], ..UiInput::default() };
        app.update_game(&held, false).unwrap();
        let smpc = |app: &mut App| app.session.as_mut().unwrap().runner.with(|c| (c.saturn.bus.smpc.pads, c.saturn.bus.smpc.analog));
        let (pads, analog) = smpc(&mut app);
        assert_eq!(pads, [Some(crate::input::A), Some(crate::input::B)], "the keyboard is player 1");
        assert_eq!(analog, [None, Some([255, 128, 128])], "player 2's analog device: the stick right, half a trigger");
        // paused: nothing held, nothing unplugged
        app.handle_outcome(Outcome::Pause, Instant::now());
        app.update_game(&held, false).unwrap();
        app.handle_outcome(Outcome::Resume, Instant::now());
        app.pad_masks = [0; PORTS];
        app.pad_axes = [[0; 4]; PORTS];
        app.pad_watch.triggers = [0.0; PORTS];
        app.update_game(&UiInput::default(), false).unwrap();
        let (pads, analog) = smpc(&mut app);
        assert_eq!((pads, analog[1]), ([Some(0), Some(0)], Some(PadIn::default().analog())), "released");
        app.pad_watch.connected = 0b01;
        app.update_game(&UiInput::default(), false).unwrap();
        assert_eq!(smpc(&mut app).0, [Some(0), None], "player 2's pad went away");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fast_forward_is_a_toggle_that_rests_while_paused() {
        let (dir, rom) = rom_in("ff");
        let mut s = session(&rom, 0);
        s.ff_on = true;
        s.update_fast();
        assert!(s.fast);
        s.set_paused(true);
        assert!(!s.fast && s.ff_on, "paused: not running fast, still switched on");
        s.set_paused(false);
        assert!(s.fast);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn cli(args: &[&str]) -> Cli {
        use clap::Parser;
        Cli::parse_from(std::iter::once("peach").chain(args.iter().copied()))
    }

    #[test]
    fn the_app_routes_the_pause_panel() {
        let (dir, rom) = rom_in("route");
        let rom_s = rom.to_string_lossy().into_owned();
        let mut app = App::with_settings(&cli(&[&rom_s, "--no-audio"]), Settings::default(), None).unwrap();
        assert_eq!(app.screen, Screen::Game);
        assert_eq!(app.session.as_ref().unwrap().runner.depth(), DEPTH, "the frame queue is on by default");
        assert!(!app.handle_outcome(Outcome::Pause, Instant::now()));
        assert!(app.session.as_ref().unwrap().paused);
        assert_eq!(app.game_screen.mode, Mode::Paused);
        app.handle_outcome(Outcome::SetQueue(false), Instant::now());
        assert_eq!(app.session.as_ref().unwrap().runner.depth(), 0);
        assert!(!app.settings.frame_queue, "kept in the settings");
        app.handle_outcome(Outcome::SaveState, Instant::now());
        assert!(app.session.as_ref().unwrap().slots.get(1).is_some());
        app.handle_outcome(Outcome::Resume, Instant::now());
        assert!(!app.session.as_ref().unwrap().paused);
        app.render_game(1280, 800, false);
        assert!(app.handle_outcome(Outcome::QuitToLibrary, Instant::now()));
        assert_eq!(app.screen, Screen::Library);
        assert!(!app.quit, "back to the library");
        // --exit-on-quit: Quit ends the program
        let mut app =
            App::with_settings(&cli(&[&rom_s, "--no-audio", "--exit-on-quit", "--no-resume"]), Settings::default(), None).unwrap();
        app.handle_outcome(Outcome::QuitToLibrary, Instant::now());
        assert!(app.quit);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `--region` sets the SMPC's area code at boot for the run, without touching the settings.
    #[test]
    fn the_region_flag_reaches_the_machine() {
        let (dir, rom) = rom_in("region");
        let rom_s = rom.to_string_lossy().into_owned();
        let app = App::with_settings(&cli(&[&rom_s, "--no-audio", "--no-resume", "--region", "e"]), Settings::default(), None).unwrap();
        let mut s = app.session.expect("a session");
        assert_eq!(s.runner.with(|c| c.saturn.bus.smpc.area), 0xC, "Europe");
        let app = App::with_settings(&cli(&[&rom_s, "--no-audio", "--no-resume"]), Settings::default(), None).unwrap();
        let mut s = app.session.expect("a session");
        assert_eq!(s.runner.with(|c| c.saturn.bus.smpc.area), 4, "auto: the disc's JTUE, U first");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The controller reaches the console only while the game is played.
    #[test]
    fn the_controller_reaches_the_game_only_while_playing() {
        let (dir, rom) = rom_in("buttons");
        let rom_s = rom.to_string_lossy().into_owned();
        let mut settings = Settings::default();
        settings.frame_queue = false;
        let mut app = App::with_settings(&cli(&[&rom_s, "--no-audio", "--no-resume"]), settings, None).unwrap();
        app.render_game(1280, 800, false);
        let held = UiInput { down: vec![minifb::Key::Z, minifb::Key::Left, minifb::Key::Q, minifb::Key::D], ..UiInput::default() };
        app.update_game(&held, false).unwrap();
        let pad = |app: &mut App| app.session.as_mut().unwrap().runner.with(|c| c.saturn.bus.smpc.pads[0]);
        use crate::input::{A, L, LEFT, Z};
        assert_eq!(pad(&mut app), Some(A | LEFT | L | Z), "Z is A, the left arrow the D-pad, Q is L, D is Z");
        app.handle_outcome(Outcome::Pause, Instant::now());
        app.update_game(&held, false).unwrap();
        app.handle_outcome(Outcome::Resume, Instant::now());
        app.update_game(&UiInput::default(), false).unwrap();
        assert_eq!(pad(&mut app), Some(0), "released");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
