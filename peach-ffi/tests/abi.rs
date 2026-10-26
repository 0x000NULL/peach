//! CORE-ABI v1.0 / v1.1 / v1.3 / v1.8 through the C functions, as an app calls them
//! (docs/ffi-v1.8.md "Tests"). Our own MIT discs (tests/roms/bin), served through `FbFile` read
//! callbacks; basket's read-error fixtures (tests/disc-probe, MIT) for `FB_ERR_IO`.

use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{null, null_mut};

use peach_ffi::*;

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../tests/roms/bin/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/disc-probe/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// One in-memory file behind an `FbFile`: counts reads, fails or comes back short on demand.
struct Mem {
    data: Vec<u8>,
    /// The size the `FbFile` claims (the data's length unless a test says otherwise).
    size: u64,
    reads: Cell<usize>,
    fail: Cell<bool>,
}

impl Mem {
    fn new(data: Vec<u8>) -> Box<Mem> {
        let size = data.len() as u64;
        Box::new(Mem { data, size, reads: Cell::new(0), fail: Cell::new(false) })
    }
}

unsafe extern "C" fn read_mem(ctx: *mut c_void, offset: u64, buf: *mut u8, len: usize) -> i64 {
    let m = unsafe { &*(ctx as *const Mem) };
    m.reads.set(m.reads.get() + 1);
    if m.fail.get() {
        return -1;
    }
    let off = offset as usize;
    if off >= m.data.len() {
        return 0;
    }
    let n = len.min(m.data.len() - off);
    unsafe { std::slice::from_raw_parts_mut(buf, n) }.copy_from_slice(&m.data[off..off + n]);
    n as i64
}

/// `FbFile`s for `(name, file)`; the names live only as long as the returned CStrings.
fn fb_files(list: &[(&str, &Mem)]) -> (Vec<CString>, Vec<FbFile>) {
    let names: Vec<CString> = list.iter().map(|(n, _)| CString::new(*n).unwrap()).collect();
    let files = list
        .iter()
        .zip(&names)
        .map(|((_, m), n)| FbFile { name: n.as_ptr(), size: m.size, ctx: *m as *const Mem as *mut c_void, read: Some(read_mem) })
        .collect();
    (names, files)
}

/// One of our discs: its cue sheet and its bin, as the app hands them over.
struct OurDisc {
    cue: Box<Mem>,
    bin: Box<Mem>,
    bin_name: String,
}

impl OurDisc {
    fn new(name: &str) -> OurDisc {
        OurDisc { cue: Mem::new(bin(&format!("{name}.cue"))), bin: Mem::new(bin(&format!("{name}.bin"))), bin_name: format!("{name}.bin") }
    }

    /// The disc with IP.BIN's bytes at `at` (header offset) replaced: sector 0's user data starts
    /// 16 bytes into the raw MODE1/2352 sector.
    fn patched(name: &str, at: usize, bytes: &[u8]) -> OurDisc {
        let mut d = OurDisc::new(name);
        d.bin.data[16 + at..16 + at + bytes.len()].copy_from_slice(bytes);
        d
    }

    fn files(&self) -> (Vec<CString>, Vec<FbFile>) {
        fb_files(&[("game.cue", &self.cue), (&self.bin_name, &self.bin)])
    }

    fn create_status(&self) -> (*mut FbCore, FbStatus) {
        let (_names, files) = self.files();
        let mut st = FbStatus::ErrPanic;
        let core = unsafe { fb_peach_create_disc(files.as_ptr(), files.len(), &mut st) };
        (core, st)
    }

    fn create(&self) -> *mut FbCore {
        let (core, st) = self.create_status();
        assert_eq!(st, FbStatus::Ok);
        assert!(!core.is_null());
        core
    }

    fn insert(&self, core: *mut FbCore) -> FbStatus {
        let (_names, files) = self.files();
        unsafe { fb_peach_set_disc(core, files.as_ptr(), files.len()) }
    }

    fn probe(&self) -> (FbStatus, String, String, u32) {
        let (_names, files) = self.files();
        probe_files(&files)
    }
}

fn probe_files(files: &[FbFile]) -> (FbStatus, String, String, u32) {
    let mut id = [0 as c_char; 64];
    let mut title = [0 as c_char; 128];
    let mut areas = 99;
    let st = unsafe { fb_peach_probe(files.as_ptr(), files.len(), id.as_mut_ptr(), id.len(), title.as_mut_ptr(), title.len(), &mut areas) };
    let s = |b: &[c_char]| unsafe { CStr::from_ptr(b.as_ptr()) }.to_string_lossy().into_owned();
    (st, s(&id), s(&title), areas)
}

fn run(core: *mut FbCore, frames: u32) {
    for _ in 0..frames {
        assert_eq!(unsafe { fb_peach_run_frame(core) }, FbStatus::Ok);
    }
}

fn frame(core: *const FbCore) -> (u32, u32, Vec<u8>) {
    let (mut w, mut h) = (0, 0);
    unsafe { fb_peach_frame_size(core, &mut w, &mut h) };
    let p = unsafe { fb_peach_framebuffer(core) };
    (w, h, unsafe { std::slice::from_raw_parts(p, (w * h * 4) as usize) }.to_vec())
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

fn string(f: impl Fn(*mut c_char, usize) -> usize) -> String {
    let n = f(null_mut(), 0);
    let mut b = vec![0 as c_char; n + 1];
    assert_eq!(f(b.as_mut_ptr(), b.len()), n);
    unsafe { CStr::from_ptr(b.as_ptr()) }.to_string_lossy().into_owned()
}

fn state(core: *mut FbCore) -> Vec<u8> {
    let (mut p, mut n) = (null_mut(), 0usize);
    assert_eq!(unsafe { fb_peach_state_save(core, &mut p, &mut n) }, FbStatus::Ok);
    let v = unsafe { std::slice::from_raw_parts(p, n) }.to_vec();
    unsafe { fb_peach_buffer_free(p, n) };
    v
}

#[test]
fn versions_and_null_safety() {
    assert_eq!((fb_peach_abi_version(), fb_peach_abi_minor()), (1, 8));
    let mut st = FbStatus::Ok;
    let rom = [0u8; 16];
    assert!(unsafe { fb_peach_create(rom.as_ptr(), rom.len(), null(), 0, &mut st) }.is_null());
    assert_eq!(st, FbStatus::ErrRom, "create refuses everything: every Saturn game is a disc");
    unsafe {
        assert!(fb_peach_create_disc(null(), 0, &mut st).is_null());
        assert_eq!(st, FbStatus::ErrArg);
        assert_eq!(fb_peach_run_frame(null_mut()), FbStatus::ErrArg);
        assert_eq!(fb_peach_reset(null_mut()), FbStatus::ErrArg);
        assert_eq!(fb_peach_info(null()), FbInfo::default());
        assert!(fb_peach_framebuffer(null()).is_null());
        assert_eq!(fb_peach_audio_read(null_mut(), null_mut(), 10), 0);
        assert_eq!(fb_peach_sram_size(null()), 0);
        assert_eq!(fb_peach_game_id(null(), null_mut(), 0), 0);
        assert_eq!(fb_peach_set_region(null_mut(), 1), FbStatus::ErrArg);
        fb_peach_set_input(null_mut(), 0, 0xFFFF);
        fb_peach_set_rtc(null_mut(), 0);
        fb_peach_destroy(null_mut());
        assert_eq!(fb_peach_probe(null(), 0, null_mut(), 0, null_mut(), 0, null_mut()), FbStatus::ErrArg);
    }
}

/// The apps' golden (docs/ffi-v1.8.md "Tests"): spritetest through create_disc, 60 fields, no
/// input. The picture is the desktop's approved one (xxh3 b9e9957e0375b84a); the apps' value is
/// the FNV-1a 64 of the framebuffer's bytes, pinned here.
#[test]
fn the_apps_golden_is_spritetest_at_60_fields() {
    let d = OurDisc::new("spritetest");
    let core = d.create();
    let info = unsafe { fb_peach_info(core) };
    assert_eq!(info, FbInfo { width: 320, height: 224, fps_num: 6_718_525, fps_den: 112_301, sample_rate: 48_000, ports: 2 });
    let disp = unsafe { fb_peach_display(core) };
    assert_eq!((disp.max_width, disp.max_height, disp.flags), (704, 480, 1 | FB_DISPLAY_ASPECT_4_3));
    run(core, 60);
    let (w, h, rgba) = frame(core);
    assert_eq!((w, h), (320, 224));
    assert!(rgba.chunks(4).all(|p| p[3] == 255), "A = 255");
    assert_eq!(peach_test::frame_hash(w, h, &rgba), 0xb9e9957e0375b84a, "the desktop's approved picture");
    eprintln!("apps' golden: FNV-1a 64 {:016x}", fnv1a(&rgba));
    assert_eq!(fnv1a(&rgba), APPS_GOLDEN, "the apps' golden (docs/ffi-v1.8.md)");
    assert_eq!(string(|o, n| unsafe { fb_peach_game_id(core, o, n) }), "peach-test");
    assert_eq!(string(|o, n| unsafe { fb_peach_disc_id(core, o, n) }), "peach-test-1-v1000");
    assert_eq!(string(|o, n| unsafe { fb_peach_title(core, o, n) }), "PEACH SPRITETEST");
    unsafe { fb_peach_destroy(core) };
}

/// The FNV-1a 64 of spritetest's framebuffer after 60 fields (docs/ffi-v1.8.md).
const APPS_GOLDEN: u64 = 0x92ee146e7650e925;

#[test]
fn audio_is_paced_by_emulated_time() {
    let core_disc = OurDisc::new("sndtest");
    let core = core_disc.create();
    let mut out = vec![0i16; 2 * 4096];
    let mut got = 0usize;
    for _ in 0..60 {
        run(core, 1);
        got += unsafe { fb_peach_audio_read(core, out.as_mut_ptr(), 4096) };
    }
    let want = 60.0 * 48_000.0 * 112_301.0 / 6_718_525.0;
    assert!((got as f64 - want).abs() <= 2.0, "{got} frames vs {want}");
    unsafe { fb_peach_destroy(core) };
}

#[test]
fn states_round_trip_and_refuse_strangers() {
    let d = OurDisc::new("vdp2test");
    let core = d.create();
    run(core, 30);
    let s = state(core);
    run(core, 10);
    let after = frame(core).2;
    assert_eq!(unsafe { fb_peach_state_load(core, s.as_ptr(), s.len()) }, FbStatus::Ok);
    run(core, 10);
    assert_eq!(frame(core).2, after, "the same pictures after the load");
    let garbage = vec![7u8; 1000];
    assert_eq!(unsafe { fb_peach_state_load(core, garbage.as_ptr(), garbage.len()) }, FbStatus::ErrState);
    let other_disc = OurDisc::new("hello");
    let other = other_disc.create();
    run(other, 5);
    let foreign = state(other);
    assert_eq!(unsafe { fb_peach_state_load(core, foreign.as_ptr(), foreign.len()) }, FbStatus::ErrState, "another disc's state");
    assert_eq!(unsafe { fb_peach_state_load(core, null(), 0) }, FbStatus::ErrArg);
    unsafe {
        fb_peach_destroy(core);
        fb_peach_destroy(other);
    }
}

/// A file written through the backup table's +10h by a synthetic call, as a title's call reaches
/// it, on a core with nothing restored.
fn write_file(core: *mut FbCore, name: &[u8], data: &[u8]) -> u32 {
    let s = machine_mut(unsafe { &mut *core });
    let (rec, buf) = (0x0600_2000u32, 0x0600_3000u32);
    for (i, b) in name.iter().chain([0u8].iter()).enumerate() {
        s.cpu[0].write8(&mut s.bus, rec + i as u32, *b);
    }
    s.cpu[0].write32(&mut s.bus, rec + peach_core::bup::SIZE_AT, data.len() as u32);
    for (i, b) in data.iter().enumerate() {
        s.cpu[0].write8(&mut s.bus, buf + i as u32, *b);
    }
    s.bup_call(peach_core::bup::WRITE, 0, rec, buf)
}

/// The file `name` read back through +14h, if the call finds it.
fn read_file(core: *mut FbCore, name: &[u8], len: usize) -> Option<Vec<u8>> {
    let s = machine_mut(unsafe { &mut *core });
    let (rec, buf) = (0x0600_2000u32, 0x0600_4000u32);
    for (i, b) in name.iter().chain([0u8].iter()).enumerate() {
        s.cpu[0].write8(&mut s.bus, rec + i as u32, *b);
    }
    if s.bup_call(peach_core::bup::READ, 0, rec, buf) != 0 {
        return None;
    }
    let out = (0..len as u32).map(|i| s.cpu[0].read8(&mut s.bus, buf + i)).collect();
    Some(out)
}

fn sram(core: *const FbCore) -> Vec<u8> {
    let mut b = vec![0u8; BACKUP_BYTES];
    assert_eq!(unsafe { fb_peach_sram_read(core, b.as_mut_ptr(), b.len()) }, BACKUP_BYTES);
    b
}

/// iOS's condition 2 (docs/ffi-v1.8.md): a file written through +10h, sram_read, a second fresh
/// core given those bytes by sram_write, and the same file read back through +14h.
#[test]
fn the_backup_ram_round_trips_through_the_apps() {
    let data: Vec<u8> = (0..0x488u32).map(|i| (i * 7) as u8).collect();
    let a_disc = OurDisc::new("hello");
    let a = a_disc.create();
    assert_eq!(unsafe { fb_peach_sram_size(a) }, 32768);
    assert!(read_file(a, b"PEACH_TEST", data.len()).is_none(), "nothing restored: an empty store");
    assert_eq!(write_file(a, b"PEACH_TEST", &data), 0);
    let bytes = sram(a);
    assert_eq!(&bytes[..8], b"PEACHBUP", "Peach's layout");
    assert_eq!(&bytes[8..16], &[0; 8], "layout 0");
    let b_disc = OurDisc::new("hello");
    let b = b_disc.create();
    assert_eq!(unsafe { fb_peach_sram_write(b, bytes.as_ptr(), bytes.len()) }, FbStatus::Ok);
    assert_eq!(read_file(b, b"PEACH_TEST", data.len()), Some(data));
    unsafe {
        fb_peach_destroy(a);
        fb_peach_destroy(b);
    }
}

/// The committed layout-0 image (tests/disc-probe/bup-layout0.bin, written by this test once
/// with PEACH_WRITE_BUP_FIXTURE=1): every later core must read it.
#[test]
fn a_layout_0_image_still_reads() {
    let want: Vec<u8> = (0..300u32).map(|i| (i ^ 0x5A) as u8).collect();
    let path = format!("{}/tests/disc-probe/bup-layout0.bin", env!("CARGO_MANIFEST_DIR"));
    if std::env::var("PEACH_WRITE_BUP_FIXTURE").as_deref() == Ok("1") {
        let a_disc = OurDisc::new("hello");
        let a = a_disc.create();
        assert_eq!(write_file(a, b"LAYOUT0", &want), 0);
        std::fs::write(&path, sram(a)).unwrap();
        unsafe { fb_peach_destroy(a) };
    }
    let image = std::fs::read(&path).unwrap();
    let core_disc = OurDisc::new("hello");
    let core = core_disc.create();
    assert_eq!(unsafe { fb_peach_sram_write(core, image.as_ptr(), image.len()) }, FbStatus::Ok);
    assert_eq!(read_file(core, b"LAYOUT0", want.len()), Some(want));
    unsafe { fb_peach_destroy(core) };
}

#[test]
fn sram_write_refuses_a_wrong_length_and_the_wrong_time() {
    let core_disc = OurDisc::new("hello");
    let core = core_disc.create();
    let short = [0u8; 100];
    assert_eq!(unsafe { fb_peach_sram_write(core, short.as_ptr(), short.len()) }, FbStatus::ErrArg, "a wrong length");
    let mut full = vec![0u8; BACKUP_BYTES];
    full[0] = 1;
    assert_eq!(unsafe { fb_peach_sram_write(core, full.as_ptr(), full.len()) }, FbStatus::Ok, "before the first field");
    assert!(!unsafe { fb_peach_sram_dirty(core) });
    run(core, 1);
    let other = vec![9u8; BACKUP_BYTES];
    assert_eq!(unsafe { fb_peach_sram_write(core, other.as_ptr(), other.len()) }, FbStatus::ErrSave, "the right length after the first field");
    assert_eq!(sram(core)[0], 1, "a refusal changes nothing");
    assert_eq!(write_file(core, b"X", b"1234"), 0);
    run(core, 1);
    assert!(unsafe { fb_peach_sram_dirty(core) }, "the game wrote it");
    sram(core);
    assert!(!unsafe { fb_peach_sram_dirty(core) }, "a read clears the flag");
    // a state never carries the backup RAM, and a load keeps the live one
    let s = state(core);
    assert_eq!(write_file(core, b"Y", b"5678"), 0);
    let live = sram(core);
    assert_eq!(unsafe { fb_peach_state_load(core, s.as_ptr(), s.len()) }, FbStatus::Ok);
    assert_eq!(sram(core), live, "the live backup RAM stays");
    unsafe { fb_peach_destroy(core) };
}

#[test]
fn unreadable_discs_are_io_errors_and_strangers_rom_errors() {
    // a failing read
    let d = OurDisc::new("hello");
    d.bin.fail.set(true);
    assert_eq!(d.create_status().1, FbStatus::ErrIo);
    assert_eq!(d.probe().0, FbStatus::ErrIo);
    // a short read inside the file (the FbFile claims more than the callback gives)
    let mut d = OurDisc::new("hello");
    d.bin.size += 4096;
    d.bin.data.truncate(1000);
    assert_eq!(d.create_status().1, FbStatus::ErrIo);
    // a file the cue names, not given
    let d = OurDisc::new("hello");
    let (_n, files) = fb_files(&[("game.cue", &d.cue)]);
    let mut st = FbStatus::Ok;
    assert!(unsafe { fb_peach_create_disc(files.as_ptr(), files.len(), &mut st) }.is_null());
    assert_eq!((st, probe_files(&files).0), (FbStatus::ErrIo, FbStatus::ErrIo));
    // basket's read-error CHDs: truncated in its map, and a header past the hunk cap
    for name in ["error-truncated.chd", "error-hunk-cap.chd"] {
        let m = Mem::new(fixture(name));
        let (_n, files) = fb_files(&[(name, &m)]);
        assert!(unsafe { fb_peach_create_disc(files.as_ptr(), files.len(), &mut st) }.is_null());
        assert_eq!((st, probe_files(&files).0), (FbStatus::ErrIo, FbStatus::ErrIo), "{name}");
    }
    // readable, not a Saturn disc
    let m = Mem::new(vec![0x42; 64 * 2048]);
    let (_n, files) = fb_files(&[("x.iso", &m)]);
    assert!(unsafe { fb_peach_create_disc(files.as_ptr(), files.len(), &mut st) }.is_null());
    assert_eq!((st, probe_files(&files).0), (FbStatus::ErrRom, FbStatus::ErrRom));
}

#[test]
fn the_probe_reads_ip_bin_only() {
    let d = OurDisc::new("vdp2test");
    let (st, id, title, areas) = d.probe();
    assert_eq!((st, id.as_str(), title.as_str(), areas), (FbStatus::Ok, "peach-test", "PEACH VDP2TEST", 15));
    assert!(d.bin.reads.get() <= 4, "a few reads of the system area: {}", d.bin.reads.get());
    // through a CHD of the same disc
    let mut disc = peach_test::open_disc(std::path::Path::new(&format!("{}/../tests/roms/bin/vdp2test.cue", env!("CARGO_MANIFEST_DIR")))).unwrap();
    let chd = Mem::new(peach_test::chd::chd_from_disc(&mut disc).unwrap());
    let (_n, files) = fb_files(&[("game.chd", &chd)]);
    assert_eq!(probe_files(&files).1, "peach-test");
    let mut st = FbStatus::ErrPanic;
    let core = unsafe { fb_peach_create_disc(files.as_ptr(), files.len(), &mut st) };
    assert_eq!(st, FbStatus::Ok, "a CHD boots");
    unsafe { fb_peach_destroy(core) };
}

/// Rule (g) and v1.3's swap: a disc of the same set goes in after 60 fields; another maker or
/// another set size is refused and changes nothing; count 0 opens the tray, and a disc then goes
/// in at once.
#[test]
fn set_disc_swaps_within_one_set() {
    let core_disc = OurDisc::new("hello");
    let core = core_disc.create();
    run(core, 5);
    let other_maker = OurDisc::patched("vdp2test", 0x10, b"OTHER");
    assert_eq!(other_maker.insert(core), FbStatus::ErrRom, "another maker");
    let other_set = OurDisc::patched("vdp2test", 0x38, b"CD-1/2");
    assert_eq!(other_set.insert(core), FbStatus::ErrRom, "another set size");
    assert_eq!(string(|o, n| unsafe { fb_peach_title(core, o, n) }), "PEACH HELLO", "a refusal changes nothing");
    let next = OurDisc::new("vdp2test");
    assert_eq!(next.insert(core), FbStatus::Ok);
    assert_eq!(string(|o, n| unsafe { fb_peach_title(core, o, n) }), "PEACH VDP2TEST");
    let status = |c: *mut FbCore| machine(unsafe { &*c }).bus.cd.drive.status;
    assert_eq!(status(core), peach_core::cdb::regs::status::OPEN, "the tray held open");
    run(core, 59);
    assert_eq!(status(core), peach_core::cdb::regs::status::OPEN);
    run(core, 1);
    assert_ne!(status(core), peach_core::cdb::regs::status::OPEN, "closed after 60 fields");
    assert_eq!(unsafe { fb_peach_set_disc(core, null(), 0) }, FbStatus::Ok);
    assert_eq!(string(|o, n| unsafe { fb_peach_disc_id(core, o, n) }), "", "the tray empty");
    assert_eq!(string(|o, n| unsafe { fb_peach_game_id(core, o, n) }), "peach-test", "the game stays");
    let again = OurDisc::new("spritetest");
    assert_eq!(again.insert(core), FbStatus::Ok);
    assert_ne!(status(core), peach_core::cdb::regs::status::OPEN, "after a count-0 open it closes at once");
    unsafe { fb_peach_destroy(core) };
}

#[test]
fn the_region_is_a_power_on_setting() {
    let core_disc = OurDisc::new("hello");
    let core = core_disc.create();
    assert_eq!(unsafe { fb_peach_region(core) }, 1, "JTUE: U, as the desktop");
    assert_eq!(unsafe { fb_peach_set_region(core, 5) }, FbStatus::ErrArg);
    assert_eq!(unsafe { fb_peach_set_region(core, 2) }, FbStatus::Ok);
    assert_eq!(unsafe { fb_peach_region(core) }, 2, "before the first field: at once");
    run(core, 1);
    assert_eq!(unsafe { fb_peach_set_region(core, 4) }, FbStatus::Ok);
    assert_eq!(unsafe { fb_peach_region(core) }, 2, "after it: at the next reset");
    assert_eq!(unsafe { fb_peach_reset(core) }, FbStatus::Ok);
    assert_eq!(unsafe { fb_peach_region(core) }, 4);
    unsafe { fb_peach_destroy(core) };
}

#[test]
fn the_clock_reads_back_and_survives_a_reset() {
    let core_disc = OurDisc::new("hello");
    let core = core_disc.create();
    // 2026-10-21 12:00:00
    let t = 1_792_584_000i64;
    unsafe { fb_peach_set_rtc(core, t) };
    assert_eq!(machine(unsafe { &*core }).rtc_seconds(), (t - 757_382_399) as u64);
    run(core, 120);
    let before = machine(unsafe { &*core }).rtc_seconds();
    assert_eq!(unsafe { fb_peach_reset(core) }, FbStatus::Ok);
    assert_eq!(machine(unsafe { &*core }).rtc_seconds(), before, "a power cycle keeps the clock");
    unsafe { fb_peach_destroy(core) };
}

#[test]
fn pads_and_the_analog_device_reach_the_smpc() {
    let core_disc = OurDisc::new("hello");
    let core = core_disc.create();
    let smpc = |c: *mut FbCore| {
        let s = &machine(unsafe { &*c }).bus.smpc;
        (s.pads, s.analog)
    };
    assert_eq!(smpc(core), ([Some(0), None], [None, None]), "port 0 a standard pad, port 1 nothing");
    unsafe { fb_peach_set_input(core, 0, 1 << 11 | 1 << 3) };
    assert_eq!(smpc(core).0[0], Some(peach_core::smpc::pad::A | peach_core::smpc::pad::START));
    unsafe { fb_peach_set_pad(core, 1, 2) };
    assert!(unsafe { fb_peach_pad_analog(core, 1) });
    let axes = [-32768i16, 32767, 0, 0, 0, 32767];
    unsafe { fb_peach_set_axes(core, 1, axes.as_ptr(), 6) };
    assert_eq!(smpc(core).1[1], Some([0, 255, 255]));
    unsafe { fb_peach_set_axes(core, 1, axes.as_ptr(), 4) };
    assert_eq!(smpc(core).1[1], Some([0, 255, 0]), "count < 6: Z released");
    unsafe { fb_peach_set_input(core, 1, 1 << 13) };
    assert_eq!(smpc(core).1[1], Some([0, 255, 255]), "bit 13 with axis 5 at 0: Z full");
    // host inputs survive a reset and a state load
    let s = state(core);
    assert_eq!(unsafe { fb_peach_reset(core) }, FbStatus::Ok);
    assert_eq!(smpc(core).1[1], Some([0, 255, 255]));
    assert_eq!(unsafe { fb_peach_state_load(core, s.as_ptr(), s.len()) }, FbStatus::Ok);
    assert_eq!(smpc(core).0[0], Some(peach_core::smpc::pad::A | peach_core::smpc::pad::START));
    unsafe { fb_peach_set_pad(core, 0, 0) };
    assert_eq!(smpc(core).0[0], None);
    unsafe { fb_peach_destroy(core) };
}


/// A file on disk behind an `FbFile`, read in place (streamed, never loaded whole; never written).
struct OnDisk(std::sync::Mutex<std::fs::File>);

unsafe extern "C" fn read_disk(ctx: *mut c_void, offset: u64, buf: *mut u8, len: usize) -> i64 {
    use std::io::{Read, Seek, SeekFrom};
    let f = unsafe { &*(ctx as *const OnDisk) };
    let mut f = f.0.lock().unwrap();
    let buf = unsafe { std::slice::from_raw_parts_mut(buf, len) };
    if f.seek(SeekFrom::Start(offset)).is_err() {
        return -1;
    }
    let mut n = 0;
    while n < len {
        match f.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(_) => return -1,
        }
    }
    n as i64
}

/// Rule (g) on a real set (PEACH_ROMS; skipped without Panzer Dragoon Saga's discs 1, 2 and 4):
/// observed from their IP.BIN headers, runtime read, the three share the maker, the product and
/// the set size (CD-1/4, CD-2/4, CD-4/4), so the swaps go in and each disc has its own disc_id.
/// The disc files are read in place, never written.
#[test]
fn panzer_dragoon_saga_s_discs_are_one_set() {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    /// A disc's cue and every file it names, each streamed from its file.
    struct Disc {
        cue: Box<Mem>,
        cue_name: CString,
        bins: Vec<(CString, u64, Box<OnDisk>)>,
    }
    impl Disc {
        fn files(&self) -> Vec<FbFile> {
            let mut v = vec![FbFile { name: self.cue_name.as_ptr(), size: self.cue.size, ctx: &*self.cue as *const Mem as *mut c_void, read: Some(read_mem) }];
            for (name, size, f) in &self.bins {
                v.push(FbFile { name: name.as_ptr(), size: *size, ctx: &**f as *const OnDisk as *mut c_void, read: Some(read_disk) });
            }
            v
        }
    }
    let disc = |n: u32| -> Option<Disc> {
        let dir = roms.join(format!("Panzer Dragoon Saga (USA) (Disc {n})"));
        let cue = std::fs::read_dir(&dir).ok()?.filter_map(|e| e.ok().map(|e| e.path())).find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("cue")))?;
        let text = std::fs::read_to_string(&cue).ok()?;
        let mut bins = Vec::new();
        for name in text.lines().filter_map(|l| l.trim().strip_prefix("FILE \"")?.split('"').next().map(str::to_string)) {
            let f = std::fs::File::open(dir.join(&name)).ok()?;
            let size = f.metadata().ok()?.len();
            bins.push((CString::new(name).ok()?, size, Box::new(OnDisk(std::sync::Mutex::new(f)))));
        }
        Some(Disc { cue: Mem::new(text.into_bytes()), cue_name: CString::new("pds.cue").unwrap(), bins })
    };
    let (Some(d1), Some(d2), Some(d4)) = (disc(1), disc(2), disc(4)) else {
        eprintln!("Panzer Dragoon Saga's discs 1, 2 and 4 are not all in PEACH_ROMS: skipped");
        return;
    };
    let f1 = d1.files();
    let mut st = FbStatus::ErrPanic;
    let core = unsafe { fb_peach_create_disc(f1.as_ptr(), f1.len(), &mut st) };
    assert_eq!(st, FbStatus::Ok);
    assert_eq!(string(|o, n| unsafe { fb_peach_disc_id(core, o, n) }), "mk-81307-1-v1000");
    run(core, 30);
    for (d, id) in [(&d2, "mk-81307-2-v1000"), (&d4, "mk-81307-4-v1000")] {
        let f = d.files();
        assert_eq!(unsafe { fb_peach_set_disc(core, f.as_ptr(), f.len()) }, FbStatus::Ok, "{id}: the same set");
        assert_eq!(string(|o, n| unsafe { fb_peach_disc_id(core, o, n) }), id);
        assert_eq!(string(|o, n| unsafe { fb_peach_game_id(core, o, n) }), "mk-81307");
        run(core, 61);
    }
    let other = OurDisc::new("hello");
    assert_eq!(other.insert(core), FbStatus::ErrRom, "our disc is not of Sega's set");
    unsafe { fb_peach_destroy(core) };
}
