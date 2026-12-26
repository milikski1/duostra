fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    winresource::WindowsResource::new()
        .set_icon("icon.ico")
        .set("ProductName", "Duostra")
        .set("FileDescription", "Duostra")
        .compile()
        .expect("Windows resource compiler (part of the Windows SDK)");
}
