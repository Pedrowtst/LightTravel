// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Keys of the person for the services that LightTravel asks. They lie in the Credential Manager of Windows, which locks them
//! with the person's own Windows account, and shows and deletes them, too.

use std::ptr;

use windows::Win32::Security::Credentials::*;
use windows::core::{HSTRING, PWSTR};

/// The services, by the names under which their keys lie there.
pub const CLAUDE: &str = "Claude";
pub const GEMINI: &str = "Gemini";

const LONGEST: usize = 512; // bytes

fn place(service: &str) -> HSTRING {
    HSTRING::from(format!("LightTravel/{service}"))
}

/// Whose key it is, by how it begins. Nothing for what is no key at all.
pub fn service_of(key: &str) -> Option<&'static str> {
    let is_a_key = (20..=LONGEST).contains(&key.len()) && key.bytes().all(|sign| sign.is_ascii_graphic());
    is_a_key.then(|| if key.starts_with("sk-ant-") { CLAUDE } else { GEMINI })
}

/// Empty when there is none. One from before this was called LightTravel moves along.
pub fn read(service: &str) -> String {
    let key = kept_at(&place(service));
    if !key.is_empty() {
        return key;
    }
    let before = before(service);
    let old = kept_at(&before);
    if !old.is_empty() && save(service, &old).is_ok() {
        forget_at(&before);
    }
    old
}

fn before(service: &str) -> HSTRING {
    HSTRING::from(format!("Lightsuit/{service}"))
}

fn kept_at(place: &HSTRING) -> String {
    let mut found = ptr::null_mut();
    // SAFETY: Windows gives a credential of its own, which stays until CredFree().
    unsafe {
        if CredReadW(place, CRED_TYPE_GENERIC, None, &mut found).is_err() || found.is_null() {
            return String::new();
        }
        let (start, size) = ((*found).CredentialBlob, (*found).CredentialBlobSize as usize);
        let bytes = if start.is_null() { vec![] } else { std::slice::from_raw_parts(start, size).to_vec() };
        CredFree(found.cast());
        String::from_utf8(bytes).unwrap_or_default().trim().to_owned()
    }
}

pub fn save(service: &str, key: &str) -> Result<(), String> {
    save_at(&place(service), key)
}

fn save_at(place: &HSTRING, key: &str) -> Result<(), String> {
    let (mut place, mut user) = (wide(place), wide(&HSTRING::from("LightTravel")));
    let mut bytes = key.as_bytes().to_vec();
    let new = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(place.as_mut_ptr()),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(user.as_mut_ptr()),
        ..Default::default()
    };
    // SAFETY: everything that it points to lives until the end of this function.
    unsafe { CredWriteW(&new, 0) }.map_err(|why| why.message())
}

/// It is fine when there is none.
pub fn forget(service: &str) {
    forget_at(&place(service));
}

fn forget_at(place: &HSTRING) {
    // SAFETY: only the name is read.
    let _ = unsafe { CredDeleteW(place, CRED_TYPE_GENERIC, None) };
}

fn wide(text: &HSTRING) -> Vec<u16> {
    text.iter().copied().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_kept_changed_and_forgotten() {
        let service = format!("a test, number {}", std::process::id());
        assert_eq!(read(&service), "");
        save(&service, "the first one").unwrap();
        save(&service, "the second one, with a ç").unwrap();
        assert_eq!(read(&service), "the second one, with a ç");
        forget(&service);
        forget(&service);
        assert_eq!(read(&service), "");
    }

    #[test]
    fn a_key_from_before_the_name_moves_along() {
        let service = format!("an older test, number {}", std::process::id());
        save_at(&before(&service), "an old one").unwrap();
        assert_eq!((read(&service).as_str(), kept_at(&before(&service)).as_str()), ("an old one", ""));
        assert_eq!(read(&service), "an old one");
        forget(&service);
        assert_eq!(read(&service), "");
    }

    #[test]
    fn a_key_says_whose_it_is() {
        let made_up = "x".repeat(40);
        assert_eq!(service_of(&format!("sk-ant-{made_up}")), Some(CLAUDE));
        assert_eq!(service_of(&made_up), Some(GEMINI));
        assert_eq!((service_of("short"), service_of(&format!("{made_up} {made_up}"))), (None, None));
    }
}
