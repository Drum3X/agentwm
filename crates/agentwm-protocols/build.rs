// The protocols are read by wayland-scanner's macros, which cargo does not watch.
fn main() {
    println!("cargo:rerun-if-changed=protocols");
}
