//! Peach's test harness library: opening discs, running, hashing and dumping the picture, for
//! the headless runner, the `peach-test` CLI and the integration tests. The disc opening is
//! Fig's (CLEAN-ROOM "House code copied").

pub mod chd;

use peach_core::Saturn;
use peach_core::disc::{Disc, DiscError, FileSource, cue};
use std::path::{Path, PathBuf};

/// A directory from env var `var`, relative paths taken from the workspace root. `None` when
/// unset (tests skip), unless `PEACH_TESTS_REQUIRED=1` and `required`, which makes it a failure
/// (CI sets it). `PEACH_ROMS` (commercial discs) is never required.
fn env_dir(var: &str, required: bool) -> Option<PathBuf> {
    match std::env::var_os(var) {
        Some(d) => {
            let p = PathBuf::from(d);
            Some(if p.is_relative() { workspace().join(p) } else { p })
        }
        None => {
            if required && std::env::var("PEACH_TESTS_REQUIRED").as_deref() == Ok("1") {
                panic!("{var} is unset and PEACH_TESTS_REQUIRED=1");
            }
            None
        }
    }
}

/// The workspace root.
pub fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The test-program directory (`PEACH_TESTS_DIR`).
pub fn tests_dir() -> Option<PathBuf> {
    env_dir("PEACH_TESTS_DIR", true)
}

/// The commercial disc directory (`PEACH_ROMS`). Read only: never write files beside the discs.
pub fn roms_dir() -> Option<PathBuf> {
    env_dir("PEACH_ROMS", false)
}

/// Our own built test discs (`tests/roms/bin`, committed).
pub fn own_roms() -> PathBuf {
    workspace().join("tests").join("roms").join("bin")
}

/// Finds `name` in `dir`, falling back to a case-insensitive match (cue sheets written on
/// Windows often disagree with the files' case).
fn find_file(dir: &Path, name: &str) -> anyhow::Result<PathBuf> {
    let p = dir.join(name);
    if p.exists() {
        return Ok(p);
    }
    let base = Path::new(name).file_name().unwrap_or_default().to_string_lossy().to_string();
    let parent = dir.join(Path::new(name).parent().unwrap_or(Path::new("")));
    for e in std::fs::read_dir(&parent)? {
        let e = e?;
        if e.file_name().to_string_lossy().eq_ignore_ascii_case(&base) {
            return Ok(e.path());
        }
    }
    anyhow::bail!("{}: not found (named by the cue sheet)", p.display())
}

/// The discs of an `.m3u` playlist (a multi-disc game): one path a line, relative to the
/// playlist (backslashes allowed), `#` lines and blank lines skipped, a leading BOM ignored.
/// Every disc must exist; an empty playlist is an error.
pub fn playlist(m3u: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let text = std::fs::read_to_string(m3u).map_err(|e| anyhow::anyhow!("{}: {e}", m3u.display()))?;
    let dir = m3u.parent().unwrap_or(Path::new("."));
    let mut discs = Vec::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{FEFF}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let p = dir.join(line.replace('\\', "/"));
        if !p.is_file() {
            anyhow::bail!("{}: disc {} ({line}) is missing", m3u.display(), discs.len() + 1);
        }
        discs.push(p);
    }
    if discs.is_empty() {
        anyhow::bail!("{}: the playlist names no discs", m3u.display());
    }
    Ok(discs)
}

/// Opens a disc image: `.cue` (with its `.bin` files), `.chd`, `.iso`, or an `.m3u` playlist
/// (its first disc). Nothing is loaded whole.
pub fn open_disc(path: &Path) -> anyhow::Result<Disc> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let ctx = |e: DiscError| anyhow::anyhow!("{}: {e}", path.display());
    match ext.as_str() {
        "cue" => {
            let dir = path.parent().unwrap_or(Path::new("."));
            let text = std::fs::read_to_string(path)?;
            let mut paths = Vec::new();
            let sheet = cue::parse(&text, |name| {
                let p = find_file(dir, &name.replace('\\', "/")).map_err(|e| DiscError::Io(e.to_string()))?;
                let len = std::fs::metadata(&p).map_err(|e| DiscError::Io(e.to_string()))?.len();
                paths.push(p);
                Ok(len)
            })
            .map_err(ctx)?;
            let files = paths.iter().map(std::fs::File::open).collect::<Result<Vec<_>, _>>()?;
            Ok(Disc::new(sheet.tracks, Box::new(FileSource(files))))
        }
        "iso" => {
            let len = std::fs::metadata(path)?.len();
            Ok(Disc::from_iso(len, Box::new(FileSource(vec![std::fs::File::open(path)?]))))
        }
        "chd" => chd::open_chd(path),
        "m3u" => {
            let first = playlist(path)?.remove(0);
            if first.extension().is_some_and(|e| e.eq_ignore_ascii_case("m3u")) {
                anyhow::bail!("{}: a playlist of playlists", path.display());
            }
            open_disc(&first)
        }
        _ => anyhow::bail!("{}: not a disc image (.cue, .chd, .iso, .m3u)", path.display()),
    }
}

/// Opens a disc and puts it in a Saturn.
pub fn open(path: &Path) -> anyhow::Result<Saturn> {
    let disc = open_disc(path)?;
    Saturn::with_disc(disc).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))
}

/// Opens a disc and runs it for `frames` frames with no input.
pub fn run(path: &Path, frames: u32) -> anyhow::Result<Saturn> {
    let mut s = open(path)?;
    for _ in 0..frames {
        s.run_frame();
    }
    Ok(s)
}

/// xxh3-64 of a picture (width and height as u32 LE, then RGBA8 rows), the golden-file hash.
pub fn frame_hash(width: u32, height: u32, rgba: &[u8]) -> u64 {
    let mut h = xxhash_rust::xxh3::Xxh3::new();
    h.update(&width.to_le_bytes());
    h.update(&height.to_le_bytes());
    h.update(rgba);
    h.digest()
}

/// xxh3-64 of 44.1 kHz stereo PCM (left then right, i16 LE), the audio golden's hash.
pub fn pcm_hash(pcm: &[[i16; 2]]) -> u64 {
    let mut h = xxhash_rust::xxh3::Xxh3::new();
    for s in pcm {
        h.update(&s[0].to_le_bytes());
        h.update(&s[1].to_le_bytes());
    }
    h.digest()
}

/// Writes 44.1 kHz stereo 16-bit PCM as a WAV file (for the listening FLACs).
pub fn write_wav(path: &Path, pcm: &[[i16; 2]]) -> anyhow::Result<()> {
    use std::io::Write;
    let data = pcm.len() as u32 * 4;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // PCM
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&44_100u32.to_le_bytes())?;
    f.write_all(&(44_100u32 * 4).to_le_bytes())?;
    f.write_all(&4u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data.to_le_bytes())?;
    for s in pcm {
        f.write_all(&s[0].to_le_bytes())?;
        f.write_all(&s[1].to_le_bytes())?;
    }
    f.flush()?;
    Ok(())
}

/// Writes RGBA8 rows as a PNG.
pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> anyhow::Result<()> {
    let f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(f, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}

/// One line describing a disc: its header fields and its tracks.
pub fn describe(disc: &mut Disc) -> anyhow::Result<String> {
    let h = peach_core::disc::ip::read_header(disc)?;
    let audio = disc.audio_tracks().count();
    Ok(format!(
        "{} | {} {} {} | {} | areas {} | peripherals {} | IP {:#x} bytes, first read at {:08X} | {} tracks ({} audio)",
        h.title,
        h.maker,
        h.product,
        h.version,
        h.device,
        h.areas,
        h.peripherals,
        h.ip_size,
        h.first_read_addr,
        disc.tracks.len(),
        audio
    ))
}
