use std::env;
use std::path::{Path, PathBuf};

/// Lit `version = "x.y.z"` dans la section [package] du Cargo.toml racine.
fn root_version(cargo_toml: &Path) -> String {
    let txt = std::fs::read_to_string(cargo_toml)
        .unwrap_or_else(|e| panic!("lecture de {} impossible : {e}", cargo_toml.display()));
    let txt = txt.trim_start_matches('\u{feff}');
    let mut in_pkg = false;
    for line in txt.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_pkg = l == "[package]";
            continue;
        }
        if in_pkg {
            if let Some(rest) = l.strip_prefix("version") {
                let rest = rest.trim_start();
                if let Some(v) = rest.strip_prefix('=') {
                    let v = v.trim().trim_matches('"').trim_matches('\'');
                    if !v.is_empty() {
                        return v.to_string();
                    }
                }
            }
        }
    }
    panic!("version introuvable dans [package] de {}", cargo_toml.display());
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root_toml = manifest_dir.join("..").join("Cargo.toml");
    println!("cargo:rerun-if-changed={}", root_toml.display());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/setup.ico");
    println!("cargo:rerun-if-changed=assets/setup.manifest");
    println!("cargo:rerun-if-env-changed=RUSTNAV_PAYLOAD");

    let version = root_version(&root_toml);
    println!("cargo:rustc-env=RUSTNAV_VERSION={version}");

    // Charge utile : l'exe du navigateur, embarque via include_bytes!.
    let payload = match env::var("RUSTNAV_PAYLOAD") {
        Ok(p) if !p.trim().is_empty() => {
            let p = PathBuf::from(p.trim());
            if p.is_absolute() { p } else { manifest_dir.join(p) }
        }
        _ => manifest_dir.join("..").join("target").join("release").join("rustnav.exe"),
    };
    let payload = payload.canonicalize().unwrap_or_else(|_| {
        panic!(
            "charge utile introuvable : {} (compilez d'abord le navigateur ou definissez RUSTNAV_PAYLOAD)",
            payload.display()
        )
    });
    println!("cargo:rerun-if-changed={}", payload.display());
    // canonicalize() renvoie un chemin \\?\ : accepte par include_bytes!.
    println!("cargo:rustc-env=RUSTNAV_PAYLOAD_PATH={}", payload.display());

    // Installateur universel : deux charges utiles en plus (ARM64 et x86), la principale est x64.
    println!("cargo:rustc-check-cfg=cfg(universal)");
    println!("cargo:rerun-if-env-changed=RUSTNAV_PAYLOAD_ARM64");
    println!("cargo:rerun-if-env-changed=RUSTNAV_PAYLOAD_X86");
    let extra = |name: &str| {
        env::var(name).ok().filter(|p| !p.trim().is_empty()).map(|p| {
            let p = PathBuf::from(p.trim()).canonicalize().unwrap_or_else(|_| panic!("{name} introuvable : {p}"));
            println!("cargo:rerun-if-changed={}", p.display());
            p
        })
    };
    if let (Some(arm), Some(x86)) = (extra("RUSTNAV_PAYLOAD_ARM64"), extra("RUSTNAV_PAYLOAD_X86")) {
        println!("cargo:rustc-cfg=universal");
        println!("cargo:rustc-env=RUSTNAV_ARM64_PATH={}", arm.display());
        println!("cargo:rustc-env=RUSTNAV_X86_PATH={}", x86.display());
    }

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut parts: Vec<u64> = version
            .split(|c: char| c == '.' || c == '-' || c == '+')
            .take(3)
            .map(|s| s.parse().unwrap_or(0))
            .collect();
        parts.resize(4, 0);
        let packed = (parts[0] << 48) | (parts[1] << 32) | (parts[2] << 16) | parts[3];

        let mut res = winresource::WindowsResource::new();
        let kit = r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.22621.0\x64";
        if Path::new(kit).join("rc.exe").exists() {
            res.set_toolkit_path(kit);
        }
        res.set_icon("assets/setup.ico")
            .set_manifest_file("assets/setup.manifest")
            .set_language(0x040C) // fr-FR
            .set("ProductName", "RustNav")
            .set("FileDescription", &format!("Installateur RustNav {version}"))
            .set("CompanyName", "Tanox9090")
            .set("LegalCopyright", "© Tanox9090")
            .set("OriginalFilename", "rustnav-setup.exe")
            .set("InternalName", "rustnav-setup")
            .set("ProductVersion", &version)
            .set("FileVersion", &version)
            .set("Comments", "https://github.com/Tanox9090v2/RustNav")
            .set_version_info(winresource::VersionInfo::FILEVERSION, packed)
            .set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed);
        res.compile().expect("compilation des ressources (rc.exe) echouee");
    }
}
