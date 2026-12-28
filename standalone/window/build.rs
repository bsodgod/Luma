fn main() {
    println!("cargo:rerun-if-changed=luma.ico");
    // GPUI shows the icon with number 1 in the window and the taskbar.
    embed_resource::compile("luma.rc", embed_resource::NONE).manifest_optional().unwrap();
}
