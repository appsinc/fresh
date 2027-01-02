//! The local asset store: cache now, upload when the link allows (0045).
//!
//! Placing an image has three halves and only one of them needs a server.
//! The *name* is computed here (`doc::assets`), so the document can carry
//! `bg-[url(assets/<name>)]` immediately; the *bytes* land in the cache in
//! the same breath, so the canvas can draw them offline; the *upload* is
//! owed to the server and waits in `sync::AssetQueue` until a drain
//! settles it. Offline is normal operation, exactly as it is for ops.
//!
//! # Where the cache lives
//!
//! `~/Library/Application Support/Fresh/assets` on macOS, and the XDG data
//! directory elsewhere (v1.1, D-026). Files are named by their content, so
//! the cache needs no eviction story yet: the same bytes are the same file,
//! and a file is never rewritten.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

/// The store: a directory, the queue, and at most one drain in flight.
#[derive(Debug, Default)]
pub(crate) struct Assets {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    dir: Option<PathBuf>,
    #[cfg(target_arch = "wasm32")]
    mem: core::cell::RefCell<std::collections::HashMap<String, Vec<u8>>>,
    queue: sync::AssetQueue,
    /// The worker thread's report: what did not land, to be re-queued.
    flight: Option<Receiver<Vec<sync::PendingUpload>>>,
    /// Names the open document references and the cache does not hold:
    /// somebody else's uploads, owed a fetch. `(file, name)` because the
    /// file id is what authorizes the read.
    wanted: Vec<(String, String)>,
    /// The fetch in flight, reporting each name's bytes as it lands them.
    fetching: Option<Receiver<Vec<(String, Vec<u8>)>>>,
    /// Every referenced asset this build has decoded, ready for the
    /// renderer's atlas. Grows monotonically for the open document; a
    /// decoded image is a handful of megabytes at worst and the scan only
    /// decodes names the document actually references.
    decoded: Vec<crate::canvas_host::ImageAsset>,
    /// Names the cache holds but [`crate::image_decode::decode`] refused
    /// (webp, gif, corrupt bytes), kept so a refusal costs one attempt,
    /// not one per scan.
    undecodable: std::collections::HashSet<String>,
    /// The svg nodes' rasters (`crate::svg_raster`), beside `decoded`
    /// rather than in it: their names are minted from content this store
    /// never caches or uploads, and a fetch for one would 404. Grows
    /// monotonically like `decoded`; a recolour adds an entry and the old
    /// one simply stops being referenced.
    rastered: Vec<crate::canvas_host::ImageAsset>,
    /// Raster names rune-svg refused, so a failure costs one attempt.
    raster_failed: std::collections::HashSet<String>,
    /// Moves exactly when `decoded` or `rastered` does: the compositor's
    /// cheap compare.
    revision: u64,
}

/// Where the cache lives on this machine.
pub(crate) fn default_dir() -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        let base = if cfg!(target_os = "macos") {
            home.join("Library/Application Support/Fresh")
        } else {
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local/share"))
                .join("fresh")
        };
        Some(base.join("assets"))
    }
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
}

impl Assets {
    /// A store over the machine's cache directory.
    pub(crate) fn new() -> Self {
        Self::at(default_dir())
    }

    /// A store over a chosen directory.
    pub(crate) fn at(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            #[cfg(target_arch = "wasm32")]
            mem: core::cell::RefCell::new(std::collections::HashMap::new()),
            queue: sync::AssetQueue::new(),
            flight: None,
            wanted: Vec::new(),
            fetching: None,
            decoded: Vec::new(),
            undecodable: std::collections::HashSet::new(),
            rastered: Vec::new(),
            raster_failed: std::collections::HashSet::new(),
            revision: 0,
        }
    }

    /// Everything the renderer's atlas should hold, with the revision that
    /// moves beside it: the two halves of
    /// [`crate::canvas_host::HasView`]'s image seam. The decoded assets and
    /// the svg rasters come as one list because the compositor uploads one
    /// atlas.
    pub(crate) fn images(&self) -> Vec<crate::canvas_host::ImageAsset> {
        let mut out = self.decoded.clone();
        out.extend(self.rastered.iter().cloned());
        out
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// Look up a decoded image asset by its asset name without cloning.
    pub(crate) fn decoded_by_name(&self, name: &str) -> Option<&crate::canvas_host::ImageAsset> {
        self.decoded.iter().find(|a| a.name == name)
    }

    /// Insert or replace an in-memory decoded RGBA8 image asset (used by
    /// procedural scenes and tests without writing to disk).
    pub(crate) fn insert_decoded(
        &mut self,
        name: String,
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    ) {
        if let Some(existing) = self.decoded.iter_mut().find(|a| a.name == name) {
            existing.width = width;
            existing.height = height;
            existing.pixels = pixels;
        } else {
            self.decoded.push(crate::canvas_host::ImageAsset {
                name,
                width,
                height,
                pixels,
            });
        }
        self.revision += 1;
    }

    /// Rasterise any svg job the atlas does not hold yet. The same shape as
    /// [`Assets::decode_pass`], driven by the same edit-driven scan: a name
    /// already rastered or already refused costs a compare, and `revision`
    /// moves exactly when new texels exist.
    pub(crate) fn raster_pass(&mut self, jobs: &[crate::svg_raster::Job]) -> bool {
        let mut changed = false;
        for job in jobs {
            if self.raster_failed.contains(&job.name)
                || self.rastered.iter().any(|a| a.name == job.name)
            {
                continue;
            }
            match crate::image_decode::rasterise(job.source.as_bytes(), job.current) {
                Some((width, height, pixels)) => {
                    self.rastered.push(crate::canvas_host::ImageAsset {
                        name: job.name.clone(),
                        width,
                        height,
                        pixels,
                    });
                    self.revision += 1;
                    changed = true;
                }
                None => {
                    self.raster_failed.insert(job.name.clone());
                }
            }
        }
        changed
    }

    /// Decode any referenced name the cache can serve that is not already
    /// decoded or known-undecodable. Called from the same edit-driven scan
    /// that files fetches, never per frame.
    pub(crate) fn decode_pass(&mut self, names: &[String]) -> bool {
        let mut changed = false;
        for name in names {
            if self.undecodable.contains(name) || self.decoded.iter().any(|a| a.name == *name) {
                continue;
            }
            let Some(bytes) = self.read(name) else {
                continue;
            };
            match crate::image_decode::decode(name, &bytes) {
                Some((width, height, pixels)) => {
                    self.decoded.push(crate::canvas_host::ImageAsset {
                        name: name.clone(),
                        width,
                        height,
                        pixels,
                    });
                    self.revision += 1;
                    changed = true;
                }
                None => {
                    self.undecodable.insert(name.clone());
                }
            }
        }
        changed
    }

    /// Place image bytes: cache them, queue the upload, return the name.
    ///
    /// `None` when the content type is not one the pipeline accepts, or
    /// when there is nowhere to cache. The document class is the caller's
    /// to write; this owns the bytes.
    pub(crate) fn place(
        &mut self,
        file: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Option<String> {
        let name = doc::assets::name_for(&bytes, content_type)?;
        self.cache(&name, &bytes)?;
        self.queue.record(sync::PendingUpload {
            file: file.to_owned(),
            name: name.clone(),
            content_type: content_type.to_owned(),
            bytes,
        });
        Some(name)
    }

    /// Write bytes into the cache without owing an upload.
    pub(crate) fn cache(&self, name: &str, bytes: &[u8]) -> Option<()> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = self.path(name)?;
            if path.exists() {
                return Some(());
            }
            let dir = path.parent()?;
            std::fs::create_dir_all(dir).ok()?;
            std::fs::write(&path, bytes).ok()
        }
        #[cfg(target_arch = "wasm32")]
        {
            if !doc::assets::is_name(name) {
                return None;
            }
            self.mem
                .borrow_mut()
                .entry(name.to_owned())
                .or_insert_with(|| bytes.to_vec());
            Some(())
        }
    }

    /// Where a cached asset lives, whether or not it exists yet.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn path(&self, name: &str) -> Option<PathBuf> {
        if !doc::assets::is_name(name) {
            return None;
        }
        Some(self.dir.as_deref()?.join(name))
    }

    /// The cached bytes, if the cache has them.
    pub(crate) fn read(&self, name: &str) -> Option<Vec<u8>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::fs::read(self.path(name)?).ok()
        }
        #[cfg(target_arch = "wasm32")]
        {
            if !doc::assets::is_name(name) {
                return None;
            }
            self.mem.borrow().get(name).cloned()
        }
    }

    /// Ask for names the document references that the cache cannot serve.
    pub(crate) fn request(&mut self, file: &str, names: Vec<String>) {
        for name in names {
            #[cfg(not(target_arch = "wasm32"))]
            let already_cached = {
                let Some(path) = self.path(&name) else {
                    continue;
                };
                path.exists()
            };
            #[cfg(target_arch = "wasm32")]
            let already_cached = {
                if !doc::assets::is_name(&name) {
                    continue;
                }
                self.mem.borrow().contains_key(&name)
            };
            if already_cached || self.wanted.iter().any(|(_, n)| *n == name) {
                continue;
            }
            self.wanted.push((file.to_owned(), name));
        }
    }

    /// How many uploads are still owed: what the status strip's
    /// "n uploads pending" line reports (0045).
    pub(crate) fn owed(&self) -> usize {
        self.queue.pending().len() + usize::from(self.flight.is_some())
    }

    /// Drive the queue: requeue what a finished drain could not land, and
    /// start a new drain when there is work and a caller to do it with.
    ///
    /// One flight at a time, like the auth thread: a second drain started
    /// while the first runs would upload the same bytes twice.
    pub(crate) fn poll(
        &mut self,
        api: Option<&crate::api::Api>,
        waker: Option<rune::Waker>,
    ) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.flight {
            match rx.try_recv() {
                Ok(kept) => {
                    for upload in kept {
                        self.queue.record(upload);
                    }
                    self.flight = None;
                    changed = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.flight = None;
                    changed = true;
                }
            }
        }

        if self.flight.is_none()
            && !self.queue.pending().is_empty()
            && let Some(api) = api
        {
            let api = api.clone();
            let owed = self.queue.take();
            self.flight = Some(crate::host::http::spawn_async(waker.clone(), async move {
                drain_async(&api, owed).await
            }));
            changed = true;
        }

        // The other direction: bytes this machine is missing. Landed bytes
        // go into the cache; what failed stays wanted and is asked for again
        // on the next document change.
        if let Some(rx) = &self.fetching {
            match rx.try_recv() {
                Ok(fetched) => {
                    let names: Vec<String> = fetched.iter().map(|(n, _)| n.clone()).collect();
                    for (name, bytes) in fetched {
                        let _ = self.cache(&name, &bytes);
                    }
                    // Another machine's upload just landed; the canvas
                    // should not wait for this machine's next edit to see
                    // it.
                    self.decode_pass(&names);
                    self.fetching = None;
                    changed = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.fetching = None;
                    changed = true;
                }
            }
        }
        if self.fetching.is_none()
            && !self.wanted.is_empty()
            && let Some(api) = api
        {
            let api = api.clone();
            let wanted = core::mem::take(&mut self.wanted);
            self.fetching = Some(crate::host::http::spawn_async(waker, async move {
                fetch_async(&api, &wanted).await
            }));
            changed = true;
        }
        changed
    }
}

/// One async fetch pass: the names that answered.
async fn fetch_async(api: &crate::api::Api, wanted: &[(String, String)]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for (file, name) in wanted {
        if let Ok(bytes) = api.fetch_asset_async(file, name).await {
            out.push((name.clone(), bytes));
        }
    }
    out
}

/// One async drain pass: what did not land comes back to be re-queued.
async fn drain_async(
    api: &crate::api::Api,
    owed: Vec<sync::PendingUpload>,
) -> Vec<sync::PendingUpload> {
    let mut kept = Vec::new();
    for pending in owed {
        match api
            .upload_asset_async(&pending.file, pending.bytes.clone(), &pending.content_type)
            .await
        {
            Ok(_) => {}
            Err(crate::api::ApiError::Unreachable(_) | crate::api::ApiError::Unauthorized) => {
                kept.push(pending);
            }
            Err(e) => {
                crate::host::log_warn(&format!("asset {} refused: {e}", pending.name));
            }
        }
    }
    kept
}

/// The directory a test can point a store at.
#[cfg(test)]
pub(crate) fn scratch_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fresh-assets-{label}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(test)]
mod tests {
    use super::{Assets, scratch_dir};

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x42];

    /// The promise the canvas relies on: bytes are readable the moment the
    /// place returns, before any server has been reached.
    #[test]
    fn placing_caches_immediately_and_owes_one_upload() {
        let mut assets = Assets::at(Some(scratch_dir("place")));
        let name = assets
            .place("file_1", PNG.to_vec(), "image/png")
            .expect("a known type");

        assert_eq!(assets.read(&name).as_deref(), Some(PNG));
        assert_eq!(assets.owed(), 1, "the upload waits for a drain");

        // The same bytes again: same name, still one upload owed.
        let again = assets.place("file_1", PNG.to_vec(), "image/png");
        assert_eq!(again.as_deref(), Some(name.as_str()));
        assert_eq!(assets.owed(), 1);
    }

    #[test]
    fn a_type_off_the_list_places_nothing() {
        let mut assets = Assets::at(Some(scratch_dir("type")));
        assert_eq!(assets.place("file_1", PNG.to_vec(), "video/mp4"), None);
        assert_eq!(assets.owed(), 0);
    }

    /// A name out of a document is not trusted with a path.
    #[test]
    fn a_name_nobody_minted_reads_nothing() {
        let dir = scratch_dir("traversal");
        std::fs::write(dir.join("secret.txt"), b"keys").expect("seed");
        let assets = Assets::at(Some(dir));
        assert_eq!(assets.read("../secret.txt"), None);
        assert_eq!(assets.read("secret.txt"), None);
        assert_eq!(assets.path("a/../../b.png"), None);
    }

    /// With no caller to upload through, polling leaves the queue owed and
    /// starts nothing: offline is a state, not an error.
    #[test]
    fn polling_offline_keeps_the_queue() {
        let mut assets = Assets::at(Some(scratch_dir("offline")));
        assets
            .place("file_1", PNG.to_vec(), "image/png")
            .expect("placed");
        let changed = assets.poll(None, None);
        assert!(!changed);
        assert_eq!(assets.owed(), 1, "still owed, nothing dropped");
    }
}

#[cfg(test)]
mod decode_tests {
    use super::{Assets, scratch_dir};

    /// The image seam end to end on the store's side: placed bytes decode
    /// once, move the revision once, and a refusal is remembered rather
    /// than retried.
    #[test]
    fn a_decode_pass_feeds_the_seam_once() {
        let mut assets = Assets::at(Some(scratch_dir("decode")));
        let png = canvas::image::Image {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 255, 0, 255],
        }
        .to_png();
        let name = assets
            .place("file_1", png, "image/png")
            .expect("a known type");

        assert!(assets.decode_pass(std::slice::from_ref(&name)));
        assert_eq!(assets.images().len(), 1);
        assert_eq!(assets.revision(), 1);
        assert_eq!(assets.images()[0].width, 2);

        // A second pass over the same name is a no-op compare.
        assert!(!assets.decode_pass(std::slice::from_ref(&name)));
        assert_eq!(assets.revision(), 1);

        // Bytes the build cannot draw refuse once and stay refused.
        let bad = assets
            .place("file_1", vec![0; 16], "image/webp")
            .expect("webp is a pipeline type");
        assert!(!assets.decode_pass(std::slice::from_ref(&bad)));
        assert!(!assets.decode_pass(std::slice::from_ref(&bad)));
        assert_eq!(assets.images().len(), 1, "the refusal is not a decode");
    }

    /// The raster half of the same seam: an svg job rasterises once with
    /// its resolved ink, moves the one revision the compositor compares,
    /// and a refusal is remembered. `images()` carries both halves.
    #[test]
    fn a_raster_pass_feeds_the_same_seam() {
        let mut assets = Assets::at(Some(scratch_dir("raster")));
        let job = crate::svg_raster::Job {
            name: "svg/test.svg".to_owned(),
            source: r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><rect width="8" height="4" fill="currentColor"/></svg>"##.to_owned(),
            current: [0x25, 0x63, 0xEB, 0xFF],
        };
        assert!(assets.raster_pass(std::slice::from_ref(&job)));
        assert_eq!(assets.revision(), 1);
        let images = assets.images();
        assert_eq!(images.len(), 1);
        assert_eq!((images[0].width, images[0].height), (16, 8), "2x texels");
        assert_eq!(
            &images[0].pixels[0..4],
            &[0x25, 0x63, 0xEB, 0xFF],
            "currentColor resolved to the job's ink",
        );

        // Same job again: a compare, not a raster.
        assert!(!assets.raster_pass(std::slice::from_ref(&job)));
        assert_eq!(assets.revision(), 1);

        // A source rune-svg refuses is refused once and remembered.
        let bad = crate::svg_raster::Job {
            name: "svg/bad.svg".to_owned(),
            source: "not svg at all".to_owned(),
            current: [0, 0, 0, 255],
        };
        assert!(!assets.raster_pass(std::slice::from_ref(&bad)));
        assert!(!assets.raster_pass(std::slice::from_ref(&bad)));
        assert_eq!(assets.images().len(), 1);
    }
}
