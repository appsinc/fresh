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
    dir: Option<PathBuf>,
    queue: sync::AssetQueue,
    /// The worker thread's report: what did not land, to be re-queued.
    flight: Option<Receiver<Vec<sync::PendingUpload>>>,
    /// Names the open document references and the cache does not hold:
    /// somebody else's uploads, owed a fetch. `(file, name)` because the
    /// file id is what authorizes the read.
    wanted: Vec<(String, String)>,
    /// The fetch in flight, reporting each name's bytes as it lands them.
    fetching: Option<Receiver<Vec<(String, Vec<u8>)>>>,
}

/// Where the cache lives on this machine.
pub(crate) fn default_dir() -> Option<PathBuf> {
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

impl Assets {
    /// A store over the machine's cache directory.
    pub(crate) fn new() -> Self {
        Self::at(default_dir())
    }

    /// A store over a chosen directory: what tests use, and what keeps the
    /// 45 shell tests from writing into the person's real cache.
    pub(crate) fn at(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            queue: sync::AssetQueue::new(),
            flight: None,
            wanted: Vec::new(),
            fetching: None,
        }
    }

    /// Place image bytes: cache them, queue the upload, return the name.
    ///
    /// `None` when the content type is not one the pipeline accepts, or
    /// when there is nowhere to cache. The document class is the caller's
    /// to write; this owns the bytes.
    // The MCP command arm is the first caller; the Image tool joins it in
    // the controls slice (0045).
    #[allow(dead_code)]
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

    /// Write bytes into the cache without owing an upload: what a fetch of
    /// somebody else's asset does once it arrives.
    pub(crate) fn cache(&self, name: &str, bytes: &[u8]) -> Option<()> {
        let path = self.path(name)?;
        if path.exists() {
            // Content-addressed: the same name is the same bytes, and a
            // rewrite would only churn the disk.
            return Some(());
        }
        let dir = path.parent()?;
        std::fs::create_dir_all(dir).ok()?;
        std::fs::write(&path, bytes).ok()
    }

    /// Where a cached asset lives, whether or not it exists yet.
    pub(crate) fn path(&self, name: &str) -> Option<PathBuf> {
        // Refuse anything the pipeline could not have minted: the name came
        // out of a document, and a document is not trusted with a path.
        if !doc::assets::is_name(name) {
            return None;
        }
        Some(self.dir.as_deref()?.join(name))
    }

    /// The cached bytes, if the cache has them.
    // The renderer slice draws image fills from this (0045); the client
    // layer ships first, so the production caller is one slice away.
    #[allow(dead_code)]
    pub(crate) fn read(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.path(name)?).ok()
    }

    /// Ask for names the document references that the cache cannot serve:
    /// another machine's uploads. Names already cached, already placed here
    /// (which caches them), or already asked for are skipped.
    pub(crate) fn request(&mut self, file: &str, names: Vec<String>) {
        for name in names {
            let Some(path) = self.path(&name) else {
                // Not a mintable name, or a store with no directory: either
                // way there is nowhere to put the bytes.
                continue;
            };
            if path.exists() || self.wanted.iter().any(|(_, n)| *n == name) {
                continue;
            }
            self.wanted.push((file.to_owned(), name));
        }
    }

    /// How many uploads are still owed.
    // The status strip's "n uploads pending" chip reads this in the
    // controls slice (0045).
    #[allow(dead_code)]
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
            self.flight = Some(crate::spawn(waker.clone(), move || drain(&api, owed)));
            changed = true;
        }

        // The other direction: bytes this machine is missing. Landed bytes
        // go into the cache; what failed stays wanted and is asked for again
        // on the next document change.
        if let Some(rx) = &self.fetching {
            match rx.try_recv() {
                Ok(fetched) => {
                    for (name, bytes) in fetched {
                        let _ = self.cache(&name, &bytes);
                    }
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
            self.fetching = Some(crate::spawn(waker, move || fetch(&api, &wanted)));
            changed = true;
        }
        changed
    }
}

/// One fetch pass, on the worker thread: the names that answered.
fn fetch(api: &crate::api::Api, wanted: &[(String, String)]) -> Vec<(String, Vec<u8>)> {
    wanted
        .iter()
        .filter_map(|(file, name)| {
            api.fetch_asset(file, name)
                .ok()
                .map(|bytes| (name.clone(), bytes))
        })
        .collect()
}

/// One drain, on the worker thread: what did not land comes back.
fn drain(api: &crate::api::Api, owed: Vec<sync::PendingUpload>) -> Vec<sync::PendingUpload> {
    let mut queue = sync::AssetQueue::new();
    for upload in owed {
        queue.record(upload);
    }
    let report = queue.drain(|pending| {
        match api.upload_asset(&pending.file, &pending.bytes, &pending.content_type) {
            Ok(_) => Ok(()),
            // The link, or the token: both heal without changing the upload,
            // so it stays owed. Everything else is the server answering no.
            Err(crate::api::ApiError::Unreachable(_) | crate::api::ApiError::Unauthorized) => {
                Err(sync::UploadError::Offline)
            }
            Err(e) => Err(sync::UploadError::Refused(e.to_string())),
        }
    });
    for (name, reason) in &report.refused {
        eprintln!("asset {name} refused: {reason}");
    }
    queue.take()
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
