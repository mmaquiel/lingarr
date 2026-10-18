//! No catalog reference: Cargo links no language or ICU code into this binary.
//! Build with the same release profile and target as `size`.
fn main() {
    let code = std::env::args().nth(1).unwrap_or_else(|| "zh-TW".into());
    println!("{code}");
}
