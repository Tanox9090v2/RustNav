//! Métadonnées Windows de l'exécutable : VERSIONINFO, icône et manifeste d'application.

fn main() {
  println!("cargo:rerun-if-changed=build.rs");
  println!("cargo:rerun-if-changed=assets/rustnav.ico");
  println!("cargo:rerun-if-changed=assets/rustnav.manifest");
  if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
    return;
  }
  let mut res = winresource::WindowsResource::new();
  res
    .set_icon("assets/rustnav.ico")
    .set_manifest_file("assets/rustnav.manifest")
    .set("ProductName", "RustNav")
    .set("FileDescription", "RustNav — navigateur web")
    .set("CompanyName", "Tanox9090")
    .set("LegalCopyright", "© 2026 Tanox. Tous droits réservés.")
    .set("OriginalFilename", "rustnav.exe")
    .set("InternalName", "rustnav")
    .set_language(0x040c);
  if let Err(e) = res.compile() {
    panic!("compilation des ressources Windows impossible : {}", e);
  }
}
