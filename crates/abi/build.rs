fn main() {
  let root = std::env::var("CARGO_MANIFEST_DIR").unwrap();
  println!("cargo:records={root}/src/terminal/records.rs");
}
