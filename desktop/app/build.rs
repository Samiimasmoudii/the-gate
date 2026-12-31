fn main() {
    // The screen is built into the program, so a change there must rebuild it.
    println!("cargo:rerun-if-changed=ui");
    tauri_build::build()
}
