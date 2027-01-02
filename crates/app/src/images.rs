//! The Image tool (0045): a file, or pasted bytes, into an image fill.
//!
//! Placing has two halves and both are here. The *bytes* go through
//! [`crate::assets::Assets::place`], which caches them for the canvas and
//! owes the server an upload; the *node* is an ordinary `div` whose class
//! carries `bg-[url(assets/<name>)]`, the same fill `place_image` writes
//! over MCP, so a hand-placed image and an agent's are one serialisation
//! (D-020).
//!
//! # How the node is sized
//!
//! From the decoded natural size, halved once when it is wider than 800px:
//! a full screenshot dropped at 1:1 would swallow the artboard, and halving
//! keeps a retina capture at its visual size. An SVG is halved once more
//! because the decoder rasterises at double density on purpose (its texture
//! is 2x the intrinsic box). Bytes this build cannot decode (gif, webp)
//! still place, at a stated 400 x 300, and draw the renderer's loading
//! fill until a decoder lands.

use crate::State;

/// The dialog's filter: everything the pipeline accepts (`doc::assets`).
#[cfg(not(target_arch = "wasm32"))]
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "svg", "gif", "webp"];

/// The box a placement this build cannot decode gets. Stated, not derived:
/// there is no natural size to read until a gif/webp decoder lands.
const UNDECODED_BOX: (f32, f32) = (400.0, 300.0);

/// The width above which a placed image is halved to fit on the canvas.
const HALVE_OVER: f32 = 800.0;

/// The content type behind a picked file's extension, lowercased.
fn content_type_for(path: &std::path::Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

impl State {
    /// The Image tool's canvas press: ask for a file, then place it.
    ///
    /// The open-file counterpart of the export dialog, filtered to the
    /// pipeline's closed type list so the dialog refuses what the server
    /// would.
    pub(crate) fn pick_image(&mut self, tx: &mut rune::Tx) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let options = rune::FileDialogOptions {
                title: "Place image".to_owned(),
                ..rune::FileDialogOptions::default()
            }
            .filter("Images", IMAGE_EXTENSIONS)
            .confirm_label("Place");
            tx.open_file(options, move |st: &mut State, result, _tx| {
                let path = match result {
                    Ok(Some(path)) => path,
                    Ok(None) => {
                        st.tool = crate::tools::Tool::Select;
                        st.edits += 1;
                        return;
                    }
                    Err(error) => {
                        st.toast(
                            crate::toast::Tone::Reject,
                            "Place failed",
                            error.to_string(),
                        );
                        st.tool = crate::tools::Tool::Select;
                        st.edits += 1;
                        return;
                    }
                };
                st.place_image_file(&path);
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = tx;
            self.image_file_rx = Some(crate::host::fs_io::pick_file(
                ".png,.jpg,.jpeg,.svg,.gif,.webp",
                self.waker.clone(),
            ));
        }
    }

    /// Place bytes from a browser file picker using its filename extension.
    pub(crate) fn place_image_named(&mut self, filename: &str, bytes: Vec<u8>) {
        let Some(content_type) = content_type_for(std::path::Path::new(filename)) else {
            self.toast(
                crate::toast::Tone::Reject,
                "Place failed",
                "Not an image type the pipeline accepts",
            );
            self.tool = crate::tools::Tool::Select;
            self.edits += 1;
            return;
        };
        self.insert_image_bytes(bytes, content_type);
    }

    /// Read a picked file and place it. Split from the dialog callback so a
    /// test can drive it with a real path and no dialog.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn place_image_file(&mut self, path: &std::path::Path) {
        let Some(content_type) = content_type_for(path) else {
            self.toast(
                crate::toast::Tone::Reject,
                "Place failed",
                "Not an image type the pipeline accepts",
            );
            self.tool = crate::tools::Tool::Select;
            self.edits += 1;
            return;
        };
        match std::fs::read(path) {
            Ok(bytes) => {
                self.insert_image_bytes(bytes, content_type);
            }
            Err(error) => {
                self.toast(
                    crate::toast::Tone::Reject,
                    "Place failed",
                    error.to_string(),
                );
                self.tool = crate::tools::Tool::Select;
                self.edits += 1;
            }
        }
    }

    /// Place bytes and insert the node that references them: the shared end
    /// of the file dialog and a clipboard paste.
    ///
    /// `bg-cover` rather than `object-cover`, because that is the spelling
    /// `place_image` writes and the reader resolves both to the same fit:
    /// one serialisation for one meaning, whichever hand wrote it.
    pub(crate) fn insert_image_bytes(&mut self, bytes: Vec<u8>, content_type: &str) {
        let file = self
            .file
            .as_ref()
            .map_or("local", |f| f.id.as_str())
            .to_owned();
        let Some(name) = self.assets.place(&file, bytes, content_type) else {
            self.toast(
                crate::toast::Tone::Reject,
                "Place failed",
                "The bytes could not be cached",
            );
            self.tool = crate::tools::Tool::Select;
            self.edits += 1;
            return;
        };
        // Decode now rather than waiting for the scan: the natural size is
        // what the node's box comes from.
        let _ = self.assets.decode_pass(std::slice::from_ref(&name));
        let (mut w, mut h) = self
            .assets
            .images()
            .iter()
            .find(|asset| asset.name == name)
            .map_or(UNDECODED_BOX, |asset| {
                (asset.width as f32, asset.height as f32)
            });
        // The decoder rasterises SVG at double density for the retina
        // canvas; the node's box is the intrinsic size.
        if name.ends_with(".svg") {
            w /= 2.0;
            h /= 2.0;
        }
        if w > HALVE_OVER {
            w /= 2.0;
            h /= 2.0;
        }
        let class = format!(
            "{} bg-cover w-[{}px] h-[{}px]",
            doc::assets::class_for(&name),
            w.round().max(1.0) as i64,
            h.round().max(1.0) as i64,
        );
        self.insert_with_props(vec![
            (client::tree::NAME.to_string(), "Image".to_owned()),
            (client::tree::TAG.to_string(), "div".to_owned()),
            (client::layout::CLASS.to_string(), class),
        ]);
    }

    /// Keep the Alt text field and the document agreeing, every frame.
    ///
    /// The same two-way shape as the in-place text editor: a new selection
    /// reloads the field from the node, and a field that moved writes the
    /// node, so the op exists the moment the keystroke does and an agent or
    /// a peer sees it in the same breath (D-020).
    pub(crate) fn sync_alt_edit(&mut self) -> bool {
        let selected = self.doc.editor.selection().key();
        if selected != self.alt_node {
            self.alt_node = selected;
            let seed = selected
                .and_then(|node| self.doc.editor.document().get(node, ALT_KEY))
                .unwrap_or_default()
                .to_owned();
            self.alt_field = rune::TextEdit::new(seed);
            return false;
        }
        let Some(node) = self.alt_node else {
            return false;
        };
        let current = self
            .doc
            .editor
            .document()
            .get(node, ALT_KEY)
            .unwrap_or_default();
        if current == self.alt_field.text {
            return false;
        }
        let command = client::Command::Set {
            node,
            key: ALT_KEY.to_string(),
            value: self.alt_field.text.clone(),
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
        true
    }
}

/// The node property the Alt text field edits: the same key `place_image`
/// writes over MCP, so a hand-typed description and an agent's are one
/// property (D-020). The prefix is the subset's own prop namespace.
pub(crate) const ALT_KEY: &str = "prop:alt";

#[cfg(test)]
#[path = "image_tool_tests.rs"]
mod image_tool_tests;
