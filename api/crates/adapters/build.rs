// Migrations are embedded at compile time, and Cargo does not watch them on its own.
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
