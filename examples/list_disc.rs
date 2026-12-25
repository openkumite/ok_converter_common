//! Lists a disc image's tracks and the files of its data track: `cargo run --example list_disc --features disc -- IMAGE`.
use ok_converter_common::disc::{Disc, Iso};

fn main() -> anyhow::Result<()> {
    let path = std::env::args().nth(1).ok_or_else(|| anyhow::anyhow!("give a disc image"))?;
    let disc = Disc::open_path(std::path::Path::new(&path))?;
    println!("{}", disc.summary());
    let iso = Iso::open(disc.data()?)?;
    for (name, lba, size) in &iso.files {
        println!("{lba:>8} {size:>10} {name}");
    }
    Ok(())
}
