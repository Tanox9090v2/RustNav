//! Runtime Microsoft Edge WebView2 (Evergreen) : détection et installation par le
//! programme d'amorçage officiel, dont la signature Microsoft est vérifiée avant exécution.

use std::ffi::c_void;
use std::fs;
use std::path::Path;
use std::process::Command;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, INVALID_HANDLE_VALUE};
use windows::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows::Win32::Security::WinTrust::*;
use windows::Win32::System::Com::Urlmon::URLDownloadToFileW;
use windows::Win32::System::Registry::*;

/// Programme d'amorçage officiel (« Evergreen Bootstrapper »).
const BOOTSTRAPPER_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
/// Page de téléchargement manuel, citée dans les messages d'erreur.
const MANUAL_URL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";
const CLIENT_KEY: &str = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
const SIGNER: &str = "Microsoft Corporation";

/// Une valeur `pv` absente, vide ou nulle signifie « non installé » (documentation Microsoft).
fn version_ok(pv: &str) -> bool {
    !pv.is_empty() && pv != "0.0.0.0"
}

fn read_pv(root: HKEY, key: &str, flags: REG_ROUTINE_FLAGS) -> Option<String> {
    let mut buf = [0u16; 128];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from("pv"),
            RRF_RT_REG_SZ | flags,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if r.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

pub fn installed() -> bool {
    // La vue 32 bits de HKLM\SOFTWARE est WOW6432Node sur un Windows 64 bits.
    let machine = read_pv(HKEY_LOCAL_MACHINE, &format!(r"SOFTWARE\{CLIENT_KEY}"), RRF_SUBKEY_WOW6432KEY);
    let user = read_pv(HKEY_CURRENT_USER, &format!(r"Software\{CLIENT_KEY}"), REG_ROUTINE_FLAGS(0));
    machine.iter().chain(user.iter()).any(|v| version_ok(v))
}

/// Signature Authenticode valide ET signataire Microsoft.
fn signed_by_microsoft(file: &Path) -> bool {
    let path = HSTRING::from(file.as_os_str());
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        dwStateAction: WTD_STATEACTION_VERIFY,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let window = HWND(INVALID_HANDLE_VALUE.0);
    unsafe {
        let trusted = WinVerifyTrust(window, &mut action, &mut data as *mut _ as *mut c_void) == 0;
        let mut microsoft = false;
        if trusted {
            let prov = WTHelperProvDataFromStateData(data.hWVTStateData);
            if !prov.is_null() {
                let signer = WTHelperGetProvSignerFromChain(prov, 0, false, 0);
                if !signer.is_null() && (*signer).csCertChain > 0 && !(*signer).pasCertChain.is_null() {
                    let cert = (*(*signer).pasCertChain).pCert;
                    let mut name = [0u16; 256];
                    let n = CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut name));
                    microsoft = n > 1 && String::from_utf16_lossy(&name[..n as usize - 1]) == SIGNER;
                }
            }
        }
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrust(window, &mut action, &mut data as *mut _ as *mut c_void);
        microsoft
    }
}

fn download_and_run(dir: &Path) -> Result<(), String> {
    let exe = dir.join("MicrosoftEdgeWebview2Setup.exe");
    unsafe { URLDownloadToFileW(None, &HSTRING::from(BOOTSTRAPPER_URL), &HSTRING::from(exe.as_os_str()), 0, None) }
        .map_err(|e| format!("téléchargement impossible, vérifiez la connexion Internet ({})", e.message()))?;
    if !signed_by_microsoft(&exe) {
        return Err("le fichier téléchargé n'est pas signé par Microsoft ; il n'a pas été exécuté".into());
    }
    let status = Command::new(&exe)
        .args(["/silent", "/install"])
        .current_dir(dir)
        .status()
        .map_err(|e| format!("lancement impossible ({e})"))?;
    if installed() {
        Ok(())
    } else {
        Err(format!("le programme de Microsoft a échoué (code {})", status.code().unwrap_or(-1)))
    }
}

pub fn install() -> Result<(), String> {
    // Dossier neuf : aucune DLL déposée à l'avance à côté de l'exécutable téléchargé.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("rustnav-webview2-{}-{stamp}", std::process::id()));
    let result = fs::create_dir(&dir)
        .map_err(|e| format!("dossier temporaire impossible à créer ({e})"))
        .and_then(|_| {
            let r = download_and_run(&dir);
            let _ = fs::remove_dir_all(&dir);
            r
        });
    result.map_err(|e| {
        format!("RustNav a besoin du composant Microsoft WebView2, qui n'a pas pu être installé : {e}.\n\nInstallez-le depuis {MANUAL_URL} puis relancez cet installateur.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(version_ok("128.0.2739.42"));
        assert!(!version_ok("") && !version_ok("0.0.0.0"));
    }

    #[test]
    fn signature_refusee_pour_un_fichier_non_signe() {
        let me = std::env::current_exe().unwrap();
        assert!(!signed_by_microsoft(&me));
    }

    /// Télécharge le vrai programme d'amorçage et vérifie sa signature, sans l'exécuter.
    #[test]
    #[ignore = "réseau"]
    fn bootstrapper_officiel_signe() {
        let exe = std::env::temp_dir().join(format!("rn-wv2-test-{}.exe", std::process::id()));
        unsafe { URLDownloadToFileW(None, &HSTRING::from(BOOTSTRAPPER_URL), &HSTRING::from(exe.as_os_str()), 0, None) }.unwrap();
        let ok = signed_by_microsoft(&exe);
        let _ = fs::remove_file(&exe);
        assert!(ok);
    }

    #[test]
    #[ignore = "dépend de la machine"]
    fn detecte_le_runtime_present() {
        assert!(installed());
    }
}
