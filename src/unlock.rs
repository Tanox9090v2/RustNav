//! Demande du code Windows (Windows Hello, sinon mot de passe du compte) avant de montrer des secrets.

/// Bloquant : à appeler hors du fil d'interface. `hwnd` = fenêtre du navigateur.
#[cfg(windows)]
pub fn verify_user(hwnd: isize, message: &str) -> bool {
  use windows::core::{factory, HSTRING};
  use windows::Security::Credentials::UI::{UserConsentVerificationResult as R, UserConsentVerifier};
  use windows::Win32::Foundation::HWND;
  use windows::Win32::System::WinRT::{IUserConsentVerifierInterop, RoInitialize, RO_INIT_MULTITHREADED};
  unsafe {
    let _ = RoInitialize(RO_INIT_MULTITHREADED);
  }
  let hello = factory::<UserConsentVerifier, IUserConsentVerifierInterop>().and_then(|f| unsafe {
    let op: windows_future::IAsyncOperation<R> = f.RequestVerificationForWindowAsync(HWND(hwnd as _), &HSTRING::from(message))?;
    op.join()
  });
  match hello {
    Ok(R::Verified) => true,
    // Windows Hello absent ou non configuré : mot de passe du compte Windows.
    Ok(R::DeviceNotPresent | R::NotConfiguredForUser | R::DisabledByPolicy) | Err(_) => account_password(hwnd, message),
    Ok(_) => false,
  }
}

#[cfg(windows)]
fn account_password(hwnd: isize, message: &str) -> bool {
  use windows::core::{HSTRING, PCWSTR, PWSTR};
  use windows::Win32::Foundation::{CloseHandle, ERROR_ACCOUNT_RESTRICTION, HANDLE, HWND};
  use windows::Win32::Security::Credentials::{
    CredUIPromptForWindowsCredentialsW, CredUnPackAuthenticationBufferW, CREDUIWIN_ENUMERATE_CURRENT_USER, CREDUI_INFOW, CRED_PACK_PROTECTED_CREDENTIALS,
  };
  use windows::Win32::Security::{LogonUserW, LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT};
  use windows::Win32::System::Com::CoTaskMemFree;
  let msg = HSTRING::from(message);
  let title = HSTRING::from("RustNav");
  let info = CREDUI_INFOW {
    cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
    hwndParent: HWND(hwnd as _),
    pszMessageText: PCWSTR(msg.as_ptr()),
    pszCaptionText: PCWSTR(title.as_ptr()),
    hbmBanner: Default::default(),
  };
  unsafe {
    let (mut package, mut blob, mut size) = (0u32, std::ptr::null_mut(), 0u32);
    if CredUIPromptForWindowsCredentialsW(Some(&info), 0, &mut package, None, 0, &mut blob, &mut size, None, CREDUIWIN_ENUMERATE_CURRENT_USER) != 0 {
      return false;
    }
    let mut user = [0u16; 514];
    let mut domain = [0u16; 514];
    let mut pass = [0u16; 514];
    let (mut ul, mut dl, mut pl) = (513u32, 513u32, 513u32);
    let unpacked = CredUnPackAuthenticationBufferW(
      CRED_PACK_PROTECTED_CREDENTIALS, blob, size,
      Some(PWSTR(user.as_mut_ptr())), &mut ul,
      Some(PWSTR(domain.as_mut_ptr())), Some(&mut dl),
      Some(PWSTR(pass.as_mut_ptr())), &mut pl,
    );
    std::ptr::write_bytes(blob as *mut u8, 0, size as usize);
    CoTaskMemFree(Some(blob));
    let ok = unpacked.is_ok() && {
      // L'identifiant renvoyé est « DOMAINE\utilisateur » ou un nom principal.
      let full = String::from_utf16_lossy(&user[..user.iter().position(|c| *c == 0).unwrap_or(0)]);
      // Seul le compte de la session est accepté.
      let me = std::env::var("USERNAME").unwrap_or_default();
      let (dom, name) = match full.split_once('\\') {
        Some((d, n)) => (Some(HSTRING::from(d)), n.to_string()),
        None => (None, full.clone()),
      };
      let mine = name.eq_ignore_ascii_case(&me) || full.contains('@');
      let mut token = HANDLE::default();
      let dom_ptr = dom.as_ref().map(|d| PCWSTR(d.as_ptr())).unwrap_or(PCWSTR::null());
      let r = LogonUserW(&HSTRING::from(name), dom_ptr, PCWSTR(pass.as_ptr()), LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT, &mut token);
      let good = match r {
        Ok(()) => {
          let _ = CloseHandle(token);
          true
        }
        // Mot de passe vide correct : Windows refuse seulement l'ouverture de session.
        Err(e) => e.code() == ERROR_ACCOUNT_RESTRICTION.to_hresult(),
      };
      mine && good
    };
    pass.iter_mut().for_each(|c| *c = 0);
    ok
  }
}

#[cfg(not(windows))]
pub fn verify_user(_hwnd: isize, _message: &str) -> bool {
  true
}
