//! The CD block as the host sees it (docs/CD-BLOCK.md): ST-38's model (the drive's statuses,
//! the selectors with their filters and buffer partitions, the data transfers) behind the wire
//! format observed in `regs`. What no observation has settled yet is marked "model" or
//! "hypothesis" where it is decided.

use super::regs::{self, cmd, hirq, status};
use crate::disc::{Disc, SECTOR, TrackKind};
use std::collections::VecDeque;

/// Selectors (ST-38 §5.2: "24 selectors, numbered 0 to 23").
pub const SELECTORS: usize = 24;
/// The buffer's size in sectors. A model: no document gives it (the library asks with 50h).
pub const BUFFER_SECTORS: usize = 200;
/// "None" for a selector or connection number (ST-38's NUL_SEL; observed as FFh in 48h/46h).
pub const NONE: u8 = 0xFF;

/// HIRQ when idle: CMOK and every bit the library requires set before it issues a command
/// (regs::hirq; observed at run time).
pub const HIRQ_IDLE: u16 = hirq::CMOK | hirq::SELECTOR_DONE | hirq::TRANSFER_DONE | hirq::FILE_DONE | hirq::SCDQ;

/// A sector in the buffer: its frame address and its 2352 bytes as read.
#[derive(Clone)]
pub struct Sector {
    pub fad: u32,
    pub raw: Box<[u8; SECTOR]>,
}

impl Sector {
    /// The user data for a "get" of 2048 bytes: after the header (mode 1) or the subheader too
    /// (mode 2, ST-38 §5.4: other modes are placed as mode 2 form 1).
    fn user(&self) -> &[u8] {
        let at = if self.raw[15] == 1 { 16 } else { 24 };
        &self.raw[at..at + 2048]
    }
}

/// A filter (ST-38 §5.3.1): the conditions a sector must meet, and where it goes either way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Filter {
    /// The FAD range (start, count), set by 40h; count 0 passes every FAD (ST-38 5.1: "0
    /// indicates disc end").
    pub range: (u32, u32),
    pub mode: u8,
    /// Where a sector that passes goes: a partition (ST-38: filter n to partition n by default).
    pub true_to: u8,
    /// Where one that fails goes: another filter, or NONE (deleted).
    pub false_to: u8,
}

/// The drive.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Drive {
    pub status: u8,
    pub fad: u32,
    /// Reading up to (not including) this FAD while playing.
    pub end: u32,
    /// The filter the CD device feeds (section 4's connection); NONE: nothing is kept.
    pub conn: u8,
    /// Double speed (ST-38 1.6: the default unless the initialise flag fixes standard speed).
    pub double: bool,
    /// Where play starts again on a repeat (ST-38 4.2(4)).
    pub start: u32,
    /// The play mode's maximum repeats (ST-38 3.5: 0 once, 1-0Eh that many, 0Fh endless).
    pub repeat_max: u8,
    /// Repeats so far, 0 to 0Fh (cleared when the range or the maximum changes).
    pub repeats: u8,
}

pub struct Cdb {
    pub disc: Option<Disc>,
    pub hirq: u16,
    /// What the host reads from CR1-CR4: the last answer or the periodic report.
    pub cr: [u16; 4],
    /// What the host last wrote to CR1-CR4.
    pub cmd: [u16; 4],
    /// The 16-bit data port (TOC and other information).
    pub info: VecDeque<u16>,
    /// The 32-bit sector data port.
    pub data: VecDeque<u32>,
    /// Words read through the ports since the last data command (answered by 06h).
    pub moved: u32,
    pub drive: Drive,
    pub filters: [Filter; SELECTORS],
    pub parts: Vec<VecDeque<Sector>>,
    /// The sector lengths set with 60h (get, put); 0 = 2048 bytes (observed: 512 longs).
    pub len: (u8, u8),
    /// The words found by 52h, answered by 53h.
    pub actual: u32,
    /// The table of contents as words (tracks 1-99, then three spares).
    pub toc: Vec<u16>,
    /// SH-2 cycles per second, and the time of the next sector and of the next periodic report.
    pub clock: u64,
    pub next_sector: u64,
    pub next_report: u64,
    /// A command's answer the host has not read to its last word (CR4) yet: the periodic report
    /// does not replace it (TB#8: "not updated during command or response processing").
    pub answer_unread: bool,
    /// Something the machine should log (an unknown command), taken by `Saturn`.
    pub notes: Vec<String>,
    /// CD-DA played: stereo frames (left, right) on their way to the SCSP's external input
    /// (EXTS), one taken a sample (`Saturn`).
    pub audio: VecDeque<[i16; 2]>,
}

impl Default for Cdb {
    fn default() -> Self {
        let filters = std::array::from_fn(|n| Filter { range: (0, 0), mode: 0, true_to: n as u8, false_to: NONE });
        Cdb {
            disc: None,
            hirq: HIRQ_IDLE,
            cr: [0; 4],
            cmd: [0; 4],
            info: VecDeque::new(),
            data: VecDeque::new(),
            moved: 0,
            // after startup the drive pauses at FAD 150 (ST-38 Fig 4.1)
            drive: Drive { status: status::PAUSE, fad: 150, end: 150, conn: NONE, double: true, start: 150, repeat_max: 0, repeats: 0 },
            filters,
            parts: vec![VecDeque::new(); SELECTORS],
            len: (0, 0),
            actual: 0,
            toc: Vec::new(),
            clock: 1,
            next_sector: u64::MAX,
            next_report: 0,
            answer_unread: false,
            notes: Vec::new(),
            audio: VecDeque::new(),
        }
    }
}

impl Cdb {
    pub fn with_disc(disc: Disc, clock: u64) -> Cdb {
        let toc = toc_words(&disc);
        let mut c = Cdb { disc: Some(disc), toc, clock, ..Cdb::default() };
        c.report();
        c
    }

    /// A track/index position (bit 23 clear: track in bits 15-8, index in bits 7-0) as a frame
    /// address (ST-38 3.4: index 0 names the whole track, as 1 at the start and 99 at the end).
    /// Indices other than 0, 1 and 99 are not on our discs' tables: a start takes the track's
    /// INDEX 01 and an end its last sector (a model). The encoding is observed at run
    /// time: `regs::cmd::PLAY`.
    fn track_position(&self, pos: u32, end: bool) -> Option<u32> {
        let tno = (pos >> 8) as u8;
        let t = self.disc.as_ref()?.tracks.iter().find(|t| t.number == tno)?;
        Some(if end { t.end } else { t.start })
    }

    fn buffered(&self) -> usize {
        self.parts.iter().map(|p| p.len()).sum()
    }

    /// The status report (ST-38's CD status information; layout observed, `regs::report`):
    /// status, then the CD flag/repeat, CTL/ADR, TNO and IDX, then the 24-bit FAD.
    fn status_words(&self, periodic: bool) -> [u16; 4] {
        let st = self.drive.status | if periodic { regs::report::PERIODIC } else { 0 };
        let (ctl_adr, tno) = match self.disc.as_ref().and_then(|d| d.track_at(self.drive.fad)) {
            Some(t) => (if t.kind == TrackKind::Audio { 0x01 } else { 0x41 }, t.number),
            None => (0x41, 1),
        };
        // the repeat count in the low nibble of the CD flag/repeat byte (a model; no title is
        // seen reading it)
        [(st as u16) << 8 | self.drive.repeats as u16, (ctl_adr as u16) << 8 | tno as u16, 0x0100 | (self.drive.fad >> 16) as u16, self.drive.fad as u16]
    }

    /// Puts the periodic report in CR1-CR4 and raises SCDQ (TB#8: the report the block
    /// refreshes on its own; "the update timing for the SCDQ flag is the same").
    fn report(&mut self) {
        self.cr = self.status_words(true);
        self.hirq |= hirq::SCDQ;
    }

    /// An answer: the status in CR1's high byte and the given fields.
    fn answer(&mut self, cr: [u16; 4]) {
        self.cr = cr;
        self.cr[0] = (self.drive.status as u16) << 8 | (cr[0] & 0xFF);
    }

    /// A 16-bit read of `a` (A28-A0), or None where nothing is modelled.
    pub fn read16(&mut self, a: u32) -> Option<u16> {
        match a {
            regs::HIRQ => Some(self.hirq),
            regs::DATA => {
                self.moved += 1;
                Some(self.info.pop_front().unwrap_or(0))
            }
            _ => regs::CR.iter().position(|&r| r == a).map(|i| {
                if i == 3 {
                    self.answer_unread = false;
                }
                self.cr[i]
            }),
        }
    }

    /// A 32-bit read: the sector port, or None.
    pub fn read32(&mut self, a: u32) -> Option<u32> {
        (a == regs::SECTOR_DATA).then(|| {
            self.moved += 2;
            self.data.pop_front().unwrap_or(0)
        })
    }

    /// A 16-bit write; false where nothing is modelled.
    pub fn write16(&mut self, a: u32, v: u16, now: u64) -> bool {
        match a {
            regs::HIRQ => self.hirq &= v,
            _ => match regs::CR.iter().position(|&r| r == a) {
                Some(i) => {
                    self.cmd[i] = v;
                    if a == regs::ISSUE_ON {
                        self.command(now);
                    }
                }
                None => return false,
            },
        }
        true
    }

    /// Runs the command in `cmd` (answered at once; the response time is ST-38's 50-70 µs, well
    /// inside the library's polling).
    fn command(&mut self, now: u64) {
        let [c1, c2, c3, c4] = self.cmd;
        let code = (c1 >> 8) as u8;
        let sub = c1 as u8;
        let sel = (c3 >> 8) as usize;
        let count = c4 as usize;
        let mut done = 0;
        let st = self.status_words(false);
        match code {
            cmd::STATUS => self.answer(st),
            cmd::TOC => {
                self.info = self.toc.iter().copied().collect();
                self.answer([0, self.toc.len() as u16, 0, 0]);
                done |= hirq::DRDY;
            }
            cmd::SESSION => {
                // session 0: the disc (one session, its lead-out); session n: its first track
                // and its start. The first-track byte is observed (CR3 high); so is the start of
                // session 1 being 0: Guardian Heroes (USA) adds it to the TOC's FADs (answered
                // 150, it played 13Ch = 150 + 166 for the volume descriptor at 166).
                let lead_out = self.disc.as_ref().map_or(0, |d| d.lead_out());
                let (first, fad) = if sub == 0 { (1, lead_out) } else { (1, 0) };
                self.answer([0, 0, (first as u16) << 8 | (fad >> 16) as u16, fad as u16]);
            }
            cmd::INIT => {
                // ST-38 1.6: bit 0 a soft reset (what it clears: ST-38 §5.4 "host information")
                if sub & 1 != 0 {
                    self.reset_selectors();
                    self.drive.conn = NONE;
                    self.info.clear();
                    self.data.clear();
                    // the selectors were reset, as by 48h, which raises the same flag. Observed
                    // at run time: after 0401h a title polls HIRQ for 40h
                    done |= hirq::SELECTOR_DONE;
                }
                self.drive.double = sub & 0x10 == 0;
                self.answer(st);
            }
            cmd::END_TRANSFER => {
                // hypothesis: the answer carries the words transferred (CR2), which the library
                // compares with what it asked for
                self.info.clear();
                self.data.clear();
                let moved = std::mem::take(&mut self.moved);
                self.answer([0, moved as u16, 0, 0]);
                done |= hirq::TRANSFER_DONE;
            }
            cmd::PLAY => {
                let start = (c1 as u32 & 0xFF) << 16 | c2 as u32;
                let end = (c3 as u32 & 0xFF) << 16 | c4 as u32;
                let (fad, end_before) = (self.drive.fad, self.drive.end);
                if start != 0xFF_FFFF {
                    if start & 0x80_0000 != 0 {
                        self.drive.fad = start & 0x7F_FFFF;
                    } else if let Some(f) = self.track_position(start, false) {
                        self.drive.fad = f;
                    }
                    self.drive.start = self.drive.fad;
                }
                if end != 0xFF_FFFF {
                    if end & 0x80_0000 != 0 {
                        self.drive.end = self.drive.fad + (end & 0x7F_FFFF);
                    } else if let Some(f) = self.track_position(end, true) {
                        self.drive.end = f;
                    }
                }
                if start & 0x80_0000 == 0 || end & 0x80_0000 == 0 {
                    self.notes.push(format!(
                        "cdb: play by track {c1:04X} {c2:04X} {c3:04X} {c4:04X}: FAD {:X}-{:X}, mode {:02X}",
                        self.drive.fad,
                        self.drive.end,
                        c3 >> 8
                    ));
                }
                // the play mode (CR3 high): 7Fh keeps the maximum repeats (ST-38 3.5)
                let mode = (c3 >> 8) as u8;
                if mode != 0x7F {
                    self.drive.repeat_max = mode & 0x0F;
                }
                if mode != 0x7F || (start != 0xFF_FFFF && self.drive.fad != fad) || self.drive.end != end_before {
                    self.drive.repeats = 0;
                }
                self.drive.status = status::PLAY;
                self.hirq &= !hirq::PEND;
                // a model: the first sector one sector-time after the command
                self.next_sector = now + self.clock / if self.drive.double { 150 } else { 75 };
                self.answer(self.status_words(false));
            }
            cmd::SEEK => {
                // FFFFFFh: no new position (ST-38's "no change"); the drive pauses
                self.drive.status = status::PAUSE;
                self.next_sector = u64::MAX;
                self.answer(self.status_words(false));
            }
            cmd::CD_CONNECT => {
                // completes with the selector bit (the library clears 40h before it, observed)
                self.drive.conn = sel as u8;
                self.answer(st);
                done |= hirq::SELECTOR_DONE;
            }
            cmd::RESET_SELECTOR => {
                if sel == NONE as usize || sub != 0 {
                    self.reset_selectors();
                } else if sel < SELECTORS {
                    self.parts[sel].clear();
                }
                self.answer(st);
                done |= hirq::SELECTOR_DONE;
            }
            cmd::FILTER_MODE => {
                if let Some(f) = self.filters.get_mut(sel) {
                    f.mode = sub;
                }
                self.answer(st);
                done |= hirq::SELECTOR_DONE;
            }
            cmd::FILTER_RANGE => {
                if let Some(f) = self.filters.get_mut(sel) {
                    f.range = ((c1 as u32 & 0xFF) << 16 | c2 as u32, (c3 as u32 & 0xFF) << 16 | c4 as u32);
                }
                self.answer(st);
                done |= hirq::SELECTOR_DONE;
            }
            cmd::FILTER_SUBHEADER => {
                self.answer(st);
                done |= hirq::SELECTOR_DONE;
            }
            cmd::FILTER_CONNECTION => {
                if let Some(f) = self.filters.get_mut(sel) {
                    if sub & 1 != 0 {
                        f.true_to = (c2 >> 8) as u8;
                    }
                    if sub & 2 != 0 {
                        f.false_to = c2 as u8;
                    }
                }
                self.answer(st);
                done |= hirq::SELECTOR_DONE;
            }
            cmd::BUFFER_SIZE => {
                let free = BUFFER_SECTORS - self.buffered();
                self.answer([0, free as u16, (SELECTORS as u16) << 8, BUFFER_SECTORS as u16]);
            }
            cmd::SECTOR_COUNT => {
                let n = self.parts.get(sel).map_or(0, |p| p.len());
                self.answer([0, 0, 0, n as u16]);
            }
            cmd::CALC_ACTUAL_SIZE => {
                // whole sectors at the get length (60h; 0 = 2048 bytes, the only one modelled)
                let sp = c2 as usize;
                let n = self.parts.get(sel).map_or(0, |p| p.iter().skip(sp).take(count.max(1)).count());
                self.actual = (n * 1024) as u32;
                self.answer(st);
                done |= hirq::SELECTOR_DONE;
            }
            cmd::GET_ACTUAL_SIZE => {
                let w = self.actual;
                self.answer([(w >> 16) as u16 & 0xFF, w as u16, 0, 0]);
            }
            cmd::SECTOR_LENGTH => {
                self.len = (sub, (c2 >> 8) as u8);
                self.answer(st);
                done |= hirq::SELECTOR_DONE;
            }
            cmd::GET_SECTORS | cmd::GET_DELETE_SECTORS | cmd::DELETE_SECTORS => {
                let sp = c2 as usize;
                if let Some(p) = self.parts.get_mut(sel) {
                    let n = count.min(p.len().saturating_sub(sp));
                    if code != cmd::DELETE_SECTORS {
                        for s in p.iter().skip(sp).take(n) {
                            self.data.extend(s.user().chunks(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]])));
                        }
                        done |= hirq::DRDY;
                    }
                    if code != cmd::GET_SECTORS {
                        p.drain(sp..sp + n);
                    }
                }
                self.answer(st);
                if code != cmd::GET_SECTORS {
                    done |= hirq::TRANSFER_DONE;
                }
            }
            cmd::ABORT_FILE => {
                self.answer(st);
                done |= hirq::FILE_DONE;
            }
            _ => {
                self.notes.push(format!("cdb: unknown command {c1:04X} {c2:04X} {c3:04X} {c4:04X}"));
                self.answer(st);
            }
        }
        // EXPERIMENT (diagnostics only, off by default): PEACH_CDB_RESP_<code> = "cr1,cr2,cr3,cr4"
        // replaces an answer, to observe which field a title's library uses
        if let Ok(r) = std::env::var(format!("PEACH_CDB_RESP_{code:02X}")) {
            for (i, w) in r.split(',').enumerate().take(4) {
                self.cr[i] = u16::from_str_radix(w.trim(), 16).unwrap_or(0);
            }
        }
        // EXPERIMENT (diagnostics only, off by default): PEACH_CDB_CMDLOG=1 logs every command
        // but the status poll (00h) with its answer, where --trace-cdb's window would overflow
        if code != cmd::STATUS && std::env::var_os("PEACH_CDB_CMDLOG").is_some() {
            let [a1, a2, a3, a4] = self.cr;
            self.notes.push(format!(
                "cdb: cmd {c1:04X} {c2:04X} {c3:04X} {c4:04X} -> {a1:04X} {a2:04X} {a3:04X} {a4:04X} (conn {:02X}, buffered {}) at {now}",
                self.drive.conn,
                self.buffered()
            ));
        }
        self.hirq |= hirq::CMOK | done;
        // the answer stays until it is read; the drive's communication cycle goes on (TB#8: "after a
        // response is read by a command, the response is updated at the next CD drive
        // communication timing"). Observed at run time, 2026-10-20: a title polls
        // with commands faster than the cycle and waits for SCDQ, which restarting the cycle at
        // every command never raised.
        self.answer_unread = true;
    }

    fn reset_selectors(&mut self) {
        for (n, f) in self.filters.iter_mut().enumerate() {
            *f = Filter { range: (0, 0), mode: 0, true_to: n as u8, false_to: NONE };
        }
        for p in &mut self.parts {
            p.clear();
        }
    }

    /// TB#8's refresh period of the periodic report.
    fn report_period(&self) -> u64 {
        let ms_x10 = match (self.drive.status, self.drive.double) {
            (status::PLAY, true) => 67,
            (status::PLAY, false) => 133,
            _ => 167,
        };
        self.clock * ms_x10 / 10_000
    }

    /// Brings the block up to `now`: sectors read while playing, and the periodic report.
    pub fn advance(&mut self, now: u64) {
        while self.next_sector <= now {
            let t = self.next_sector;
            let audio = self.read_sector();
            // Choice: CD-DA plays at its own rate, 75 sectors a second (44.1 kHz), whatever the
            // read speed; the documents give no CD-DA speed (docs/CD-BLOCK.md)
            let per_second = if audio || !self.drive.double { 75 } else { 150 };
            self.next_sector = if self.drive.status == status::PLAY { t + self.clock / per_second } else { u64::MAX };
        }
        if self.next_report <= now {
            if !self.answer_unread {
                self.report();
            }
            self.next_report = now + self.report_period();
        }
    }

    /// One sector from the disc into the selector the CD device feeds (ST-38 §5.3); a CD-DA
    /// sector goes to the audio output instead. Returns whether the sector was CD-DA.
    fn read_sector(&mut self) -> bool {
        if self.drive.fad >= self.drive.end {
            // ST-38 4.2(4): repeat while under the maximum (0Fh: endless), else pause there
            let d = &mut self.drive;
            if d.repeat_max == 0x0F || d.repeats < d.repeat_max {
                d.repeats = (d.repeats + 1).min(0x0F);
                d.fad = d.start;
            } else {
                d.status = status::PAUSE;
                self.hirq |= hirq::PEND;
                return false;
            }
        }
        let Some(disc) = self.disc.as_mut() else { return false };
        // CD-DA sectors play to the audio output and are not buffered (a model; the documents
        // are silent). Observed at run time: a title starts its
        // music with the CD device still connected to filter 0, and on leaving the title it
        // drains partition 0 and runs what it holds; with the music's sectors there it ran them.
        // The output is the SCSP's external digital input (EXTS, ST-077 Fig 4.56; TB#2: CD-DA
        // passes the SCSP's DAC): 588 frames of 16-bit little-endian left, right (Red Book)
        if disc.track_at(self.drive.fad).is_some_and(|t| t.kind == TrackKind::Audio) {
            let mut raw = [0u8; SECTOR];
            let _ = disc.read_raw(self.drive.fad, &mut raw);
            for f in raw.chunks_exact(4) {
                self.audio.push_back([i16::from_le_bytes([f[0], f[1]]), i16::from_le_bytes([f[2], f[3]])]);
            }
            // a bounded queue: two sectors' worth of lag at most (the sound side drains it)
            while self.audio.len() > 2 * SECTOR / 4 {
                self.audio.pop_front();
            }
            self.drive.fad += 1;
            return true;
        }
        if self.buffered() >= BUFFER_SECTORS {
            // ST-38 4.2(5): a full buffer pauses the drive (it resumes when there is room)
            self.hirq |= hirq::BFUL;
            return false;
        }
        let mut raw = Box::new([0u8; SECTOR]);
        if let Some(disc) = self.disc.as_mut() {
            let _ = disc.read_raw(self.drive.fad, &mut raw);
        }
        let sector = Sector { fad: self.drive.fad, raw };
        self.drive.fad += 1;
        let mut at = self.drive.conn;
        // a chain of filters, each passing to its partition or on to the next filter
        for _ in 0..SELECTORS {
            let Some(f) = self.filters.get(at as usize).copied() else { return false };
            let (start, n) = f.range;
            if n == 0 || (start..start + n).contains(&sector.fad) {
                if let Some(p) = self.parts.get_mut(f.true_to as usize) {
                    p.push_back(sector);
                    self.hirq |= hirq::CSCT;
                }
                return false;
            }
            at = f.false_to;
        }
        false
    }
}

/// Save states (a module of its own: `Field::get` would shadow the collections' `get` here).
mod saved {
    use super::*;
    use crate::state::{Field, Reader, StateError, Writer};

    impl Default for Sector {
        fn default() -> Self {
            Sector { fad: 0, raw: Box::new([0; SECTOR]) }
        }
    }

    impl Field for Sector {
        fn put(&self, w: &mut Writer) {
            self.fad.put(w);
            w.bytes(&self.raw[..]);
        }
        fn get(&mut self, r: &mut Reader) -> Result<(), StateError> {
            self.fad.get(r)?;
            self.raw.copy_from_slice(r.take(SECTOR)?);
            Ok(())
        }
    }

    impl Field for Filter {
        fn put(&self, w: &mut Writer) {
            self.range.0.put(w);
            self.range.1.put(w);
            self.mode.put(w);
            self.true_to.put(w);
            self.false_to.put(w);
        }
        fn get(&mut self, r: &mut Reader) -> Result<(), StateError> {
            self.range.0.get(r)?;
            self.range.1.get(r)?;
            self.mode.get(r)?;
            self.true_to.get(r)?;
            self.false_to.get(r)
        }
    }

    impl Field for Drive {
        fn put(&self, w: &mut Writer) {
            self.status.put(w);
            self.fad.put(w);
            self.end.put(w);
            self.conn.put(w);
            self.double.put(w);
            self.start.put(w);
            self.repeat_max.put(w);
            self.repeats.put(w);
        }
        fn get(&mut self, r: &mut Reader) -> Result<(), StateError> {
            self.status.get(r)?;
            self.fad.get(r)?;
            self.end.get(r)?;
            self.conn.get(r)?;
            self.double.get(r)?;
            self.start.get(r)?;
            self.repeat_max.get(r)?;
            self.repeats.get(r)
        }
    }

    /// The block's state; the disc, its TOC and the clock belong to the machine, not the state.
    impl Field for Cdb {
        fn put(&self, w: &mut Writer) {
            self.hirq.put(w);
            self.cr.put(w);
            self.cmd.put(w);
            self.info.put(w);
            self.data.put(w);
            self.moved.put(w);
            self.drive.put(w);
            self.filters.put(w);
            self.parts.len().put(w);
            for p in &self.parts {
                p.put(w);
            }
            self.len.0.put(w);
            self.len.1.put(w);
            self.actual.put(w);
            self.next_sector.put(w);
            self.next_report.put(w);
            self.answer_unread.put(w);
            self.audio.put(w);
        }
        fn get(&mut self, r: &mut Reader) -> Result<(), StateError> {
            self.hirq.get(r)?;
            self.cr.get(r)?;
            self.cmd.get(r)?;
            Field::get(&mut self.info, r)?;
            Field::get(&mut self.data, r)?;
            self.moved.get(r)?;
            self.drive.get(r)?;
            self.filters.get(r)?;
            let mut n = 0usize;
            n.get(r)?;
            if n != SELECTORS {
                return Err(StateError::Section(*b"CDB "));
            }
            for p in &mut self.parts {
                Field::get(p, r)?;
            }
            self.len.0.get(r)?;
            self.len.1.get(r)?;
            self.actual.get(r)?;
            self.next_sector.get(r)?;
            self.next_report.get(r)?;
            self.answer_unread.get(r)?;
            Field::get(&mut self.audio, r)
        }
    }
}

/// The table of contents in the standard CD form (CTRL/ADR, then the FAD; the disc's addresses
/// are already frame addresses, track 1 at 150): tracks 1-99, then
/// three spares, as words. The library reads 4-byte entries and tests 40000000h, CTRL's
/// data-track bit (regs::cmd::TOC).
pub fn toc_words(disc: &Disc) -> Vec<u16> {
    let mut e = vec![0xFFFF_FFFFu32; 102];
    for t in &disc.tracks {
        let ctrl_adr: u32 = if t.kind == TrackKind::Audio { 0x01 } else { 0x41 };
        if (1..=99).contains(&t.number) {
            e[t.number as usize - 1] = ctrl_adr << 24 | t.start;
        }
    }
    e.iter().flat_map(|v| [(v >> 16) as u16, *v as u16]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Field, Reader, Writer};

    fn issue(cdb: &mut Cdb, cr: [u16; 4]) -> [u16; 4] {
        for (i, v) in cr.into_iter().enumerate() {
            cdb.write16(regs::CR[i], v, 0);
        }
        cdb.cr
    }

    #[test]
    fn the_actual_size_is_calculated_then_fetched() {
        let mut cdb = Cdb::default();
        cdb.parts[2].extend([Sector::default(), Sector::default()]);
        cdb.hirq = 0;
        issue(&mut cdb, [0x5200, 0, 0x0200, 2]);
        assert_ne!(cdb.hirq & hirq::SELECTOR_DONE, 0);
        // two 2048-byte sectors: 2048 words, in CR1 low and CR2
        let a = issue(&mut cdb, [0x5300, 0, 0, 0]);
        assert_eq!((a[0] & 0xFF, a[1]), (0, 0x800));
    }

    /// PLAY over an audio track sends its frames, in order and as left/right pairs, to the
    /// audio output (the SCSP's EXTS) at 75 sectors a second, whatever the read speed, and
    /// buffers nothing in the partitions.
    #[test]
    fn cd_da_plays_to_the_audio_output_at_its_own_rate() {
        // track 2: 4 sectors of frames (k, -k) for k = 0.. (16-bit little-endian, Red Book)
        let frames = 4 * SECTOR / 4;
        let pcm: Vec<u8> = (0..frames as i16).flat_map(|k| [k.to_le_bytes(), (-k).to_le_bytes()].concat()).collect();
        let disc = crate::disc::testdisc::build(&[0u8; 256], &[("0.BIN;1", vec![1; 10])], &[pcm]);
        let clock = 75 * 1000;
        let mut cdb = Cdb::with_disc(disc, clock);
        assert!(cdb.drive.double, "the drive reads at double speed");
        // PLAY from track 2 index 1 to its end (bit 23 clear: by track and index)
        issue(&mut cdb, [0x1000, 0x0201, 0x0000, 0x0201]);
        assert_eq!(cdb.drive.status, status::PLAY);
        let first = cdb.drive.fad;
        // the first sector lands one double-speed sector-time after the command, then one
        // 1x sector-time (1000 clocks) apart
        cdb.advance(500);
        assert_eq!(cdb.audio.len(), 588, "the first sector");
        cdb.advance(1000);
        assert_eq!(cdb.audio.len(), 588, "not yet the second (1x: 1000 clocks a sector)");
        cdb.advance(1500);
        assert_eq!(cdb.audio.len(), 2 * 588);
        assert_eq!(cdb.drive.fad, first + 2);
        let got: Vec<[i16; 2]> = cdb.audio.iter().copied().take(3).collect();
        assert_eq!(got, [[0, 0], [1, -1], [2, -2]]);
        assert!(cdb.parts.iter().all(|p| p.is_empty()), "CD-DA is not buffered");
    }

    #[test]
    fn the_state_reads_back() {
        let mut cdb = Cdb::default();
        let mut s = Sector { fad: 166, ..Sector::default() };
        s.raw[100] = 0x5A;
        cdb.parts[3].push_back(s);
        cdb.info.extend([1, 2, 3]);
        cdb.drive.fad = 4321;
        cdb.actual = 1024;
        let mut w = Writer::new();
        cdb.put(&mut w);
        let mut back = Cdb::default();
        Field::get(&mut back, &mut Reader::new(&w.buf)).unwrap();
        assert_eq!(back.parts[3][0].fad, 166);
        assert_eq!(back.parts[3][0].raw[100], 0x5A);
        assert_eq!(back.info, [1, 2, 3]);
        assert_eq!((back.drive, back.actual), (cdb.drive, 1024));
    }
}
