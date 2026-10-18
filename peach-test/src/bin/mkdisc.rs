//! `peach-mkdisc`: builds one of our own test discs (`<out>.bin` + `<out>.cue`): the system area
//! with our IP.BIN (our header, then our own IP code; never Sega's security code), then an
//! ISO9660 volume whose first file is the first-read program.

use clap::Parser;
use peach_core::disc::{DATA, ip, testdisc};
use std::path::PathBuf;

#[derive(Parser)]
#[command(about = "Build a Peach test disc")]
struct Args {
    /// The first-read program (a flat binary, loaded at --load).
    #[arg(long)]
    first: PathBuf,
    /// Our IP code (a flat binary placed after the 256-byte header), if any.
    #[arg(long)]
    ip_code: Option<PathBuf>,
    /// Where the first-read program is loaded.
    #[arg(long, default_value = "06004000", value_parser = hex)]
    load: u32,
    /// The file name the first-read program gets on the disc.
    #[arg(long, default_value = "0.BIN")]
    name: String,
    #[arg(long, default_value = "PEACH TEST")]
    title: String,
    #[arg(long, default_value = "PEACH-0000")]
    product: String,
    #[arg(long, default_value = "JTUE")]
    areas: String,
    /// The release date written in the header (fixed, so builds are reproducible).
    #[arg(long, default_value = "20261018")]
    date: String,
    /// Output path without extension: writes <out>.bin and <out>.cue.
    #[arg(long)]
    out: PathBuf,
}

fn hex(s: &str) -> Result<u32, String> {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).map_err(|e| e.to_string())
}

fn main() -> anyhow::Result<()> {
    let a = Args::parse();
    let first = std::fs::read(&a.first)?;
    let code = match &a.ip_code {
        Some(p) => std::fs::read(p)?,
        None => Vec::new(),
    };
    let ip_size = (ip::HEADER + code.len()).next_multiple_of(DATA);
    anyhow::ensure!(ip_size <= 16 * DATA, "IP.BIN of {ip_size} bytes overflows the system area");
    let header = ip::IpHeader {
        maker: "PEACH".into(),
        product: a.product.clone(),
        version: "V1.000".into(),
        date: a.date.clone(),
        device: "CD-1/1".into(),
        areas: a.areas.clone(),
        peripherals: "J".into(),
        title: a.title.clone(),
        ip_size: ip_size as u32,
        master_stack: 0,
        slave_stack: 0,
        first_read_addr: a.load,
        first_read_size: 0,
    };
    let mut ipbin = vec![0u8; ip_size];
    header.write(&mut ipbin).map_err(anyhow::Error::msg)?;
    ipbin[ip::HEADER..ip::HEADER + code.len()].copy_from_slice(&code);
    let file_name = format!("{};1", a.name.to_ascii_uppercase());
    let track = testdisc::data_track(&ipbin, &a.title.replace(' ', "_"), &[(file_name.as_str(), first)]);
    let bin = a.out.with_extension("bin");
    let stem = bin.file_name().unwrap().to_string_lossy().to_string();
    std::fs::write(&bin, &track)?;
    std::fs::write(a.out.with_extension("cue"), testdisc::cue_sheet(&stem, &[]))?;
    println!("{} ({} sectors)", bin.display(), track.len() / peach_core::disc::SECTOR);
    Ok(())
}
