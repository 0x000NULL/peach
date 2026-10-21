//! How `peach_core` plugs into the generic frontend traits: [`Console`] (the Saturn with its
//! disc, the host's two controllers, the picture, the sound at `config::AUDIO_RATE` and the backup
//! RAM's changes), the slot trait through [`Machine`], and the library's [`SaturnPlatform`].
//!
//! The picture is the core's (`Saturn::picture`: VDP2's last field at the display mode's own size,
//! 320/352/640/704 x 224/240, doubled lines in the interlaced modes). The game window scales it
//! nearest-neighbour into a fixed 4:3 rectangle; everything else (slot pictures, thumbnails, the
//! library) works on a fixed 4:3 copy, 256x192 BGR555 as in every fruit, [`Console::picture`]:
//! each of its dots is the average of the picture's dots under it.
//!
//! The backup RAM's file is `bup` (one `internal.bup` for every game). The console notices the
//! game's writes by comparison: once a field the RAM's 32 KB is compared with what was last seen
//! ([`Console::poll_backup`]); the core keeps no dirty flag. A save state never carries the RAM:
//! loading one keeps it as it is ([`Console::load_state`]).
//!
//! Save states: the core's state, compressed with lz4_flex. The body starts with a 4-byte tag
//! naming the compression ([`BODY_LZ4`], or [`BODY_RAW`] for none), so a later change of
//! compression still reads the slots written before it.
//!
//! Sound: the SCSP's 44.1 kHz (`Saturn::drain_audio`) through Starfruit's FIFO resampler
//! (`sound::Sound`) to `config::AUDIO_RATE`, exactly as many frames as the field's emulated time.
//!
//! The region: the SMPC's area code is set at boot from IP.BIN's area symbols (the core's choice:
//! U before J before T before E) unless Settings or `--region` name one ([`Region`]); the screen
//! timing stays NTSC either way.

use crate::input::{Controllers, PORTS, PadIn, PadType};
use crate::library::{Art, Platform, RomInfo};
use crate::slots::{SlotFormat, Snapshot};
use crate::sound::Sound;
use anyhow::{Context, Result};
use peach_core::Saturn;
use std::path::{Path, PathBuf};

/// The fixed picture of the frontend (slots, library art, thumbnails): 4:3, the fruits' size.
pub const PIC_W: usize = 256;
pub const PIC_H: usize = 192;

/// The slot header's state version: peach-core's (`state::VERSION`). A slot from another version
/// is listed as such, not loaded.
pub const STATE_VERSION: u32 = peach_core::state::VERSION;

/// Peach's slot files: `PECH`, [`STATE_VERSION`], a 256x192 BGR555 picture.
pub const PEACH_SLOTS: SlotFormat =
    SlotFormat { magic: *b"PECH", core_version: STATE_VERSION, emulator: env!("CARGO_PKG_VERSION"), frame_w: PIC_W, frame_h: PIC_H };

/// Where a session that quits mid-game keeps its place (`<disc>.s9.state`): past the eight
/// slots, so the slot lists never show it.
pub const RESUME_SLOT: u8 = 9;

/// The library's only system tag.
pub const SYSTEM_SATURN: &str = "saturn";

/// A slot body's first four bytes: the core's state compressed by lz4_flex's block format, its
/// raw length in front (`compress_prepend_size`).
pub const BODY_LZ4: [u8; 4] = *b"LZ4B";
/// A slot body's first four bytes: the core's state as it is.
pub const BODY_RAW: [u8; 4] = *b"RAW ";

/// The core's state as a slot body: [`BODY_LZ4`], then the compressed bytes.
pub fn pack_state(raw: &[u8]) -> Vec<u8> {
    let mut body = BODY_LZ4.to_vec();
    body.extend_from_slice(&lz4_flex::compress_prepend_size(raw));
    body
}

/// A slot body back to the core's state.
pub fn unpack_state(body: &[u8]) -> Result<Vec<u8>, String> {
    let (tag, rest) = body.split_at_checked(4).ok_or("the state body is too short")?;
    match <[u8; 4]>::try_from(tag).unwrap() {
        BODY_LZ4 => lz4_flex::decompress_size_prepended(rest).map_err(|e| format!("the state does not decompress: {e}")),
        BODY_RAW => Ok(rest.to_vec()),
        t => Err(format!("a state compressed as {:?}, which this build does not read", String::from_utf8_lossy(&t))),
    }
}

/// The console's region (Settings › System, `--region`): the SMPC's area code at boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    /// From the disc's IP.BIN area symbols (the core's choice).
    #[default]
    Auto,
    /// Japan (area code 1).
    J,
    /// North America (area code 4).
    U,
    /// Europe (area code C).
    E,
}

impl Region {
    pub const ALL: [Region; 4] = [Region::Auto, Region::J, Region::U, Region::E];

    /// The SMPC area code, None for the disc's own.
    pub fn area(self) -> Option<u8> {
        match self {
            Region::Auto => None,
            Region::J => Some(0x1),
            Region::U => Some(0x4),
            Region::E => Some(0xC),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Region::Auto => "Auto (disc)",
            Region::J => "Japan",
            Region::U => "North America",
            Region::E => "Europe",
        }
    }
}

/// How the machine runs as a game starts (Settings › System and its debug rows): the region,
/// VDP2's render worker, and the master's slice length in cycles (None: the core's default).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Options {
    pub region: Region,
    /// VDP2's lines drawn on a worker thread (the default) or on the emulation thread.
    pub worker: bool,
    pub slice: Option<u32>,
}

impl Options {
    /// The defaults: auto region, the worker on, the core's slice.
    pub fn standard() -> Options {
        Options { region: Region::Auto, worker: true, slice: None }
    }
}

/// 0RGB -> BGR555 (the top 5 of each 8 bits).
pub fn bgr555(p: u32) -> u16 {
    (((p >> 19) & 31) | ((p >> 11) & 31) << 5 | ((p >> 3) & 31) << 10) as u16
}

/// Boots `image` with `opts`: the disc opened (peach-test's `open`: `.cue .chd .iso .m3u`), the
/// region and the slice set, the worker off if asked.
fn boot(image: &Path, opts: Options) -> Result<Saturn> {
    let mut s = peach_test::open(image)?;
    if let Some(area) = opts.region.area() {
        s.bus.smpc.area = area;
    }
    if let Some(n) = opts.slice {
        s.sync = if n == 0 { peach_core::Sync::Exact } else { peach_core::Sync::Slices(n) };
    }
    if !opts.worker {
        s.without_worker();
    }
    Ok(s)
}

/// A game in the frontend: the machine, the image it plays, the host's controllers (re-applied
/// after every reset and state load), its last picture and sound, and the backup RAM as last seen.
pub struct Console {
    pub saturn: Saturn,
    /// The disc image.
    pub image: PathBuf,
    opts: Options,
    /// The two controllers as the host holds them.
    ctl: Controllers,
    /// The last picture, 0RGB, `frame_w` x `frame_h`.
    frame: Vec<u32>,
    frame_w: usize,
    frame_h: usize,
    /// The SCSP's samples resampled, ready for `drain_audio`.
    sound: Sound,
    audio: Vec<[i16; 2]>,
    /// The backup RAM's data as last seen, and whether it changed since its file last took it.
    bup_seen: Vec<u8>,
    bup_unsaved: bool,
}

impl Console {
    /// The machine as it is.
    pub fn new(saturn: Saturn, image: &Path, opts: Options) -> Console {
        let mut c = Console {
            bup_seen: crate::bup::extract(&saturn.bus.backup),
            saturn,
            image: image.to_path_buf(),
            opts,
            ctl: Controllers::default(),
            frame: Vec::new(),
            frame_w: 0,
            frame_h: 0,
            sound: Sound::default(),
            audio: Vec::new(),
            bup_unsaved: false,
        };
        c.apply_ports();
        c.refresh_frame();
        c
    }

    /// Opens a disc image and boots it with the standard options.
    pub fn open(image: &Path) -> Result<Console> {
        Console::open_with(image, Options::standard())
    }

    /// Opens and boots a disc image with `opts` (a game session).
    pub fn open_with(image: &Path, opts: Options) -> Result<Console> {
        Ok(Console::new(boot(image, opts)?, image, opts))
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn options(&self) -> Options {
        self.opts
    }

    /// Run with `opts` from now on: the slice at once; the worker switched off at once, or back on
    /// through a save state into a fresh machine (the backup RAM goes with it). The region is the
    /// boot's: it applies at the next reset.
    pub fn set_options(&mut self, opts: Options) {
        if opts == self.opts {
            return;
        }
        let was = self.opts;
        self.opts = opts;
        self.saturn.sync = match opts.slice {
            None => peach_core::Sync::from_env(),
            Some(0) => peach_core::Sync::Exact,
            Some(n) => peach_core::Sync::Slices(n),
        };
        if opts.worker == was.worker {
            return;
        }
        if !opts.worker {
            self.saturn.without_worker();
            return;
        }
        let state = self.saturn.save_state();
        match boot(&self.image, opts) {
            Ok(mut fresh) => match fresh.load_state(&state) {
                Ok(()) => self.saturn = fresh,
                Err(e) => eprintln!("render worker: the state did not load ({e}); it stays off"),
            },
            Err(e) => eprintln!("render worker: {e:#}"),
        }
        self.apply_ports();
        self.refresh_frame();
    }

    /// Runs one field and takes its picture and its sound.
    pub fn run_frame(&mut self) {
        self.saturn.run_frame();
        let played = self.saturn.drain_audio();
        self.sound.run(&played, crate::config::SCSP_RATE, crate::config::FIELD_SECS, crate::config::AUDIO_RATE as f64, &mut self.audio);
        self.refresh_frame();
    }

    /// Hands the host's controllers to the machine: each port's pad as its type says, with its
    /// buttons (and an analog device's axes); an empty port has none.
    fn apply_ports(&mut self) {
        let smpc = &mut self.saturn.bus.smpc;
        for i in 0..PORTS {
            let plugged = self.ctl.is_connected(i);
            let p = self.ctl.pads[i];
            smpc.pads[i] = plugged.then_some(p.buttons & crate::input::ALL);
            smpc.analog[i] = (plugged && self.ctl.types[i] == PadType::ThreeD).then(|| p.analog());
        }
    }

    /// Controller 1 (the other port stays as it is).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn set_input(&mut self, pad: PadIn) {
        self.ctl.pads[0] = pad;
        self.apply_ports();
    }

    /// Both controllers, their types and which are plugged in (applied now: between fields).
    pub fn set_controllers(&mut self, c: Controllers) {
        self.ctl = c;
        self.apply_ports();
    }

    /// The two controllers as the host holds them.
    pub fn controllers(&self) -> Controllers {
        self.ctl
    }

    /// Puts the backup RAM file's data into the machine (its odd bytes); not a change.
    pub fn insert_backup(&mut self, data: &[u8]) {
        crate::bup::inject(&mut self.saturn.bus.backup, data);
        self.bup_seen = crate::bup::extract(&self.saturn.bus.backup);
    }

    /// Whether the game changed the backup RAM since the last call (the change moves to
    /// `bup_unsaved`, which only `take_backup` clears): once a field, so the frontend knows when
    /// the last write was.
    pub fn poll_backup(&mut self) -> bool {
        if !crate::bup::differs(&self.saturn.bus.backup, &self.bup_seen) {
            return false;
        }
        self.bup_seen = crate::bup::extract(&self.saturn.bus.backup);
        self.bup_unsaved = true;
        true
    }

    /// The backup RAM's data when the game changed it since the last call.
    pub fn take_backup(&mut self) -> Option<Vec<u8>> {
        self.poll_backup();
        std::mem::take(&mut self.bup_unsaved).then(|| self.backup())
    }

    /// The backup RAM changed and was not yet taken.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn backup_dirty(&self) -> bool {
        self.bup_unsaved || crate::bup::differs(&self.saturn.bus.backup, &self.bup_seen)
    }

    /// The backup RAM's data as it stands.
    pub fn backup(&self) -> Vec<u8> {
        crate::bup::extract(&self.saturn.bus.backup)
    }

    /// The core's picture as 0RGB.
    pub fn refresh_frame(&mut self) {
        let p = self.saturn.picture();
        self.frame_w = p.width as usize;
        self.frame_h = p.height as usize;
        self.frame.clear();
        self.frame.extend(p.rgba.as_chunks::<4>().0.iter().map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32));
    }

    /// Audio made since the last call, stereo frames at `config::AUDIO_RATE`, appended to `out`:
    /// exactly as many as the emulated time that passed.
    pub fn drain_audio(&mut self, out: &mut Vec<[i16; 2]>) {
        out.append(&mut self.audio);
    }

    /// The sound starts over with the machine (a reset, a state load).
    fn restart_sound(&mut self) {
        self.audio.clear();
        self.sound.clear();
    }

    /// Power cycle: the same disc booted afresh with the same options (the region applies now);
    /// the backup RAM (its contents and its unsaved change) and the host's controllers stay.
    pub fn reset(&mut self) -> Result<()> {
        let bup = self.backup();
        let unsaved = self.backup_dirty();
        self.saturn = boot(&self.image, self.opts)?;
        crate::bup::inject(&mut self.saturn.bus.backup, &bup);
        self.bup_seen = bup;
        self.bup_unsaved = unsaved;
        self.restart_sound();
        self.apply_ports();
        self.refresh_frame();
        Ok(())
    }

    pub fn frame_count(&self) -> u64 {
        self.saturn.frame()
    }

    /// The machine as a slot body (`pack_state`).
    pub fn save_state(&mut self) -> Vec<u8> {
        pack_state(&self.saturn.save_state())
    }

    /// Load a slot body (the machine is untouched on failure); the backup RAM and the host's
    /// controllers stay, and the picture is the state's.
    pub fn load_state(&mut self, body: &[u8]) -> Result<(), String> {
        let raw = unpack_state(body)?;
        let bup = self.saturn.bus.backup.clone();
        self.saturn.load_state(&raw).map_err(|e| e.to_string())?;
        self.saturn.bus.backup = bup;
        self.restart_sound();
        self.apply_ports();
        self.refresh_frame();
        Ok(())
    }

    /// The last picture as the console shows it: 0RGB, at its own size.
    pub fn frame(&self) -> (&[u32], usize, usize) {
        (&self.frame, self.frame_w, self.frame_h)
    }

    /// The frontend's picture: the frame filled into 256x192 (each dot the average of the
    /// frame's dots it covers), 0RGB.
    pub fn picture_0rgb(&self) -> Vec<u32> {
        fit_4_3(&self.frame, self.frame_w, self.frame_h)
    }

    /// The frontend's picture as BGR555 (slot files).
    pub fn picture(&self) -> Vec<u16> {
        self.picture_0rgb().into_iter().map(bgr555).collect()
    }

    /// The frontend's picture as packed RGB8 (the launcher's slot `.png`, title captures).
    pub fn picture_rgb(&self) -> Vec<u8> {
        self.picture_0rgb().into_iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, p as u8]).collect()
    }

    /// IP.BIN's product number (`T-4507G`), empty with no header.
    pub fn code(&self) -> String {
        self.saturn.ip().map(|h| h.product.clone()).unwrap_or_default()
    }

    /// IP.BIN's title.
    pub fn header_name(&self) -> String {
        self.saturn.ip().map(|h| h.title.trim().to_string()).unwrap_or_default()
    }
}

/// `fw` x `fh` 0RGB -> 256x192 0RGB, each dot the box average of the source dots under it.
pub fn fit_4_3(src: &[u32], fw: usize, fh: usize) -> Vec<u32> {
    let mut out = vec![0u32; PIC_W * PIC_H];
    if fw == 0 || fh == 0 || src.len() < fw * fh {
        return out;
    }
    for y in 0..PIC_H {
        let (y0, y1) = (y * fh / PIC_H, ((y + 1) * fh / PIC_H).max(y * fh / PIC_H + 1));
        for x in 0..PIC_W {
            let (x0, x1) = (x * fw / PIC_W, ((x + 1) * fw / PIC_W).max(x * fw / PIC_W + 1));
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            for sy in y0..y1.min(fh) {
                for &p in &src[sy * fw + x0..sy * fw + x1.min(fw)] {
                    r += p >> 16 & 0xFF;
                    g += p >> 8 & 0xFF;
                    b += p & 0xFF;
                    n += 1;
                }
            }
            let n = n.max(1);
            out[y * PIC_W + x] = ((r + n / 2) / n) << 16 | ((g + n / 2) / n) << 8 | ((b + n / 2) / n);
        }
    }
    out
}

/// A running machine as the generic slot code sees it (the trait is foreign, so a local wrapper
/// carries the impl). `Snapshot::save_state` takes `&self` and the core's needs `&mut`, so a
/// machine about to be saved takes its state up front ([`Machine::saving`]).
pub struct Machine<'a> {
    pub c: &'a mut Console,
    body: Option<Vec<u8>>,
    /// The picture as BGR555, made when `Snapshot::picture` first asks for it.
    picture: std::cell::OnceCell<Vec<u16>>,
}

impl<'a> Machine<'a> {
    /// A machine to load a slot into.
    pub fn new(c: &'a mut Console) -> Self {
        Machine { c, body: None, picture: std::cell::OnceCell::new() }
    }

    /// A machine to save: its state taken now.
    pub fn saving(c: &'a mut Console) -> Self {
        let body = Some(c.save_state());
        Machine { c, body, picture: std::cell::OnceCell::new() }
    }
}

impl Snapshot for Machine<'_> {
    fn save_state(&self) -> Vec<u8> {
        self.body.clone().expect("a machine saved through Machine::saving")
    }
    fn load_state(&mut self, body: &[u8]) -> Result<(), String> {
        self.c.load_state(body)
    }
    fn frame_count(&self) -> u64 {
        self.c.frame_count()
    }
    fn picture(&self) -> &[u16] {
        self.picture.get_or_init(|| self.c.picture())
    }
    /// The slot's `.png` for the Fruit Basket launcher: the 4:3 picture.
    fn picture_rgb(&self) -> Option<Vec<u8>> {
        Some(self.c.picture_rgb())
    }
}

/// The slots of `disc`.
pub fn scan_slots(disc: &Path) -> crate::slots::SlotSet {
    PEACH_SLOTS.scan(disc)
}

/// The system on a case's label.
pub fn system_tag() -> &'static str {
    "SS"
}

/// Fields a title capture runs (20 s of game time: past the logos most discs open with).
pub const CAPTURE_FRAMES: u32 = 1200;

/// The library's view of the Saturn: `.cue`, `.chd`, `.iso` and `.m3u` disc images, IP.BIN's
/// product number, version and title, slot pictures, and title captures run headless for
/// `capture_frames` fields ([`CAPTURE_FRAMES`]).
pub struct SaturnPlatform {
    pub capture_frames: u32,
}

impl Default for SaturnPlatform {
    fn default() -> Self {
        SaturnPlatform { capture_frames: CAPTURE_FRAMES }
    }
}

/// A 256x192 BGR555 picture as art.
pub fn art_from_frame(fb: &[u16]) -> Art {
    Art::new(PIC_W, PIC_H, crate::pixels::bgr555_frame_rgb(&fb[..PIC_W * PIC_H]))
}

/// IP.BIN's version (`V1.002`) as the library's one byte: the digits after the point (2).
pub fn version_byte(v: &str) -> u8 {
    v.rsplit('.').next().and_then(|d| d.trim().parse::<u32>().ok()).map(|n| n.min(255) as u8).unwrap_or(0)
}

impl Platform for SaturnPlatform {
    fn extensions(&self) -> &'static [&'static str] {
        &["cue", "chd", "iso", "m3u"]
    }

    fn probe(&self, path: &Path) -> RomInfo {
        self.probe_system(path).0
    }

    /// The disc's IP.BIN, tagged [`SYSTEM_SATURN`]; an image that does not open as a Saturn
    /// disc has no tag.
    fn probe_system(&self, path: &Path) -> (RomInfo, String) {
        let rom_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let header = peach_test::open_disc(path).and_then(|mut d| peach_core::disc::ip::read_header(&mut d).map_err(anyhow::Error::from));
        match header {
            Ok(h) => {
                let info = RomInfo {
                    rom_len,
                    code: h.product.clone(),
                    version: version_byte(&h.version),
                    save: "bup".into(),
                    header_title: h.title.trim().to_string(),
                    unreadable: None,
                };
                (info, SYSTEM_SATURN.to_string())
            }
            Err(e) => (RomInfo { rom_len, unreadable: Some(format!("{e:#}")), ..RomInfo::default() }, String::new()),
        }
    }

    fn slot_art(&self, rom: &Path) -> Option<Art> {
        PEACH_SLOTS.scan(rom).latest().map(|m| art_from_frame(&m.frame_full[..]))
    }

    /// Run `rom` for `capture_frames` and write the picture to `out` (temp file + rename).
    fn capture_title(&self, rom: &Path, out: &Path) -> Result<Art> {
        let mut c = Console::open(rom)?;
        for _ in 0..self.capture_frames {
            c.saturn.run_frame();
        }
        c.refresh_frame();
        let rgb = c.picture_rgb();
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let tmp = out.with_extension("png.tmp");
        std::fs::write(&tmp, crate::slots::encode_png(PIC_W, PIC_H, &rgb)?).with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, out).with_context(|| format!("renaming {}", tmp.display()))?;
        Ok(Art::new(PIC_W, PIC_H, rgb))
    }
}

/// The library's save id for a disc: every game saves to the internal backup RAM.
pub fn save_name(save: &str) -> &'static str {
    match save {
        "bup" => "Backup RAM",
        _ => "no save",
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::library::capture::read_png;
    use crate::library::scan::scan_collect;
    use crate::slots::slot_path;
    use std::fs;

    /// Peach's VDP2 test program (tests/roms, MIT): it draws its test screen within 30 fields.
    /// Its header names it "PEACH VDP2TEST", product PEACH-TEST, areas JTUE.
    pub const VDP2TEST_CUE: &str = include_str!("../../tests/roms/bin/vdp2test.cue");
    pub const VDP2TEST_BIN: &[u8] = include_bytes!("../../tests/roms/bin/vdp2test.bin");

    pub fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("peach-frontend-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// The test disc written as `<dir>/<name>` (a cue sheet) and the `.bin` it names beside it.
    pub fn disc_in(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, VDP2TEST_CUE).unwrap();
        fs::write(dir.join("vdp2test.bin"), VDP2TEST_BIN).unwrap();
        p
    }

    /// A console on the test disc.
    pub fn console() -> Console {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = temp_dir(&format!("console-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        Console::open(&disc_in(&dir, "vdp2test.cue")).unwrap()
    }

    /// What a game's save leaves in the backup RAM: a run of data bytes written (the bus path is
    /// the core's own tests'; here the bytes go in directly, on the odd addresses).
    pub fn write_backup(c: &mut Console, at: usize, byte: u8) {
        for i in at..at + 64 {
            c.saturn.bus.backup[2 * i + 1] = byte;
        }
    }

    /// Guardian Heroes (USA) played through the frontend's input path (PEACH_ROMS; skipped when
    /// unset; read only): the keys the default keyboard layout maps (Enter for START, C for C)
    /// go through the key map and `input::controller` into `Console::set_input`, along the
    /// gh-play probe's path (scripts/title-probes.txt): Start through the title, mode menu,
    /// Player Select and STAGE-01, then C every 90 frames through the dialogue into stage 1's
    /// gameplay. A headless machine given the same pad bits directly draws the same pictures,
    /// every 30 frames, and the gameplay keeps changing the picture. A title run: slow in debug.
    #[test]
    fn guardian_heroes_plays_through_the_frontend_input_path() {
        let Some(roms) = peach_test::roms_dir() else {
            eprintln!("PEACH_ROMS unset: skipped");
            return;
        };
        let dir = "Guardian Heroes (USA)";
        let cue = roms.join(dir).join(format!("{dir}.cue"));
        let held = |f: u32| {
            let start = [8800, 9100, 9400, 9700, 10000].iter().any(|&s| (s..s + 10).contains(&f));
            let c = (10500..14000).contains(&f) && (f - 10500) % 90 < 10;
            (start, c)
        };
        let keymap = crate::input::default_keymap();
        let mut c = Console::open(&cue).unwrap();
        let mut s = peach_test::open(&cue).unwrap();
        let mut late = std::collections::HashSet::new();
        for _ in 0..14000 {
            let f = c.frame_count() as u32 + 1;
            let (start, button_c) = held(f);
            use minifb::Key;
            let down: Vec<Key> = [(start, Key::Enter), (button_c, Key::C)].iter().filter(|k| k.0).map(|k| k.1).collect();
            let keys = keymap.mask(|k| down.contains(&k));
            c.set_input(crate::input::controller(crate::input::PadType::Saturn, keys, 0, [0; 4], 0.0, false));
            c.run_frame();
            let bits = if start { crate::input::START } else { 0 } | if button_c { crate::input::C } else { 0 };
            s.bus.smpc.pads[0] = Some(bits);
            s.run_frame();
            if f % 30 == 0 {
                let (p, q) = (c.saturn.picture(), s.picture());
                let h = peach_test::frame_hash(p.width, p.height, &p.rgba);
                assert_eq!(h, peach_test::frame_hash(q.width, q.height, &q.rgba), "frame {f}: the frontend's machine went its own way");
                if f >= 13000 {
                    late.insert(h);
                }
            }
        }
        assert!(late.len() >= 20, "stage 1's gameplay changes the picture: {} pictures from frame 13000", late.len());
    }

    #[test]
    fn the_test_disc_draws_a_picture() {
        let mut c = console();
        for _ in 0..40 {
            c.run_frame();
        }
        let (f, w, h) = c.frame();
        assert_eq!((w, h), (320, 224));
        let distinct: std::collections::HashSet<u32> = f.iter().copied().collect();
        assert!(distinct.len() > 3, "the test screen is up");
        assert_eq!(c.picture_0rgb().len(), PIC_W * PIC_H);
        assert_eq!((c.code(), c.header_name()), ("PEACH-TEST".to_string(), "PEACH VDP2TEST".to_string()));
    }

    #[test]
    fn fit_4_3_averages_and_fills() {
        // 512x240: pairs across average, lines double up
        let src: Vec<u32> = (0..512 * 240).map(|i| if i % 2 == 0 { 0xFF0000 } else { 0x000000 }).collect();
        let out = fit_4_3(&src, 512, 240);
        assert_eq!(out.len(), 256 * 192);
        assert_eq!(out[0], 0x800000, "two dots, one red one black");
        let one = fit_4_3(&[0x123456], 1, 1);
        assert!(one.iter().all(|&p| p == 0x123456), "a single dot fills the picture");
        assert!(fit_4_3(&[], 0, 0).iter().all(|&p| p == 0));
    }

    #[test]
    fn probes_good_and_broken_images() {
        let dir = temp_dir("probe");
        disc_in(&dir, "VDP2 Test (World).cue");
        fs::write(dir.join("Tiny.iso"), [0u8; 16]).unwrap();
        fs::write(dir.join("notes.txt"), "not a game").unwrap();
        let got = scan_collect(std::slice::from_ref(&dir), &[], &SaturnPlatform::default());
        assert_eq!(got.len(), 2, "the cue and the broken iso, not the .bin: {got:?}");
        let good = got.iter().find(|e| e.title == "VDP2 Test").expect("the test disc");
        assert_eq!((good.subtitle.as_str(), good.save.as_str(), good.code.as_str()), ("World", "bup", "PEACH-TEST"));
        assert!(got.iter().find(|e| e.path.ends_with("Tiny.iso")).unwrap().unreadable.is_some());
        assert_eq!(SaturnPlatform::default().probe_system(&dir.join("Tiny.iso")).1, "", "an unreadable image has no tag");
        assert_eq!(SaturnPlatform::default().probe_system(&dir.join("VDP2 Test (World).cue")).1, "saturn");
        // a playlist is probed by its first disc
        fs::write(dir.join("Set.m3u"), "VDP2 Test (World).cue\n").unwrap();
        let (info, tag) = SaturnPlatform::default().probe_system(&dir.join("Set.m3u"));
        assert_eq!((info.header_title.as_str(), tag.as_str()), ("PEACH VDP2TEST", "saturn"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn state_bodies_name_their_compression() {
        let raw: Vec<u8> = (0..100_000u32).map(|i| (i / 1000) as u8).collect();
        let body = pack_state(&raw);
        assert_eq!(&body[..4], b"LZ4B");
        assert!(body.len() < raw.len() / 10, "{} bytes", body.len());
        assert_eq!(unpack_state(&body).unwrap(), raw);
        let mut plain = BODY_RAW.to_vec();
        plain.extend_from_slice(&raw);
        assert_eq!(unpack_state(&plain).unwrap(), raw, "an uncompressed body reads too");
        assert!(unpack_state(b"ZSTD....").unwrap_err().contains("ZSTD"));
        assert!(unpack_state(b"LZ").is_err());
    }

    /// A slot round trip through `SlotFormat`: the machine, the thumbnail and the launcher's
    /// `.png`; the backup RAM written after the state survives loading it.
    #[test]
    fn slots_round_trip_a_real_machine_and_keep_the_backup_ram() {
        use crate::slots::SlotError;
        let rom = temp_dir("slots-rt").join("game.cue");
        let mut c = console();
        for _ in 0..35 {
            c.run_frame();
        }
        let frame = c.frame_count();
        let meta = PEACH_SLOTS.save(&Machine::saving(&mut c), &rom, 2, 458).unwrap();
        assert_eq!((meta.slot, meta.frame, meta.play_secs), (2, frame, 458));
        assert!(meta.broken.is_none());
        assert_eq!(meta.frame_full, c.picture(), "the thumbnail is the picture, 4:3, in BGR555");
        let pic = read_png(&rom.with_file_name("game.s2.png")).expect("slot picture");
        assert_eq!((pic.w, pic.h), (PIC_W, PIC_H));
        assert_eq!(pic.rgb, c.picture_rgb());
        let file = fs::read(slot_path(&rom, 2)).unwrap();
        assert_eq!(&file[..4], b"PECH", "the slot magic");
        let header_len = u32::from_le_bytes(file[8..12].try_into().unwrap()) as usize;
        assert_eq!(&file[header_len..header_len + 4], b"LZ4B", "the body names its compression");
        assert!(file.len() < 4 << 20, "compressed: {} bytes", file.len());
        let shown = c.frame().0.to_vec();
        // the game writes the backup RAM after the state; loading the state keeps it
        write_backup(&mut c, 0x100, 7);
        for _ in 0..5 {
            c.run_frame();
        }
        let m2 = PEACH_SLOTS.load(&mut Machine::new(&mut c), &rom, 2).unwrap();
        assert_eq!((c.frame_count(), m2.frame), (frame, frame));
        assert_eq!(c.frame().0, &shown[..], "the picture is the state's");
        assert_eq!(c.backup()[0x100], 7, "the live backup RAM stays");
        // a future state version is listed, not loaded
        let body = c.save_state();
        let mut bytes = PEACH_SLOTS.encode(10, 0, 1, &vec![0u16; PIC_W * PIC_H], &body);
        bytes[32..36].copy_from_slice(&(STATE_VERSION + 1).to_le_bytes());
        fs::write(slot_path(&rom, 3), &bytes).unwrap();
        assert!(PEACH_SLOTS.read_meta(&rom, 3).unwrap().broken.unwrap().contains("state format"));
        fs::write(slot_path(&rom, 4), b"nonsense").unwrap();
        assert!(matches!(PEACH_SLOTS.load(&mut Machine::new(&mut c), &rom, 4), Err(SlotError::Corrupt(_))));
    }

    #[test]
    fn the_controllers_and_the_backup_ram_survive_reset_and_load() {
        let mut c = console();
        let pad = PadIn { buttons: crate::input::A | crate::input::START, ..PadIn::default() };
        c.set_input(pad);
        c.run_frame();
        let s = c.save_state();
        c.saturn.bus.smpc.pads[0] = None;
        c.load_state(&s).unwrap();
        assert_eq!(c.saturn.bus.smpc.pads[0], Some(pad.buttons), "the controller as the host holds it");
        assert!(!c.backup_dirty(), "nothing written yet");
        write_backup(&mut c, 0x2000, 9);
        c.reset().unwrap();
        assert_eq!(c.frame_count(), 0, "a fresh boot");
        assert_eq!(c.saturn.bus.smpc.pads[0], Some(pad.buttons));
        assert_eq!(c.backup()[0x2000], 9, "the backup RAM stays across a power cycle");
        assert!(c.backup_dirty(), "and is still owed to its file");
        assert!(!c.poll_backup() && c.backup_dirty(), "the reset is no new change, and a poll does not take it");
        write_backup(&mut c, 0x2100, 4);
        assert!(c.poll_backup(), "a change since the last poll");
        assert!(!c.poll_backup() && c.backup_dirty(), "seen once, still owed");
        assert_eq!(c.take_backup().map(|d| d[0x2000]), Some(9));
        assert_eq!(c.take_backup(), None, "taken once");
        assert!(!c.backup_dirty());
        c.insert_backup(&vec![3u8; crate::bup::BUP_LEN]);
        assert!(!c.backup_dirty() && !c.poll_backup(), "inserting the file's data is not a change");
        assert_eq!(c.saturn.bus.backup[1], 3);
    }

    #[test]
    fn pads_follow_the_plugs_and_the_types() {
        use crate::input::PadType;
        let mut c = console();
        assert!(c.saturn.bus.smpc.pads[0].is_some() && c.saturn.bus.smpc.pads[1].is_none(), "port 1 has a pad");
        let mut ctl = Controllers { connected: 0b11, types: [PadType::Saturn, PadType::ThreeD], ..Controllers::default() };
        ctl.pads[1] = PadIn { buttons: crate::input::B, stick: (-127, 127), trigger: 200 };
        c.set_controllers(ctl);
        let smpc = &c.saturn.bus.smpc;
        assert_eq!((smpc.pads[0], smpc.analog[0]), (Some(0), None), "a Saturn pad has no axes");
        assert_eq!((smpc.pads[1], smpc.analog[1]), (Some(crate::input::B), Some([1, 255, 200])), "the analog device's axes");
        c.set_controllers(Controllers { types: [PadType::None, PadType::ThreeD], connected: 0b01, ..ctl });
        let smpc = &c.saturn.bus.smpc;
        assert!(smpc.pads.iter().all(Option::is_none) && smpc.analog.iter().all(Option::is_none), "both unplugged");
    }

    #[test]
    fn audio_has_the_emulated_length() {
        let mut c = console();
        let mut out = Vec::new();
        for _ in 0..60 {
            c.run_frame();
            c.drain_audio(&mut out);
        }
        let want = 60.0 * crate::config::FIELD_SECS * crate::config::AUDIO_RATE as f64;
        assert!((out.len() as f64 - want).abs() <= 1.0, "{} vs {want}", out.len());
    }

    #[test]
    fn the_region_sets_the_area_code_at_boot() {
        let dir = temp_dir("region");
        let rom = disc_in(&dir, "vdp2test.cue");
        assert_eq!(Console::open(&rom).unwrap().saturn.bus.smpc.area, 4, "JTUE: the core takes U");
        for (r, area) in [(Region::J, 1), (Region::U, 4), (Region::E, 0xC)] {
            let mut c = Console::open_with(&rom, Options { region: r, ..Options::standard() }).unwrap();
            assert_eq!(c.saturn.bus.smpc.area, area, "{r:?}");
            c.run_frame();
            c.reset().unwrap();
            assert_eq!(c.saturn.bus.smpc.area, area, "{r:?}: and again at a reset");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// The render worker and the slice change mid-game: the field count and the picture carry on.
    #[test]
    fn the_options_change_mid_game() {
        let mut c = console();
        for _ in 0..35 {
            c.run_frame();
        }
        let at = (c.frame_count(), c.frame().0.to_vec());
        c.set_options(Options { worker: false, slice: Some(0), ..Options::standard() });
        assert_eq!(c.saturn.sync, peach_core::Sync::Exact);
        c.set_options(Options::standard());
        assert_eq!((c.frame_count(), c.frame().0.to_vec()), at, "back on the worker, through a state");
        let mut other = console();
        for _ in 0..40 {
            other.run_frame();
        }
        for _ in 0..5 {
            c.run_frame();
        }
        assert_eq!(c.frame().0, other.frame().0, "the same pictures either way");
    }

    #[test]
    fn colours_names_and_versions() {
        assert_eq!(bgr555(0xFF0000), 0x001F);
        assert_eq!(bgr555(0x0000FF), 0x7C00);
        assert_eq!((save_name("bup"), save_name("")), ("Backup RAM", "no save"));
        assert_eq!((version_byte("V1.000"), version_byte("V1.002"), version_byte("")), (0, 2, 0));
        assert_eq!(Region::ALL.map(Region::area), [None, Some(1), Some(4), Some(0xC)]);
    }

    #[test]
    fn slot_format_is_pech_and_resume_is_slot_9() {
        assert_eq!(&PEACH_SLOTS.magic, b"PECH");
        assert_eq!((PEACH_SLOTS.frame_w, PEACH_SLOTS.frame_h), (256, 192));
        assert!(RESUME_SLOT as usize > crate::slots::SLOTS, "outside the eight slots");
        let p = slot_path(Path::new("C:/Games/Panzer Dragoon Saga (USA).m3u"), RESUME_SLOT);
        assert_eq!(p, PathBuf::from("C:/Games/Panzer Dragoon Saga (USA).s9.state"), "a playlist's stem");
        let p = slot_path(Path::new("C:/Games/Daytona USA (USA).cue"), 3);
        assert_eq!(p, PathBuf::from("C:/Games/Daytona USA (USA).s3.state"));
    }

    #[test]
    fn title_capture_and_cover_are_named_by_the_stem() {
        let dir = temp_dir("capture");
        let rom = disc_in(&dir, "VDP2 Test (World).cue");
        let captures = dir.join("cache").join("captures");
        let capture = captures.join("title.png");
        let art = SaturnPlatform { capture_frames: 30 }.capture_title(&rom, &capture).expect("title capture");
        assert_eq!((art.w, art.h), (PIC_W, PIC_H));
        crate::library::capture::write_cover(&captures, &rom, &capture);
        assert!(crate::library::capture::cover_path(&captures, &rom).is_file(), "the cover");
        let _ = fs::remove_dir_all(&dir);
    }
}
