//! The internal backup RAM's file: one `internal.bup` shared by every game, in the data folder
//! (`<data dir>/peach/internal.bup`), as the console has one battery-backed RAM for all its games.
//!
//! The file is the RAM's 32 KB of data: the odd bytes of the 64 KB window (`Bus::backup`,
//! [`extract`] / [`inject`]). Peach never formats it: a missing file leaves the RAM as the machine
//! powers on, and what the game's own BIOS calls make of it is the game's.
//!
//! Every write puts the same bytes in `internal.bup.bak` first, then in `internal.bup`, each
//! through `basket_app::saves::write_atomic` (a temp file, then a rename). An unreadable
//! `internal.bup` (the wrong size, or an I/O error) loads the `.bak` instead and says so on
//! screen ([`Loaded::notice`]); the unreadable file is kept as `internal.bup.unreadable` before
//! anything replaces it. With neither readable the RAM starts as the machine powers on and the
//! notice says that too; never silently.
//!
//! A save state never carries the file's contents back: loading one keeps the RAM as it is
//! (`glue::Console::load_state`).

use anyhow::Result;
use std::path::{Path, PathBuf};

/// Bytes of backup RAM data (the odd bytes of the 64 KB window).
pub const BUP_LEN: usize = 0x8000;

/// The file's name in the data folder.
pub const FILE_NAME: &str = "internal.bup";

/// The data of the backup RAM window: its odd bytes.
pub fn extract(window: &[u8]) -> Vec<u8> {
    window.iter().skip(1).step_by(2).copied().collect()
}

/// `data` into the backup RAM window's odd bytes (the even ones stay as they are).
pub fn inject(window: &mut [u8], data: &[u8]) {
    for (w, d) in window.iter_mut().skip(1).step_by(2).zip(data) {
        *w = *d;
    }
}

/// Whether the window's data differs from `data` (no copy made).
pub fn differs(window: &[u8], data: &[u8]) -> bool {
    window.iter().skip(1).step_by(2).zip(data).any(|(w, d)| w != d)
}

/// `<path>.bak`.
pub fn bak_path(path: &Path) -> PathBuf {
    with_suffix(path, ".bak")
}

/// `<path>.unreadable`: where an unreadable file is kept.
pub fn unreadable_path(path: &Path) -> PathBuf {
    with_suffix(path, ".unreadable")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

/// What [`load`] found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// The RAM's data, or None to leave the RAM as the machine powers on.
    pub data: Option<Vec<u8>>,
    /// What the game window should say (a recovery from the `.bak`, or nothing readable).
    pub notice: Option<String>,
}

/// A file's data, or why it cannot be used. `Ok(None)`: there is no file.
fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(d) if d.len() == BUP_LEN => Ok(Some(d)),
        Ok(d) => Err(format!("{} is {} bytes, not {BUP_LEN}", path.display(), d.len())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Reads the backup RAM file at `path`, falling back to its `.bak`.
pub fn load(path: &Path) -> Loaded {
    match read(path) {
        Ok(Some(data)) => Loaded { data: Some(data), notice: None },
        // no file yet: a .bak alone is a write cut short between the two files; take it quietly
        Ok(None) => match read(&bak_path(path)) {
            Ok(Some(data)) => Loaded { data: Some(data), notice: None },
            _ => Loaded::default(),
        },
        Err(why) => {
            eprintln!("backup RAM: {why}");
            let keep = unreadable_path(path);
            if !keep.exists()
                && let Err(e) = std::fs::copy(path, &keep)
            {
                eprintln!("backup RAM: keeping {}: {e}", keep.display());
            }
            match read(&bak_path(path)) {
                Ok(Some(data)) => Loaded { data: Some(data), notice: Some("Backup RAM was unreadable: loaded its backup copy".into()) },
                _ => Loaded { data: None, notice: Some("Backup RAM was unreadable and has no backup copy: it starts empty".into()) },
            }
        }
    }
}

/// Writes `data` to `<path>.bak`, then to `path` (each atomically), making the folder first.
pub fn write(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::saves::write_atomic(&bak_path(path), data)?;
    crate::saves::write_atomic(path, data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_data_is_the_odd_bytes() {
        let mut window = vec![0xFFu8; 2 * BUP_LEN];
        let data: Vec<u8> = (0..BUP_LEN).map(|i| i as u8).collect();
        assert!(differs(&window, &data));
        inject(&mut window, &data);
        assert_eq!((window[0], window[1], window[3], window[2 * BUP_LEN - 1]), (0xFF, 0, 1, 0xFF));
        assert_eq!(extract(&window), data);
        assert!(!differs(&window, &data));
        window[0] = 0;
        assert!(!differs(&window, &data), "the even bytes are not data");
    }

    /// The flush writes the `.bak` and the file; an unreadable file loads the `.bak` with a
    /// notice and is kept aside; nothing readable starts empty with a notice; never silently.
    #[test]
    fn flush_bak_and_recovery() {
        let dir = crate::glue::tests::temp_dir("bup");
        let path = dir.join("data").join(FILE_NAME);
        assert_eq!(load(&path), Loaded::default(), "no file: the RAM as it powers on, no notice");
        let one = vec![1u8; BUP_LEN];
        write(&path, &one).unwrap();
        assert_eq!((fs::read(&path).unwrap(), fs::read(bak_path(&path)).unwrap()), (one.clone(), one.clone()));
        assert_eq!(load(&path), Loaded { data: Some(one.clone()), notice: None });
        let two = vec![2u8; BUP_LEN];
        write(&path, &two).unwrap();
        let names: Vec<String> =
            fs::read_dir(path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.len(), 2, "no temp files left: {names:?}");
        // the file is damaged: the .bak loads, with a notice; the damaged file is kept
        fs::write(&path, b"truncated").unwrap();
        let l = load(&path);
        assert_eq!(l.data, Some(two.clone()));
        assert!(l.notice.as_deref().unwrap().contains("backup copy"), "{:?}", l.notice);
        assert_eq!(fs::read(unreadable_path(&path)).unwrap(), b"truncated");
        // the next write replaces both, and the kept file stays
        write(&path, &one).unwrap();
        assert_eq!(load(&path), Loaded { data: Some(one.clone()), notice: None });
        assert_eq!(fs::read(unreadable_path(&path)).unwrap(), b"truncated");
        // both damaged: the RAM starts empty, with a notice, and nothing is overwritten by loading
        fs::write(&path, b"x").unwrap();
        fs::write(bak_path(&path), b"y").unwrap();
        let l = load(&path);
        assert_eq!(l.data, None);
        assert!(l.notice.as_deref().unwrap().contains("starts empty"));
        assert_eq!((fs::read(&path).unwrap(), fs::read(bak_path(&path)).unwrap()), (b"x".to_vec(), b"y".to_vec()));
        // only a .bak (a write cut short): it loads quietly
        fs::remove_file(&path).unwrap();
        fs::write(bak_path(&path), &two).unwrap();
        assert_eq!(load(&path), Loaded { data: Some(two), notice: None });
        let _ = fs::remove_dir_all(&dir);
    }
}
