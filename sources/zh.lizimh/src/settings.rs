use aidoku::imports::defaults::{DefaultValue, defaults_get, defaults_set};
use alloc::string::String;

pub fn get(key: &str) -> String {
    defaults_get(key).unwrap_or_default()
}
pub fn get_bool(key: &str, default: bool) -> bool {
    if let Some(value) = defaults_get::<bool>(key) {
        return value;
    }
    match get(key).trim() {
        "true" | "1" => true,
        "false" | "0" => false,
        _ => default,
    }
}
pub fn set(key: &str, value: &str) {
    defaults_set(key, DefaultValue::String(value.into()))
}
pub fn clear_account() {
    for key in ["cachedToken", "savedEmail", "savedPassword"] {
        defaults_set(key, DefaultValue::Null)
    }
}
pub fn account_changed() {
    if get("accountLogin").trim().is_empty() {
        clear_account()
    }
}
pub fn credentials() -> (String, String) {
    let email = get("savedEmail");
    let password = get("savedPassword");
    if email.trim().is_empty() || password.is_empty() {
        // Recover the native credential pair after upgrading from v1.
        return (
            get("accountLogin.username").trim().into(),
            get("accountLogin.password"),
        );
    }
    (email, password)
}
