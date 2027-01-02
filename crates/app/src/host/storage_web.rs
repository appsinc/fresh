//! Browser `localStorage` and `sessionStorage` helpers for `wasm32`.

fn local() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn session() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok().flatten()
}

pub(crate) fn local_get(key: &str) -> Option<String> {
    local()?.get_item(key).ok().flatten()
}

pub(crate) fn local_set(key: &str, value: &str) -> Result<(), String> {
    let store = local().ok_or_else(|| "localStorage is unavailable".to_owned())?;
    store
        .set_item(key, value)
        .map_err(|_| "could not write to localStorage".to_owned())
}

pub(crate) fn local_remove(key: &str) {
    if let Some(store) = local() {
        let _ = store.remove_item(key);
    }
}

pub(crate) fn session_get(key: &str) -> Option<String> {
    session()?.get_item(key).ok().flatten()
}

pub(crate) fn session_set(key: &str, value: &str) -> Result<(), String> {
    let store = session().ok_or_else(|| "sessionStorage is unavailable".to_owned())?;
    store
        .set_item(key, value)
        .map_err(|_| "could not write to sessionStorage".to_owned())
}

pub(crate) fn session_remove(key: &str) {
    if let Some(store) = session() {
        let _ = store.remove_item(key);
    }
}
