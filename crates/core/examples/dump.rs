//! Друкує розібраний розклад: cargo run --example dump -- файл.xlsx [спеціалізація]

use lumenis_core::schedule::{read, Profile};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("вкажи шлях до .xlsx");
    let profile = args.next().map(|specialization| Profile {
        specialization,
        ..Default::default()
    });
    let schedule = read(path.as_ref(), profile.as_ref(), 2026).unwrap();
    println!("{}", serde_json::to_string_pretty(&schedule).unwrap());
}
