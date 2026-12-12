fn main() {
    println!("cargo:rerun-if-changed=src/settings.c");
    let gtk = pkg_config::Config::new()
        .atleast_version("4.10")
        .probe("gtk4")
        .expect("GTK 4 development files");
    cc::Build::new()
        .includes(gtk.include_paths)
        .file("src/settings.c")
        .compile("settings");
}
