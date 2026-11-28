fn main() {
    println!("cargo:rerun-if-changed=../../src-tauri/icons/icon.ico");
    let mut res = tauri_winres::WindowsResource::new();
    res.set_icon("../../src-tauri/icons/icon.ico")
        .set("ProductName", "Hindsight")
        .set("FileDescription", "Hindsight Setup")
        .set("CompanyName", "Hindsight")
        .set("LegalCopyright", "Copyright (c) 2026 Hindsight. All rights reserved.");
    if let Err(e) = res.compile_for(&["hindsight-setup"]) {
        panic!("resources: {e}");
    }
}
