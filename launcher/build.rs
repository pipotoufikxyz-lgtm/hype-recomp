fn main() {
    let mut r = winresource::WindowsResource::new();
    r.set_icon("icon.ico").set("ProductName", "Hype Launcher").set("FileDescription", "Hype Launcher").set("LegalCopyright", "MIT licence, contains no game files");
    r.set_manifest(include_str!("app.manifest"));
    r.compile().expect("the icon could not be added");
    println!("cargo:rerun-if-changed=ui");
}
