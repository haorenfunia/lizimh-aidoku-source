use aidoku::imports::defaults::{DefaultValue, defaults_get, defaults_set};
use alloc::string::String;

pub fn get(key: &str) -> String {
    defaults_get(key).unwrap_or_default()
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
    if defaults_get::<bool>("accountLogin") == Some(true) {
        defaults_set("cachedToken", DefaultValue::Null)
    } else {
        clear_account()
    }
}
