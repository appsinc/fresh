//! Browser file download and file picker helpers for `wasm32`.

#[cfg(target_arch = "wasm32")]
use std::sync::mpsc::Receiver;

/// Trigger a browser file download from raw bytes via `Blob` + `<a download>`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn trigger_download(filename: &str, mime: &str, bytes: &[u8]) -> Result<(), String> {
    use wasm_bindgen::JsCast;

    let window = web_sys::window().ok_or_else(|| "no browser window".to_owned())?;
    let document = window
        .document()
        .ok_or_else(|| "no browser document".to_owned())?;

    let uint8 = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::new();
    parts.push(&uint8.buffer());

    let props = web_sys::BlobPropertyBag::new();
    props.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &props)
        .map_err(|_| "could not create download blob".to_owned())?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|_| "could not create object URL".to_owned())?;

    let anchor: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(|_| "could not create download link".to_owned())?
        .dyn_into()
        .map_err(|_| "element was not an anchor".to_owned())?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    anchor.click();

    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}

/// Open a browser `<input type="file">` picker and deliver `(filename, bytes)`
/// over a channel, waking Rune when the read completes.
#[cfg(target_arch = "wasm32")]
pub(crate) fn pick_file(
    accept: &str,
    waker: Option<rune::Waker>,
) -> Receiver<Option<(String, Vec<u8>)>> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    let (tx, rx) = std::sync::mpsc::channel();
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        let _ = tx.send(None);
        return rx;
    };
    let Ok(el) = document.create_element("input") else {
        let _ = tx.send(None);
        return rx;
    };
    let Ok(input) = el.dyn_into::<web_sys::HtmlInputElement>() else {
        let _ = tx.send(None);
        return rx;
    };
    input.set_type("file");
    if !accept.is_empty() {
        input.set_accept(accept);
    }

    let input_for_change = input.clone();
    let onchange = Closure::once(move |_event: web_sys::Event| {
        let Some(files) = input_for_change.files() else {
            let _ = tx.send(None);
            if let Some(w) = waker {
                w();
            }
            return;
        };
        let Some(file) = files.get(0) else {
            let _ = tx.send(None);
            if let Some(w) = waker {
                w();
            }
            return;
        };
        let name = file.name();
        let Ok(reader) = web_sys::FileReader::new() else {
            let _ = tx.send(None);
            if let Some(w) = waker {
                w();
            }
            return;
        };
        let reader_for_load = reader.clone();
        let onload = Closure::once(move |_event: web_sys::Event| {
            let payload = reader_for_load
                .result()
                .ok()
                .map(|val| js_sys::Uint8Array::new(&val).to_vec())
                .map(|bytes| (name, bytes));
            let _ = tx.send(payload);
            if let Some(w) = waker {
                w();
            }
        });
        reader.set_onload(Some(onload.as_ref().unchecked_ref()));
        onload.forget();
        let _ = reader.read_as_array_buffer(&file);
    });
    input.set_onchange(Some(onchange.as_ref().unchecked_ref()));
    onchange.forget();
    input.click();
    rx
}
