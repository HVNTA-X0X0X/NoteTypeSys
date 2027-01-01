//! For Windows targets, embeds the icon, version info and the "run as administrator" manifest.
//! The NoteTypeSys program itself is appended after linking with `notesys-pack`.
fn main() {
    println!("cargo:rerun-if-changed=setup.rc");
    println!("cargo:rerun-if-changed=setup.manifest");
    println!("cargo:rerun-if-changed=../../assets/brand/notesys.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("PROFILE").as_deref() == Ok("release")
    {
        let _ = embed_resource::compile("setup.rc", embed_resource::NONE).manifest_optional();
    }
    // Setup lies among downloads. Windows takes the libraries it starts with from System32 only.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
}
