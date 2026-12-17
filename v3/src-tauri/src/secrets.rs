//! Secrets (the OpenAI API key) live in the operating system's password
//! store, not in the SQLite file: Windows Credential Manager, macOS
//! Keychain, or the Secret Service (GNOME Keyring / KWallet) on Linux.
//!
//! When no store is available (Android, a Linux session without a keyring
//! daemon) the value stays in the settings table as before, so the feature
//! keeps working everywhere. `Database` decides; this module only talks to
//! the store.

/// Setting names that are secrets.
pub const SECRET_SETTINGS: &[&str] = &["openai_api_key"];

pub fn is_secret(key: &str) -> bool {
    SECRET_SETTINGS.contains(&key)
}

/// Service name the entries are filed under in the OS store.
#[cfg(not(any(test, target_os = "android", target_os = "ios")))]
const SERVICE: &str = "com.ytdl.desktop";

/// `Ok(None)`: stored nowhere yet. `Err`: no usable store on this system.
pub fn get(name: &str) -> Result<Option<String>, String> {
    backend::get(name)
}

/// Stores `value`; an empty value removes the entry.
pub fn set(name: &str, value: &str) -> Result<(), String> {
    backend::set(name, value)
}

#[cfg(not(any(test, target_os = "android", target_os = "ios")))]
mod backend {
    use super::SERVICE;

    fn entry(name: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, name).map_err(|e| e.to_string())
    }

    pub fn get(name: &str) -> Result<Option<String>, String> {
        match entry(name)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn set(name: &str, value: &str) -> Result<(), String> {
        let entry = entry(name)?;
        if value.is_empty() {
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        } else {
            entry.set_password(value).map_err(|e| e.to_string())
        }
    }
}

/// Android/iOS: app data is already private to the app; no OS store is used.
#[cfg(all(not(test), any(target_os = "android", target_os = "ios")))]
mod backend {
    pub fn get(_name: &str) -> Result<Option<String>, String> {
        Err("no system password store on this platform".into())
    }

    pub fn set(_name: &str, _value: &str) -> Result<(), String> {
        Err("no system password store on this platform".into())
    }
}

/// Tests never touch the real password store: an in-memory one per thread,
/// which a test can switch off to simulate a system without a store.
#[cfg(test)]
pub(crate) mod backend {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static STORE: RefCell<Option<HashMap<String, String>>> = RefCell::new(Some(HashMap::new()));
    }

    pub fn available(on: bool) {
        STORE.with(|s| *s.borrow_mut() = on.then(HashMap::new));
    }

    pub fn get(name: &str) -> Result<Option<String>, String> {
        STORE.with(|s| match &*s.borrow() {
            Some(map) => Ok(map.get(name).cloned()),
            None => Err("no store".into()),
        })
    }

    pub fn set(name: &str, value: &str) -> Result<(), String> {
        STORE.with(|s| match &mut *s.borrow_mut() {
            Some(map) => {
                if value.is_empty() {
                    map.remove(name);
                } else {
                    map.insert(name.to_string(), value.to_string());
                }
                Ok(())
            }
            None => Err("no store".into()),
        })
    }
}
