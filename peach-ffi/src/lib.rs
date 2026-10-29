//! Peach's C ABI for the Fruit Basket mobile apps: `fb_peach_*`, CORE-ABI (`..\ios\docs\CORE-ABI.md`)
//! v1.0 and v1.1, the parts of v1.3 a disc console uses, and Peach's additive v1.8 (frozen
//! 2026-10-21 in `docs/ffi-v1.8.md`, which is the specification of every call here): discs read
//! through `FbFile` callbacks (CUE, CHD or ISO, told by content), a disc swap within one set, the
//! six-button pad and the analog device, the console's backup RAM, the SMPC's clock, the region,
//! identity calls and a core-less probe, and `FB_ERR_IO`. Nothing of v1.2, v1.4, v1.5, v1.6 or
//! v1.7's calls. This crate is an rlib; each app's one native library links it. Never add frontend
//! dependencies here: it must build for aarch64-apple-ios(-sim) and aarch64-linux-android.
//!
//! Every function accepts a NULL core and returns an error or zero. No panic crosses the
//! boundary: each body runs under `catch_unwind`, and a panic poisons the core, so every later
//! call returns `FB_ERR_PANIC` or zero until `fb_peach_destroy`. (House code: Fig's `fig-ffi`
//! for the shape, Orange's `orange-ffi` for the callback reader, `put_str` and the probe; MIT.)
//!
//! The picture is VDP2's last field at the display mode's own size, copied once per field into a
//! 704 x 480 RGBA buffer whose pointer never moves, tightly packed at its current size. Sound is
//! the SCSP's 44.1 kHz, resampled to 48 kHz (Catmull-Rom) and paced exactly by emulated time.
//!
//! # Safety
//!
//! The functions are `unsafe` because they take raw pointers. Every pointer must be NULL or valid
//! for the documented length for the duration of the call; a core must come from
//! `fb_peach_create_disc`, not yet destroyed, and be used from one thread at a time. A state
//! buffer goes back through `fb_peach_buffer_free` with the length it was returned with. An
//! `FbFile`'s `ctx` and `read` must stay valid while the core holds that disc (v1.3).

#![allow(clippy::missing_safety_doc)] // the shared contract above covers every function

use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_void};
use std::io::{self, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use peach_core::{Saturn, Tv};
use peach_core::disc::{DATA, Disc, DiscError, LEAD_IN, SectorSource, cue, ip};
use peach_core::smpc::pad;

pub const ABI_VERSION: u32 = 1;
/// The minor CORE-ABI version Peach implements (v1.8).
pub const ABI_MINOR: u32 = 8;
/// The core's version string.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// What `fb_peach_audio_read` produces.
pub const SAMPLE_RATE: u32 = 48_000;
/// The SCSP's rate.
const SCSP_RATE: u64 = 44_100;
/// The audio ring keeps at most this many stereo frames (200 ms); older ones are dropped.
pub const AUDIO_CAP: usize = SAMPLE_RATE as usize / 5;
/// The base picture and the largest one (704 x 480: the hi-res modes, interlaced).
pub const BASE_WIDTH: u32 = 320;
pub const BASE_HEIGHT: u32 = 224;
pub const MAX_WIDTH: u32 = 704;
pub const MAX_HEIGHT: u32 = 480;
pub const MAX_FRAME_BYTES: usize = (MAX_WIDTH * MAX_HEIGHT * 4) as usize;
/// One 263-line field at 26 874 100 Hz over 427 x 4 cycles a line (the 320 mode), reduced.
pub const FPS: (u32, u32) = (6_718_525, 112_301);
/// The console's internal backup RAM: the 64 KB window's odd bytes.
pub const BACKUP_BYTES: usize = 32768;
/// Fields the tray stays open on a swap (v1.3).
pub const SWAP_FIELDS: u32 = 60;
/// The largest CUE sheet read as text.
const SHEET_LIMIT: u64 = 64 << 10;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FbStatus {
    Ok = 0,
    ErrArg = 1,
    ErrRom = 2,
    ErrBios = 3,
    ErrState = 4,
    ErrSave = 5,
    ErrPanic = 6,
    /// v1.8: the disc could not be read (a failing or short read inside a file, a file the CUE
    /// names not given, a damaged CHD or one past DISC-PROBE's caps).
    ErrIo = 7,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FbInfo {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub sample_rate: u32,
    pub ports: u32,
}

/// CORE-ABI v1.1 `FbDisplayFlags`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FbDisplayFlags {
    DisplayVariableSize = 1 << 0,
}

/// v1.3. In `FbDisplay.flags`: every frame fills a 4:3 picture, whatever its size.
pub const FB_DISPLAY_ASPECT_4_3: u32 = 2;

/// CORE-ABI v1.1 `FbDisplay`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FbDisplay {
    pub base_width: u32,
    pub base_height: u32,
    pub max_width: u32,
    pub max_height: u32,
    pub tv_par_num: u32,
    pub tv_par_den: u32,
    pub flags: u32,
}

/// v1.3: what is plugged into a port. On the Saturn, 2 ("the system's analog pad") is the
/// analog device of SMPC Table 3.11 (ID 15h).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FbPadKind {
    PadNone = 0,
    PadDigital = 1,
    PadDualshock = 2,
}

/// v1.3 `FbFile`: one file of a disc image, read through the app's callback.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FbFile {
    /// UTF-8 file name without directories, as a CUE's FILE line names it.
    pub name: *const c_char,
    /// Bytes.
    pub size: u64,
    /// The app's handle.
    pub ctx: *mut c_void,
    /// Reads `len` bytes at `offset` into `buf`; returns the bytes read (fewer only at the end
    /// of the file), or a negative value on an I/O error.
    pub read: Option<ReadFn>,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<FbFile>() == 32);

pub type ReadFn = unsafe extern "C" fn(*mut c_void, u64, *mut u8, usize) -> i64;

// ---- the app's files -------------------------------------------------------------------------

/// One file's callback, with its size.
#[derive(Clone, Copy)]
struct Callback {
    ctx: *mut c_void,
    read: ReadFn,
    size: u64,
}

impl Callback {
    /// Fills `buf` from `offset`. A failure (`< 0`, too many bytes, or short for a range inside
    /// the file) sets `failed` and is an error; a short read at the end of the file is v1.3's
    /// legal "less at EOF": the bytes past it read as zeros (missing sectors, never an error).
    fn fill(&self, offset: u64, buf: &mut [u8], failed: &AtomicBool) -> Result<(), DiscError> {
        let n = unsafe { (self.read)(self.ctx, offset, buf.as_mut_ptr(), buf.len()) };
        if n < 0 || n as usize > buf.len() {
            failed.store(true, Ordering::Relaxed);
            return Err(DiscError::Io(format!("read of {} at {offset} gave {n}", buf.len())));
        }
        let n = n as usize;
        if n < buf.len() {
            if offset + buf.len() as u64 <= self.size {
                failed.store(true, Ordering::Relaxed);
                return Err(DiscError::Io(format!("short read of {} at {offset}: {n}", buf.len())));
            }
            buf[n..].fill(0);
        }
        Ok(())
    }
}

/// The disc's files as the core reads them. A failed read is a disc read error to the game
/// (the drive skips the sector); it never panics.
struct CallbackSource {
    files: Vec<Callback>,
    failed: Arc<AtomicBool>,
}

// SAFETY: the core is driven from one thread at a time (CORE-ABI), and the callbacks are only
// called from inside an fb_peach_ call, on the thread that made it; the app keeps ctx valid while
// the core holds the disc. `Send` is only needed because `SectorSource` requires it.
unsafe impl Send for CallbackSource {}

impl SectorSource for CallbackSource {
    fn read_at(&mut self, file: usize, offset: u64, buf: &mut [u8]) -> Result<(), DiscError> {
        let cb = self.files.get(file).ok_or_else(|| DiscError::Io(format!("no file {file}")))?;
        cb.fill(offset, buf, &self.failed)
    }
}

/// An `FbFile` as a seekable reader (for the CHD decoder and the sheet's text).
struct CallbackReader {
    cb: Callback,
    pos: u64,
    failed: Arc<AtomicBool>,
}

// SAFETY: as CallbackSource.
unsafe impl Send for CallbackReader {}

impl Read for CallbackReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let len = buf.len().min(self.cb.size.saturating_sub(self.pos) as usize);
        if len == 0 {
            return Ok(0);
        }
        self.cb.fill(self.pos, &mut buf[..len], &self.failed).map_err(|e| io::Error::other(e.to_string()))?;
        self.pos += len as u64;
        Ok(len)
    }
}

impl Seek for CallbackReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let p = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.cb.size.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = p.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.pos)
    }
}

/// The files of one call: names and callbacks, sharing one failure flag.
struct Files {
    list: Vec<(String, Callback)>,
    failed: Arc<AtomicBool>,
}

impl Files {
    /// `ErrArg` for a NULL array, an empty one, or a file without a read callback or a name.
    unsafe fn new(files: *const FbFile, count: usize) -> Result<Files, FbStatus> {
        if files.is_null() || count == 0 {
            return Err(FbStatus::ErrArg);
        }
        let all = unsafe { std::slice::from_raw_parts(files, count) };
        let mut list = Vec::with_capacity(count);
        for f in all {
            let read = f.read.ok_or(FbStatus::ErrArg)?;
            if f.name.is_null() {
                return Err(FbStatus::ErrArg);
            }
            let name = unsafe { CStr::from_ptr(f.name) }.to_string_lossy().into_owned();
            list.push((name, Callback { ctx: f.ctx, read, size: f.size }));
        }
        Ok(Files { list, failed: Arc::new(AtomicBool::new(false)) })
    }

    fn reader(&self, i: usize) -> CallbackReader {
        CallbackReader { cb: self.list[i].1, pos: 0, failed: self.failed.clone() }
    }

    fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// files[0]'s first `n` bytes (fewer when it is shorter).
    fn head(&self, n: usize) -> Result<Vec<u8>, FbStatus> {
        let mut r = self.reader(0);
        let mut b = vec![0u8; n.min(self.list[0].1.size as usize)];
        r.read_exact(&mut b).map_err(|_| FbStatus::ErrIo)?;
        Ok(b)
    }
}

/// A sheet's text: printable ASCII, tabs and line ends only (a UTF-8 BOM allowed), with a FILE line.
fn sheet_text(b: &[u8]) -> Option<String> {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    if b.is_empty() || !b.iter().all(|&c| c == b'\t' || c == b'\r' || c == b'\n' || (0x20..0x7F).contains(&c)) {
        return None;
    }
    let text = String::from_utf8_lossy(b).into_owned();
    text.lines().any(|l| l.trim_start().get(..4).is_some_and(|w| w.eq_ignore_ascii_case("FILE"))).then_some(text)
}

/// Opens the disc `files` describe, by content: a CHD (its magic), a CUE (a text sheet with FILE
/// lines; its files matched against files[1..] by name, ASCII case-insensitive, no directories),
/// else a 2048-byte ISO. `ErrIo` when it can't be read, `ErrRom` when it isn't a Saturn disc.
fn open_disc(files: &Files) -> Result<(Disc, DiscInfo), FbStatus> {
    let head = files.head(16)?;
    let mut disc = if head.starts_with(peach_chd::MAGIC) {
        peach_chd::open_chd_reader(files.reader(0)).map_err(|_| FbStatus::ErrIo)?
    } else if let Some(text) = (files.list[0].1.size <= SHEET_LIMIT).then(|| files.head(SHEET_LIMIT as usize)).transpose()?.and_then(|b| sheet_text(&b)) {
        let mut order = Vec::new();
        let sheet = cue::parse(&text, |name| {
            let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
            match files.list.iter().skip(1).position(|(n, _)| n.eq_ignore_ascii_case(base)) {
                Some(i) => {
                    order.push(files.list[i + 1].1);
                    Ok(files.list[i + 1].1.size)
                }
                None => {
                    files.failed.store(true, Ordering::Relaxed);
                    Err(DiscError::NotFound(name.to_string()))
                }
            }
        })
        .map_err(|_| if files.failed() { FbStatus::ErrIo } else { FbStatus::ErrRom })?;
        Disc::new(sheet.tracks, Box::new(CallbackSource { files: order, failed: files.failed.clone() }))
    } else {
        let f = files.list[0].1;
        Disc::from_iso(f.size, Box::new(CallbackSource { files: vec![f], failed: files.failed.clone() }))
    };
    let mut sector = [0u8; DATA];
    if disc.read_data(LEAD_IN, &mut sector).is_err() {
        return Err(if files.failed() { FbStatus::ErrIo } else { FbStatus::ErrRom });
    }
    let info = DiscInfo::from_header(sector[..ip::HEADER].try_into().unwrap()).ok_or(FbStatus::ErrRom)?;
    Ok((disc, info))
}

// ---- identity --------------------------------------------------------------------------------

/// What the apps learn of a disc from its IP.BIN header (docs/ffi-v1.8.md rule (a), `disc_id`,
/// `title`, `probe`, rule (g)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscInfo {
    pub game_id: String,
    pub disc_id: String,
    pub title: String,
    /// 1 U, 2 J, 4 T, 8 E.
    pub areas: u32,
    /// For rule (g): the maker ID, and the y of "CD-x/y".
    pub maker: Vec<u8>,
    pub set_size: Option<u32>,
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// A field's bytes without the trailing spaces and NULs.
fn trimmed(b: &[u8]) -> &[u8] {
    let end = b.iter().rposition(|&c| c != b' ' && c != 0).map_or(0, |i| i + 1);
    &b[..end]
}

/// Rule (a): IP.BIN's product number, lower case, every other character as `-`, runs folded,
/// ends trimmed, at most 32 bytes; an empty or unusable one `ss-<FNV-1a 64 of the header, 16 hex>`.
pub fn game_id(product: &[u8], header: &[u8]) -> String {
    let mut id = String::new();
    for &c in product {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            id.push(c as char);
        } else if !id.ends_with('-') {
            id.push('-');
        }
    }
    let id = id.trim_matches('-');
    if !id.is_empty() {
        return id.chars().take(32).collect::<String>().trim_end_matches('-').to_string();
    }
    format!("ss-{:016x}", fnv1a(header))
}

/// The x and y of the device information "CD-x/y" (ST-040, 38H), each 1 or 2 digits.
fn cd_x_y(device: &[u8]) -> Option<(u32, u32)> {
    let s = std::str::from_utf8(trimmed(device)).ok()?;
    let (x, y) = s.strip_prefix("CD-")?.split_once('/')?;
    let num = |t: &str| (!t.is_empty() && t.len() <= 2 && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse().ok()).flatten();
    Some((num(x)?, num(y)?))
}

/// The four digits of "Vn.nnn" (ST-040, 2AH), or "0000".
fn version_digits(v: &[u8]) -> String {
    match trimmed(v) {
        [b'V', a, b'.', b, c, d] if [a, b, c, d].iter().all(|x| x.is_ascii_digit()) => [*a, *b, *c, *d].iter().map(|&x| x as char).collect(),
        _ => "0000".into(),
    }
}

impl DiscInfo {
    /// None unless the header starts with the hardware ID `SEGA SEGASATURN `.
    pub fn from_header(h: &[u8; ip::HEADER]) -> Option<DiscInfo> {
        if &h[..16] != ip::HARDWARE_ID {
            return None;
        }
        let game_id = game_id(trimmed(&h[0x20..0x2A]), h);
        let xy = cd_x_y(&h[0x38..0x40]);
        let disc_id = format!("{game_id}-{}-v{}", xy.map_or(0, |p| p.0), version_digits(&h[0x2A..0x30]));
        // always valid UTF-8: a byte outside printable ASCII becomes U+FFFD
        let title = trimmed(&h[0x60..0xD0]).iter().map(|&c| if (0x20..0x7F).contains(&c) { c as char } else { '\u{FFFD}' }).collect::<String>();
        let title = title.trim().to_string();
        let areas = [(b'U', 1), (b'J', 2), (b'T', 4), (b'E', 8)].iter().filter(|(c, _)| h[0x40..0x4A].contains(c)).map(|(_, b)| b).sum();
        Some(DiscInfo { game_id, disc_id, title, areas, maker: trimmed(&h[0x10..0x20]).to_vec(), set_size: xy.map(|p| p.1) })
    }

    /// Rule (g): `other` is of this disc's set: the same maker ID and, where both device fields
    /// read as "CD-x/y", the same y.
    pub fn same_set(&self, other: &DiscInfo) -> bool {
        self.maker == other.maker && !matches!((self.set_size, other.set_size), (Some(a), Some(b)) if a != b)
    }
}

// ---- input -----------------------------------------------------------------------------------

/// A CORE-ABI mask bit and the Saturn pad's bit it drives (docs/ffi-v1.8.md, Plum's six-face
/// layout by position): A B C = west, south, east; X Y Z = left bumper, north, right bumper;
/// L, R = the triggers (bits 12, 13). Select (bit 2) and bits 14-20 are ignored.
const MASK_TO_PAD: [(u32, u16); 13] = [
    (11, pad::A),
    (1, pad::B),
    (0, pad::C),
    (9, pad::X),
    (10, pad::Y),
    (8, pad::Z),
    (12, pad::L),
    (13, pad::R),
    (3, pad::START),
    (4, pad::RIGHT),
    (5, pad::LEFT),
    (6, pad::UP),
    (7, pad::DOWN),
];

/// The pad's held buttons for a CORE-ABI mask.
pub fn pad_buttons(mask: u32) -> u16 {
    MASK_TO_PAD.iter().filter(|(b, _)| mask & (1 << b) != 0).fold(0, |p, &(_, bit)| p | bit)
}

/// A stick axis (-32768..32767, 0 = centre) as the device's byte, 128 at rest.
pub fn axis_byte(v: i16) -> u8 {
    ((v >> 8) + 128) as u8
}

/// The analog device's X, Y and Z (Table 3.11): LX, LY; Z from axis 5 (0 released .. 32767
/// fully down, as 0..255), fully down whenever bit 13 is held with axis 5 at 0 (a trigger with
/// no analog).
pub fn analog_bytes(axes: &[i16; 6], mask: u32) -> [u8; 3] {
    let z = if mask & 1 << 13 != 0 && axes[5] == 0 { 255 } else { (axes[5].max(0) as u32 * 255 / 32767) as u8 };
    [axis_byte(axes[0]), axis_byte(axes[1]), z]
}

// ---- the core --------------------------------------------------------------------------------

/// The SMPC area code of a v1.8 region (1 U, 2 J, 3 T, 4 E), and back.
fn area_code(region: u32) -> Option<u8> {
    match region {
        1 => Some(0x4),
        2 => Some(0x1),
        3 => Some(0x2),
        4 => Some(0xC),
        _ => None,
    }
}

fn region_of(area: u8) -> u32 {
    match area {
        0x4 => 1,
        0x1 => 2,
        0x2 => 3,
        0xC => 4,
        _ => 0,
    }
}

/// The tray during a swap.
enum Tray {
    Closed,
    /// Open with no disc waiting (a `count` 0 `set_disc`).
    Open,
    /// Open, closing on `disc` after `fields` more fields.
    Swapping { disc: Disc, fields: u32 },
}

/// One emulated Saturn behind an opaque `FbCore*`.
pub struct FbCore {
    saturn: Saturn,
    poisoned: Cell<bool>,
    /// The disc in the tray (also the one waiting during a swap); None when the tray is empty.
    disc: Option<DiscInfo>,
    /// The last disc that was in: identity with the tray empty, and the set for rule (g).
    last: DiscInfo,
    tray: Tray,
    /// RGBA8888, allocated once at 704 x 480; the field at `frame` size, tightly packed.
    rgba: Vec<u8>,
    frame: (u32, u32),
    audio: VecDeque<[i16; 2]>,
    /// 48 kHz frames made since the machine started; SCSP frames received since then, and the
    /// ones the resampler still needs (`in_base` the index of the first).
    made: u64,
    received: u64,
    input: VecDeque<[i16; 2]>,
    in_base: u64,
    /// The backup RAM's data as the app last saw it, and whether the game changed it since.
    backup_seen: Vec<u8>,
    backup_dirty: Cell<bool>,
    // Host inputs, re-applied after reset and state load.
    masks: [u32; 2],
    kinds: [FbPadKind; 2],
    axes: [[i16; 6]; 2],
    /// The region setting (0 = the disc's), applied at power-on.
    region: u32,
}

fn backup_data(s: &Saturn) -> Vec<u8> {
    s.bus.backup.iter().skip(1).step_by(2).copied().collect()
}

impl FbCore {
    fn new(saturn: Saturn, info: DiscInfo) -> FbCore {
        let mut core = FbCore {
            backup_seen: backup_data(&saturn),
            saturn,
            poisoned: Cell::new(false),
            disc: Some(info.clone()),
            last: info,
            tray: Tray::Closed,
            rgba: vec![0; MAX_FRAME_BYTES],
            frame: (0, 0),
            audio: VecDeque::with_capacity(AUDIO_CAP),
            made: 0,
            received: 0,
            input: VecDeque::with_capacity(4096),
            in_base: 0,
            backup_dirty: Cell::new(false),
            masks: [0; 2],
            kinds: [FbPadKind::PadDigital, FbPadKind::PadNone],
            axes: [[0; 6]; 2],
            region: 0,
        };
        core.apply_host_inputs();
        core.convert_frame();
        core
    }

    /// Hands the app's pads, buttons and axes to the SMPC.
    fn apply_host_inputs(&mut self) {
        let smpc = &mut self.saturn.bus.smpc;
        for p in 0..2 {
            let plugged = self.kinds[p] != FbPadKind::PadNone;
            smpc.pads[p] = plugged.then(|| pad_buttons(self.masks[p]));
            smpc.analog[p] = (self.kinds[p] == FbPadKind::PadDualshock).then(|| analog_bytes(&self.axes[p], self.masks[p]));
        }
    }

    fn convert_frame(&mut self) {
        let p = self.saturn.shown();
        let (w, h) = (p.width.min(MAX_WIDTH), p.height.min(MAX_HEIGHT));
        let n = (w * h * 4) as usize;
        if p.width == w {
            self.rgba[..n].copy_from_slice(&p.rgba[..n]);
        } else {
            for y in 0..h as usize {
                let (src, dst) = (y * p.width as usize * 4, y * w as usize * 4);
                self.rgba[dst..dst + w as usize * 4].copy_from_slice(&p.rgba[src..src + w as usize * 4]);
            }
        }
        self.frame = (w, h);
    }

    fn restart_sound(&mut self) {
        self.audio.clear();
        self.input.clear();
        self.made = 0;
        self.received = 0;
        self.in_base = 0;
    }

    fn run_frame(&mut self) {
        self.saturn.run_frame();
        if let Tray::Swapping { fields, .. } = &mut self.tray {
            *fields = fields.saturating_sub(1);
            if *fields == 0
                && let Tray::Swapping { disc, .. } = std::mem::replace(&mut self.tray, Tray::Closed)
            {
                self.saturn.close_tray(Some(disc));
            }
        }
        let played = self.saturn.drain_audio();
        self.received += played.len() as u64;
        self.input.extend(played);
        let target = self.received * SAMPLE_RATE as u64 / SCSP_RATE;
        while self.made < target {
            let f = self.resample(self.made);
            self.audio.push_back(f);
            self.made += 1;
        }
        // keep the inputs the next output can use
        let keep_from = (self.made * SCSP_RATE / SAMPLE_RATE as u64).saturating_sub(4);
        while self.in_base < keep_from && !self.input.is_empty() {
            self.input.pop_front();
            self.in_base += 1;
        }
        let excess = self.audio.len().saturating_sub(AUDIO_CAP);
        self.audio.drain(..excess);
        let now = backup_data(&self.saturn);
        if now != self.backup_seen {
            self.backup_seen = now;
            self.backup_dirty.set(true);
        }
        self.convert_frame();
    }

    /// 48 kHz frame `k`: at input time k * 147/160, two samples late so its four neighbours have
    /// all been made (Catmull-Rom; Fig's resampler, house code).
    fn resample(&self, k: u64) -> [i16; 2] {
        const T: i64 = 160;
        let pos = k * 147;
        let p = (pos / 160) as i64;
        let t = (pos % 160) as i64;
        let at = |i: i64| -> [i16; 2] {
            let j = i - self.in_base as i64;
            if j < 0 { [0, 0] } else { self.input.get(j as usize).copied().unwrap_or([0, 0]) }
        };
        let (x0, x1, x2, x3) = (at(p - 3), at(p - 2), at(p - 1), at(p));
        let mut out = [0i16; 2];
        for c in 0..2 {
            let (a, b, d, e) = (x0[c] as i64, x1[c] as i64, x2[c] as i64, x3[c] as i64);
            let poly = (d - a) * T * T + t * ((2 * a - 5 * b + 4 * d - e) * T + t * (3 * (b - d) + e - a));
            out[c] = (b + t * poly / (2 * T * T * T)).clamp(-0x8000, 0x7FFF) as i16;
        }
        out
    }

    /// Power-on with the same disc: the backup RAM, the clock, the region and the host inputs stay.
    fn reset(&mut self) {
        let backup = self.saturn.bus.backup.clone();
        let clock = self.saturn.rtc_seconds();
        // a disc waiting in a swap goes in; an open tray stays empty
        let disc = match std::mem::replace(&mut self.tray, Tray::Closed) {
            Tray::Swapping { disc, .. } => Some(disc),
            Tray::Open => None,
            Tray::Closed => self.saturn.open_tray(),
        };
        let mut fresh = match disc.map(|d| Saturn::with_disc_tv(d, Some(Tv::Ntsc))) {
            Some(Ok(s)) => s,
            // the disc read at create; a boot that now fails leaves the machine parked in the BIOS
            Some(Err(_)) | None => {
                if self.disc.is_none() {
                    self.tray = Tray::Open;
                }
                Saturn::empty()
            }
        };
        fresh.bus.backup = backup;
        fresh.bus.smpc.rtc_base = clock;
        if let Some(area) = area_code(self.region) {
            fresh.bus.smpc.area = area;
        }
        self.saturn = fresh;
        self.restart_sound();
        self.apply_host_inputs();
        self.convert_frame();
    }

    fn info(&self) -> FbInfo {
        FbInfo { width: BASE_WIDTH, height: BASE_HEIGHT, fps_num: FPS.0, fps_den: FPS.1, sample_rate: SAMPLE_RATE, ports: 2 }
    }

    fn display(&self) -> FbDisplay {
        FbDisplay {
            base_width: BASE_WIDTH,
            base_height: BASE_HEIGHT,
            max_width: MAX_WIDTH,
            max_height: MAX_HEIGHT,
            tv_par_num: 1,
            tv_par_den: 1,
            flags: FbDisplayFlags::DisplayVariableSize as u32 | FB_DISPLAY_ASPECT_4_3,
        }
    }

    fn set_disc(&mut self, files: Option<Files>) -> FbStatus {
        let Some(files) = files else {
            if matches!(self.tray, Tray::Closed) {
                drop(self.saturn.open_tray());
            }
            self.tray = Tray::Open;
            self.disc = None;
            return FbStatus::Ok;
        };
        let (disc, info) = match open_disc(&files) {
            Ok(d) => d,
            Err(e) => return e,
        };
        if !self.last.same_set(&info) {
            return FbStatus::ErrRom;
        }
        match std::mem::replace(&mut self.tray, Tray::Closed) {
            Tray::Closed => {
                drop(self.saturn.open_tray());
                self.tray = Tray::Swapping { disc, fields: SWAP_FIELDS };
            }
            // during the hold the new disc replaces the waiting one, the hold running on
            Tray::Swapping { fields, .. } => self.tray = Tray::Swapping { disc, fields },
            // after a count-0 open it closes at once
            Tray::Open => self.saturn.close_tray(Some(disc)),
        }
        self.disc = Some(info.clone());
        self.last = info;
        FbStatus::Ok
    }

    fn state_save(&mut self) -> Vec<u8> {
        // the backup RAM is never in a state (rule (e)): saved as zeros, the live RAM put back
        let zeros = vec![0; self.saturn.bus.backup.len()].into_boxed_slice();
        let backup = std::mem::replace(&mut self.saturn.bus.backup, zeros);
        let out = self.saturn.save_state();
        self.saturn.bus.backup = backup;
        out
    }

    fn load_state(&mut self, data: &[u8]) -> FbStatus {
        let backup = self.saturn.bus.backup.clone();
        if self.saturn.load_state(data).is_err() {
            return FbStatus::ErrState;
        }
        self.saturn.bus.backup = backup;
        // audio queued before the load belongs to the old timeline
        self.restart_sound();
        self.apply_host_inputs();
        self.convert_frame();
        FbStatus::Ok
    }

    fn identity(&self) -> &DiscInfo {
        self.disc.as_ref().unwrap_or(&self.last)
    }
}

/// The machine behind a core, for this crate's tests (not part of the C ABI).
#[doc(hidden)]
pub fn machine(core: &FbCore) -> &Saturn {
    &core.saturn
}

/// The machine behind a core, mutable, for this crate's tests (not part of the C ABI).
#[doc(hidden)]
pub fn machine_mut(core: &mut FbCore) -> &mut Saturn {
    &mut core.saturn
}

// ---- the boundary ----------------------------------------------------------------------------

unsafe fn with_ref<T>(core: *const FbCore, dead: T, f: impl FnOnce(&FbCore) -> T) -> T {
    let Some(c) = (unsafe { core.as_ref() }) else { return dead };
    if c.poisoned.get() {
        return dead;
    }
    match catch_unwind(AssertUnwindSafe(|| f(c))) {
        Ok(v) => v,
        Err(_) => {
            c.poisoned.set(true);
            dead
        }
    }
}

unsafe fn with_mut<T>(core: *mut FbCore, dead: T, f: impl FnOnce(&mut FbCore) -> T) -> T {
    let Some(c) = (unsafe { core.as_mut() }) else { return dead };
    if c.poisoned.get() {
        return dead;
    }
    match catch_unwind(AssertUnwindSafe(|| f(&mut *c))) {
        Ok(v) => v,
        Err(_) => {
            c.poisoned.set(true);
            dead
        }
    }
}

/// The status for a call on `core` that cannot run: NULL is a bad argument, poisoned a panic.
unsafe fn dead_status(core: *const FbCore) -> FbStatus {
    if core.is_null() { FbStatus::ErrArg } else { FbStatus::ErrPanic }
}

/// The status for a bad argument: `FB_ERR_ARG`, or `FB_ERR_PANIC` if the core is poisoned.
unsafe fn bad_arg(core: *const FbCore) -> FbStatus {
    match unsafe { core.as_ref() } {
        Some(c) if c.poisoned.get() => FbStatus::ErrPanic,
        _ => FbStatus::ErrArg,
    }
}

fn give(core: Option<FbCore>, status: FbStatus, out: *mut FbStatus) -> *mut FbCore {
    let (ptr, status) = match core {
        Some(c) => (Box::into_raw(Box::new(c)), FbStatus::Ok),
        None => (std::ptr::null_mut(), status),
    };
    if let Some(out) = unsafe { out.as_mut() } {
        *out = status;
    }
    ptr
}

/// snprintf style: writes at most `cap - 1` bytes and a NUL (never splitting a UTF-8
/// character), returns the full length. `out` may be NULL when `cap` is 0.
unsafe fn put_str(s: &str, out: *mut c_char, cap: usize) -> usize {
    if !out.is_null() && cap > 0 {
        let mut n = s.len().min(cap - 1);
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        let dst = unsafe { std::slice::from_raw_parts_mut(out.cast::<u8>(), cap) };
        dst[..n].copy_from_slice(&s.as_bytes()[..n]);
        dst[n] = 0;
    }
    s.len()
}

#[unsafe(no_mangle)]
pub extern "C" fn fb_peach_abi_version() -> u32 {
    ABI_VERSION
}

/// 8.
#[unsafe(no_mangle)]
pub extern "C" fn fb_peach_abi_minor() -> u32 {
    ABI_MINOR
}

/// Always NULL and `FB_ERR_ROM`: the Saturn has no executable to direct-boot; every game is a
/// disc (`fb_peach_create_disc`). `bios` is never read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_create(_rom: *const u8, _rom_len: usize, _bios: *const u8, _bios_len: usize, out: *mut FbStatus) -> *mut FbCore {
    give(None, FbStatus::ErrRom, out)
}

/// v1.3/v1.8. A core from a disc's files: files[0] is a CUE (the other files are the ones it
/// names), a CHD or a 2048-byte ISO, told by content. NULL and `FB_ERR_ROM` for a readable image
/// that is not a Saturn disc, `FB_ERR_IO` for one that cannot be read, `FB_ERR_ARG` for bad files.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_create_disc(files: *const FbFile, count: usize, out: *mut FbStatus) -> *mut FbCore {
    let files = match unsafe { Files::new(files, count) } {
        Ok(f) => f,
        Err(e) => return give(None, e, out),
    };
    let core = catch_unwind(AssertUnwindSafe(|| {
        let (disc, info) = open_disc(&files)?;
        // v1.8 is NTSC whatever the disc's area (docs/ffi-v1.8.md); a PAL machine through the ABI
        // waits on a new revision
        let saturn = Saturn::with_disc_tv(disc, Some(Tv::Ntsc)).map_err(|_| if files.failed() { FbStatus::ErrIo } else { FbStatus::ErrRom })?;
        Ok(FbCore::new(saturn, info))
    }));
    match core {
        Ok(Ok(c)) => give(Some(c), FbStatus::Ok, out),
        Ok(Err(e)) => give(None, e, out),
        Err(_) => give(None, FbStatus::ErrRom, out),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_destroy(core: *mut FbCore) {
    if !core.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { Box::from_raw(core) })));
    }
}

/// 320 x 224, 6718525/112301 fields a second, 48 kHz, two ports.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_info(core: *const FbCore) -> FbInfo {
    unsafe { with_ref(core, FbInfo::default(), FbCore::info) }
}

/// v1.1. Base 320 x 224, max 704 x 480, pixel aspect 1/1, variable size, always 4:3.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_display(core: *const FbCore) -> FbDisplay {
    unsafe { with_ref(core, FbDisplay::default(), FbCore::display) }
}

/// v1.1. The field `fb_peach_framebuffer` holds now; a NULL or poisoned core writes 0 x 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_frame_size(core: *const FbCore, width: *mut u32, height: *mut u32) {
    let (w, h) = unsafe { with_ref(core, (0, 0), |c| c.frame) };
    if let Some(p) = unsafe { width.as_mut() } {
        *p = w;
    }
    if let Some(p) = unsafe { height.as_mut() } {
        *p = h;
    }
}

/// Power-on with the same disc; the backup RAM, the clock, the region and the host inputs stay.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_reset(core: *mut FbCore) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    unsafe {
        with_mut(core, dead, |c| {
            c.reset();
            FbStatus::Ok
        })
    }
}

/// One 263-line field.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_run_frame(core: *mut FbCore) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    unsafe {
        with_mut(core, dead, |c| {
            c.run_frame();
            FbStatus::Ok
        })
    }
}

/// The field, RGBA8888 (A = 255), `frame_size` pixels, row stride width * 4. The pointer is the
/// same for the core's lifetime (a 704 x 480 buffer).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_framebuffer(core: *const FbCore) -> *const u8 {
    unsafe { with_ref(core, std::ptr::null(), |c| c.rgba.as_ptr()) }
}

/// Stereo frames at 48 kHz, interleaved L, R.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_audio_read(core: *mut FbCore, out: *mut i16, max_frames: usize) -> usize {
    if out.is_null() || max_frames == 0 {
        return 0;
    }
    unsafe {
        with_mut(core, 0, |c| {
            let n = max_frames.min(c.audio.len());
            let dst = std::slice::from_raw_parts_mut(out.cast::<[i16; 2]>(), n);
            for (d, s) in dst.iter_mut().zip(c.audio.drain(..n)) {
                *d = s;
            }
            n
        })
    }
}

/// Ports 0 and 1, by position (Plum's six-face layout, docs/ffi-v1.8.md): A = Y bit 11, B = bit 1,
/// C = A bit 0, X = L bit 9, Y = X bit 10, Z = R bit 8, Saturn L/R = bits 12/13, Start, the D-pad.
/// A host input: kept across reset and state load.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_set_input(core: *mut FbCore, port: u32, mask: u32) {
    if port > 1 {
        return;
    }
    unsafe {
        with_mut(core, (), |c| {
            c.masks[port as usize] = mask;
            c.apply_host_inputs();
        })
    }
}

/// v1.3. What is plugged into a port: 0 nothing, 1 the standard pad, 2 the analog device; other
/// values are ignored. Default: port 0 a standard pad, port 1 nothing. A host input.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_set_pad(core: *mut FbCore, port: u32, kind: u32) {
    let kind = match kind {
        0 => FbPadKind::PadNone,
        1 => FbPadKind::PadDigital,
        2 => FbPadKind::PadDualshock,
        _ => return,
    };
    if port > 1 {
        return;
    }
    unsafe {
        with_mut(core, (), |c| {
            c.kinds[port as usize] = kind;
            c.apply_host_inputs();
        })
    }
}

/// v1.3 (v1.7's numbering). Axes 0, 1 = the analog device's X, Y; axis 5 (the right trigger) =
/// its Z; the others are ignored. `count` < 6 leaves Z released (0); values past `count` are
/// otherwise kept. A host input.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_set_axes(core: *mut FbCore, port: u32, axes: *const i16, count: u32) {
    if port > 1 || axes.is_null() || count == 0 {
        return;
    }
    let values = unsafe { std::slice::from_raw_parts(axes, count.min(6) as usize) };
    unsafe {
        with_mut(core, (), |c| {
            let a = &mut c.axes[port as usize];
            a[..values.len()].copy_from_slice(values);
            if values.len() < 6 {
                a[5] = 0;
            }
            c.apply_host_inputs();
        })
    }
}

/// v1.3. True for a port with the analog device plugged in.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_pad_analog(core: *const FbCore, port: u32) -> bool {
    if port > 1 {
        return false;
    }
    unsafe { with_ref(core, false, |c| c.kinds[port as usize] == FbPadKind::PadDualshock) }
}

/// v1.3/v1.8. The swap: `count` 0 opens the tray and leaves it empty; with files, a disc of the
/// running disc's set (rule (g)) goes in: the tray held open 60 fields first if it was closed
/// (a second call during the hold replaces the waiting disc), at once after a `count` 0 open.
/// Another set's disc is `FB_ERR_ROM`, an unreadable one `FB_ERR_IO`; either changes nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_set_disc(core: *mut FbCore, files: *const FbFile, count: usize) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    let files = if count == 0 {
        None
    } else {
        match unsafe { Files::new(files, count) } {
            Ok(f) => Some(f),
            Err(_) => return unsafe { bad_arg(core) },
        }
    };
    unsafe { with_mut(core, dead, |c| c.set_disc(files)) }
}

/// v1.3/v1.8. `<game_id>-<disc>-v<version>` of the disc in the tray, snprintf style; 0 with the
/// tray empty.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_disc_id(core: *const FbCore, out: *mut c_char, cap: usize) -> usize {
    let id = unsafe { with_ref(core, String::new(), |c| c.disc.as_ref().map(|d| d.disc_id.clone()).unwrap_or_default()) };
    unsafe { put_str(&id, out, cap) }
}

/// v1.8 rule (a). The game's id (the disc in the tray, else the last one), snprintf style.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_game_id(core: *const FbCore, out: *mut c_char, cap: usize) -> usize {
    let id = unsafe { with_ref(core, String::new(), |c| c.identity().game_id.clone()) };
    unsafe { put_str(&id, out, cap) }
}

/// v1.8. IP.BIN's game name, trimmed, valid UTF-8, snprintf style.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_title(core: *const FbCore, out: *mut c_char, cap: usize) -> usize {
    let t = unsafe { with_ref(core, String::new(), |c| c.identity().title.clone()) };
    unsafe { put_str(&t, out, cap) }
}

/// v1.8. The SMPC's clock, set to local time; it runs on in emulated time. Set it after create
/// and after every state load.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_set_rtc(core: *mut FbCore, local_unix_secs: i64) {
    unsafe { with_mut(core, (), |c| c.saturn.set_rtc(local_unix_secs)) }
}

/// v1.8. 0 the disc's, 1 U, 2 J, 3 T, 4 E: before the first field at once, after it at the next
/// reset; it survives reset and state load. Other values: `FB_ERR_ARG`, nothing changes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_set_region(core: *mut FbCore, region: u32) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    if region > 4 {
        return unsafe { bad_arg(core) };
    }
    unsafe {
        with_mut(core, dead, |c| {
            c.region = region;
            if c.saturn.frame() == 0 {
                let area = area_code(region).unwrap_or_else(|| {
                    // the disc's own, as the boot chose it
                    let areas = c.identity().areas;
                    [(1, 0x4), (2, 0x1), (4, 0x2), (8, 0xC)].iter().find(|(b, _)| areas & b != 0).map_or(0x4, |&(_, a)| a)
                });
                c.saturn.bus.smpc.area = area;
            }
            FbStatus::Ok
        })
    }
}

/// v1.8. The area in effect: 1 U, 2 J, 3 T, 4 E.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_region(core: *const FbCore) -> u32 {
    unsafe { with_ref(core, 0, |c| region_of(c.saturn.bus.smpc.area)) }
}

/// The backup RAM: 32768.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_sram_size(core: *const FbCore) -> usize {
    unsafe { with_ref(core, 0, |_| BACKUP_BYTES) }
}

/// Copies the backup RAM's 32768 bytes (up to `cap`) and clears its dirty flag.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_sram_read(core: *const FbCore, out: *mut u8, cap: usize) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    unsafe {
        with_ref(core, 0, |c| {
            let data = backup_data(&c.saturn);
            let n = cap.min(BACKUP_BYTES);
            std::slice::from_raw_parts_mut(out, n).copy_from_slice(&data[..n]);
            c.backup_dirty.set(false);
            n
        })
    }
}

/// Exactly 32768 bytes (another length `FB_ERR_ARG`), before the first field (after it
/// `FB_ERR_SAVE`); either refusal changes nothing. The bytes are PEACHBUP layout 0, the only one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_sram_write(core: *mut FbCore, data: *const u8, len: usize) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    if data.is_null() || len != BACKUP_BYTES {
        return unsafe { bad_arg(core) };
    }
    let data = unsafe { std::slice::from_raw_parts(data, len) };
    unsafe {
        with_mut(core, dead, |c| {
            if c.saturn.frame() > 0 {
                return FbStatus::ErrSave;
            }
            for (w, d) in c.saturn.bus.backup.iter_mut().skip(1).step_by(2).zip(data) {
                *w = *d;
            }
            c.backup_seen = data.to_vec();
            c.backup_dirty.set(false);
            FbStatus::Ok
        })
    }
}

/// True once the game changed the backup RAM since the app last read or wrote it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_sram_dirty(core: *const FbCore) -> bool {
    unsafe { with_ref(core, false, |c| c.backup_dirty.get()) }
}

/// Peach's state (peach-core's `save_state`: its version, the disc's identity, the machine, the
/// Extended RAM cart's contents), no disc and no backup RAM. Free it with `fb_peach_buffer_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_state_save(core: *mut FbCore, out: *mut *mut u8, out_len: *mut usize) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    if out.is_null() || out_len.is_null() {
        return unsafe { bad_arg(core) };
    }
    unsafe {
        with_mut(core, dead, |c| {
            let buf = c.state_save().into_boxed_slice();
            *out_len = buf.len();
            *out = Box::into_raw(buf).cast::<u8>();
            FbStatus::Ok
        })
    }
}

/// Another disc's, another version's, or garbage: `FB_ERR_STATE`, nothing changes. The disc and
/// the backup RAM stay; the host inputs are re-applied; the region is the state's until reset.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_state_load(core: *mut FbCore, data: *const u8, len: usize) -> FbStatus {
    let dead = unsafe { dead_status(core) };
    if data.is_null() || len == 0 {
        return unsafe { bad_arg(core) };
    }
    let data = unsafe { std::slice::from_raw_parts(data, len) };
    unsafe { with_mut(core, dead, |c| c.load_state(data)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_buffer_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) });
    }
}

/// v1.8, core-less, for the library: reads IP.BIN only (as `create_disc` takes the files) and
/// writes `game_id`, `title` (snprintf style) and `areas` (1 U, 2 J, 4 T, 8 E). `FB_OK`;
/// `FB_ERR_ROM` for a readable file that is not a Saturn disc; `FB_ERR_IO` for one that cannot be
/// read; `FB_ERR_ARG` for NULL files. Nothing is retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fb_peach_probe(
    files: *const FbFile,
    count: usize,
    id: *mut c_char,
    id_cap: usize,
    title: *mut c_char,
    title_cap: usize,
    areas: *mut u32,
) -> FbStatus {
    let files = match unsafe { Files::new(files, count) } {
        Ok(f) => f,
        Err(e) => return e,
    };
    let found = catch_unwind(AssertUnwindSafe(|| open_disc(&files).map(|(_, info)| info))).unwrap_or(Err(FbStatus::ErrRom));
    let (status, info) = match found {
        Ok(i) => (FbStatus::Ok, Some(i)),
        Err(e) => (e, None),
    };
    unsafe {
        put_str(info.as_ref().map_or("", |i| &i.game_id), id, id_cap);
        put_str(info.as_ref().map_or("", |i| &i.title), title, title_cap);
        if let Some(a) = areas.as_mut() {
            *a = info.as_ref().map_or(0, |i| i.areas);
        }
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;

    #[test]
    fn layouts_match_core_abi() {
        use std::mem::{align_of, offset_of, size_of};
        assert_eq!((size_of::<FbInfo>(), align_of::<FbInfo>()), (24, 4));
        assert_eq!((size_of::<FbDisplay>(), align_of::<FbDisplay>()), (28, 4));
        assert_eq!(size_of::<FbStatus>(), 4);
        assert_eq!(FbStatus::ErrIo as u32, 7);
        assert_eq!(FB_DISPLAY_ASPECT_4_3, 1 << 1);
        #[cfg(target_pointer_width = "64")]
        assert_eq!(
            (size_of::<FbFile>(), offset_of!(FbFile, name), offset_of!(FbFile, size), offset_of!(FbFile, ctx), offset_of!(FbFile, read)),
            (32, 0, 8, 16, 24)
        );
    }

    #[test]
    fn fps_is_one_field_at_the_cpu_clock() {
        // 26 874 100 Hz over 427 x 4 x 263 cycles
        assert_eq!(FPS.0 as u64 * 427 * 4 * 263, FPS.1 as u64 * 26_874_100);
    }

    #[test]
    fn masks_map_by_position() {
        assert_eq!(pad_buttons(1 << 11), pad::A, "west");
        assert_eq!(pad_buttons(1 << 1), pad::B, "south");
        assert_eq!(pad_buttons(1), pad::C, "east");
        assert_eq!((pad_buttons(1 << 9), pad_buttons(1 << 10), pad_buttons(1 << 8)), (pad::X, pad::Y, pad::Z));
        assert_eq!((pad_buttons(1 << 12), pad_buttons(1 << 13)), (pad::L, pad::R));
        assert_eq!(pad_buttons(1 << 2 | 0xFFFF_C000), 0, "Select and bits 14+ are ignored");
    }

    #[test]
    fn the_analog_device_reads_sticks_and_the_right_trigger() {
        let mut a = [0i16; 6];
        assert_eq!(analog_bytes(&a, 0), [128, 128, 0]);
        a[0] = -32768;
        a[1] = 32767;
        a[5] = 32767;
        assert_eq!(analog_bytes(&a, 0), [0, 255, 255]);
        a[5] = 0;
        assert_eq!(analog_bytes(&a, 1 << 13)[2], 255, "bit 13 with axis 5 at 0: Z full");
        a[5] = 16384;
        assert_eq!(analog_bytes(&a, 1 << 13)[2], 127, "an analog trigger keeps its travel");
    }

    #[test]
    fn ids_follow_rule_a_and_disc_id() {
        let mut h = [b' '; 256];
        h[..16].copy_from_slice(ip::HARDWARE_ID);
        h[0x10..0x20].copy_from_slice(b"SEGA ENTERPRISES");
        h[0x20..0x28].copy_from_slice(b"MK-81307");
        h[0x2A..0x30].copy_from_slice(b"V1.000");
        h[0x38..0x3E].copy_from_slice(b"CD-1/4");
        h[0x40] = b'U';
        h[0x60..0x66].copy_from_slice(b"TITLE\xE9");
        let d = DiscInfo::from_header(&h).unwrap();
        assert_eq!((d.game_id.as_str(), d.disc_id.as_str()), ("mk-81307", "mk-81307-1-v1000"));
        assert_eq!(d.title, "TITLE\u{FFFD}", "valid UTF-8");
        assert_eq!((d.areas, d.set_size), (1, Some(4)));
        let mut h2 = h;
        h2[0x38..0x3E].copy_from_slice(b"CD-2/4");
        assert!(d.same_set(&DiscInfo::from_header(&h2).unwrap()));
        h2[0x38..0x3E].copy_from_slice(b"CD-2/3");
        assert!(!d.same_set(&DiscInfo::from_header(&h2).unwrap()), "another set size");
        h2[0x10] = b'X';
        h2[0x38..0x3E].copy_from_slice(b"CD-2/4");
        assert!(!d.same_set(&DiscInfo::from_header(&h2).unwrap()), "another maker");
        assert!(d.disc_id.len() <= 48 && d.disc_id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'));
        assert_eq!(game_id(b"   ", &h).len(), 19);
        assert_eq!(version_digits(b"V1.0"), "0000");
        h[16] = b'x';
        h[0] = b'X';
        assert!(DiscInfo::from_header(&h).is_none());
    }

    unsafe extern "C" fn ten_bytes(_: *mut c_void, offset: u64, buf: *mut u8, len: usize) -> i64 {
        let n = len.min(10usize.saturating_sub(offset as usize));
        unsafe { std::slice::from_raw_parts_mut(buf, n) }.fill(0xAA);
        n as i64
    }

    /// v1.8 (e): a short read is `FB_ERR_IO` only for a range inside the file; at the end of the
    /// file it is v1.3's "less at EOF", and the bytes past it read as zeros.
    #[test]
    fn a_short_read_fails_only_inside_the_file() {
        let failed = AtomicBool::new(false);
        let at_eof = Callback { ctx: null_mut(), read: ten_bytes, size: 10 };
        let mut buf = [0x55u8; 8];
        assert!(at_eof.fill(6, &mut buf, &failed).is_ok());
        assert_eq!(buf, [0xAA, 0xAA, 0xAA, 0xAA, 0, 0, 0, 0]);
        assert!(!failed.load(Ordering::Relaxed));
        let claims_more = Callback { size: 100, ..at_eof };
        assert!(claims_more.fill(6, &mut buf, &failed).is_err(), "the file claims bytes the read did not give");
        assert!(failed.load(Ordering::Relaxed));
    }

    #[test]
    fn put_str_is_snprintf() {
        let mut buf = [0x55 as c_char; 4];
        assert_eq!(unsafe { put_str("peach", buf.as_mut_ptr(), 4) }, 5);
        assert_eq!(unsafe { CStr::from_ptr(buf.as_ptr()) }.to_bytes(), b"pea");
        assert_eq!(unsafe { put_str("peach", std::ptr::null_mut(), 0) }, 5);
    }
}
