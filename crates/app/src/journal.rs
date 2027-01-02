//! Local append-only crash-recovery op journal (0049-invite-ready).
//!
//! Persists unacknowledged `crdt::Op` entries as one JSON object per line under
//! `<app_data>/journals/<file_id>.jsonl`, calling `flush()` and `sync_data()`
//! after every write. On reload after an abrupt exit, [`OpJournal::load_and_repair`]
//! recovers every complete, valid line and truncates any incomplete or corrupt
//! trailing bytes so later appends continue cleanly.

#[cfg(not(target_arch = "wasm32"))]
use std::fs::{self, File, OpenOptions};
use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use crdt::{FracIndex, Op, Stamp};
use serde_json::json;

/// Result of reading and repairing a journal file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Recovery {
    /// Every complete, valid op recovered in append order.
    pub(crate) ops: Vec<Op>,
    /// True when an incomplete or corrupt trailing write was detected and truncated.
    pub(crate) discarded_tail: bool,
    /// Exact byte offset of the last valid newline-terminated entry.
    pub(crate) valid_bytes: u64,
}

impl Recovery {
    const fn empty() -> Self {
        Self {
            ops: Vec::new(),
            discarded_tail: false,
            valid_bytes: 0,
        }
    }
}

/// Default directory for per-file op journals, matching `assets::default_dir()`.
///
/// `~/Library/Application Support/Fresh/journals` on macOS and
/// `$XDG_DATA_HOME/fresh/journals` (or `~/.local/share/fresh/journals`) elsewhere.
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
        Some(base.join("journals"))
    }
    #[cfg(target_arch = "wasm32")]
    {
        Some(PathBuf::from("fresh_journal"))
    }
}

/// Whether a journal exists for `path` (disk on native, `localStorage` on wasm32).
pub(crate) fn exists(path: &Path) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        path.exists()
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::host::storage_web::local_get(&storage_key(path)).is_some()
    }
}

#[cfg(target_arch = "wasm32")]
fn storage_key(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("default");
    format!("fresh_journal_{stem}")
}

/// Sanitize a file identifier for safe filename use.
///
/// Retains only ASCII alphanumeric characters, `_`, and `-`, preventing path
/// traversal or separator injection. Returns `None` if nothing valid remains.
pub(crate) fn sanitize_file_id(file_id: &str) -> Option<String> {
    let clean: String = file_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean.is_empty() { None } else { Some(clean) }
}

/// Build the journal path for `file_id` inside `dir`.
pub(crate) fn path_in(dir: &Path, file_id: &str) -> Option<PathBuf> {
    let safe = sanitize_file_id(file_id)?;
    Some(dir.join(format!("{safe}.jsonl")))
}

/// Build the default journal path for `file_id` in [`default_dir`].
pub(crate) fn default_path(file_id: &str) -> Option<PathBuf> {
    let dir = default_dir()?;
    path_in(&dir, file_id)
}

/// Encode a single [`crdt::Op`] as a single-line JSON string (never contains `\n`).
pub(crate) fn encode_op(op: &Op) -> String {
    let value = match op {
        Op::SetProperty {
            node,
            key,
            value,
            stamp,
        } => json!({
            "kind": "set_property",
            "node": node,
            "key": key,
            "value": value,
            "lamport": stamp.lamport,
            "actor": stamp.actor,
        }),
        Op::InsertNode {
            node,
            parent,
            index,
            stamp,
        } => json!({
            "kind": "insert_node",
            "node": node,
            "parent": parent,
            "index": index.as_str(),
            "lamport": stamp.lamport,
            "actor": stamp.actor,
        }),
        Op::RemoveNode { node, stamp } => json!({
            "kind": "remove_node",
            "node": node,
            "lamport": stamp.lamport,
            "actor": stamp.actor,
        }),
        Op::MoveNode {
            node,
            parent,
            index,
            stamp,
        } => json!({
            "kind": "move_node",
            "node": node,
            "parent": parent,
            "index": index.as_str(),
            "lamport": stamp.lamport,
            "actor": stamp.actor,
        }),
    };
    serde_json::to_string(&value).expect("serialize crdt op")
}

/// Decode a single JSONL line into a [`crdt::Op`].
pub(crate) fn decode_op(line: &str) -> Option<Op> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let kind = v.get("kind")?.as_str()?;
    let lamport = v.get("lamport")?.as_u64()?;
    let actor = u32::try_from(v.get("actor")?.as_u64()?).ok()?;
    let stamp = Stamp::new(lamport, actor);
    let node = v.get("node")?.as_u64()?;
    match kind {
        "set_property" => Some(Op::SetProperty {
            node,
            key: v.get("key")?.as_str()?.to_owned(),
            value: v.get("value")?.as_str()?.to_owned(),
            stamp,
        }),
        "insert_node" => Some(Op::InsertNode {
            node,
            parent: v.get("parent")?.as_u64()?,
            index: FracIndex::from_wire(v.get("index")?.as_str()?)?,
            stamp,
        }),
        "remove_node" => Some(Op::RemoveNode { node, stamp }),
        "move_node" => Some(Op::MoveNode {
            node,
            parent: v.get("parent")?.as_u64()?,
            index: FracIndex::from_wire(v.get("index")?.as_str()?)?,
            stamp,
        }),
        _ => None,
    }
}

/// Append-only JSONL op journal for crash recovery.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub(crate) struct OpJournal {
    path: PathBuf,
    file: File,
}

#[cfg(not(target_arch = "wasm32"))]
impl OpJournal {
    /// Open (or create) an append-only journal at `path`.
    pub(crate) fn open(path: PathBuf) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self { path, file })
    }

    /// The path of this journal file on disk.
    #[allow(dead_code)]
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Append a single op and force it to durable storage (`flush` + `sync_data`).
    #[allow(dead_code)]
    pub(crate) fn append(&mut self, op: &Op) -> io::Result<()> {
        self.append_batch(std::slice::from_ref(op))
    }

    /// Append a batch of ops and force them to durable storage (`flush` + `sync_data`).
    pub(crate) fn append_batch(&mut self, ops: &[Op]) -> io::Result<()> {
        if ops.is_empty() {
            return Ok(());
        }
        for op in ops {
            let line = encode_op(op);
            self.file.write_all(line.as_bytes())?;
            self.file.write_all(b"\n")?;
        }
        self.file.flush()?;
        self.file.sync_data()
    }

    /// Recover every valid complete line from `path`, truncating any incomplete
    /// or corrupt trailing bytes in place.
    ///
    /// Does not create the file or parent directories when `path` does not exist.
    pub(crate) fn load_and_repair(path: &Path) -> io::Result<Recovery> {
        if !path.exists() {
            return Ok(Recovery::empty());
        }
        let file = File::open(path)?;
        let mut reader = BufReader::new(file);
        let mut ops = Vec::new();
        let mut valid_bytes: u64 = 0;
        let mut discarded_tail = false;
        let mut buf = Vec::new();

        loop {
            buf.clear();
            let read = reader.read_until(b'\n', &mut buf)?;
            if read == 0 {
                break;
            }
            if !buf.ends_with(b"\n") {
                discarded_tail = true;
                break;
            }
            let Ok(text) = std::str::from_utf8(&buf) else {
                discarded_tail = true;
                break;
            };
            let trimmed = text.trim_end_matches(&['\r', '\n'][..]);
            match decode_op(trimmed) {
                Some(op) => {
                    ops.push(op);
                    valid_bytes += read as u64;
                }
                None => {
                    discarded_tail = true;
                    break;
                }
            }
        }

        if discarded_tail {
            let f = OpenOptions::new().write(true).open(path)?;
            f.set_len(valid_bytes)?;
            f.sync_data()?;
        }

        Ok(Recovery {
            ops,
            discarded_tail,
            valid_bytes,
        })
    }

    /// Atomically replace the journal contents with `ops` and reopen for append.
    ///
    /// When `ops` is empty, truncates the journal cleanly via [`Self::clear`].
    #[allow(dead_code)]
    pub(crate) fn compact(&mut self, ops: &[Op]) -> io::Result<()> {
        if ops.is_empty() {
            return self.clear();
        }
        write_atomic(&self.path, ops)?;
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        Ok(())
    }

    /// Truncate the journal to zero bytes, sync, and reopen for append.
    #[allow(dead_code)]
    pub(crate) fn clear(&mut self) -> io::Result<()> {
        let f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&self.path)?;
        f.set_len(0)?;
        f.sync_data()?;
        drop(f);
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        Ok(())
    }

    /// Atomically compact `path` to contain only `ops`, removing the file when empty.
    pub(crate) fn compact_path(path: &Path, ops: &[Op]) -> io::Result<()> {
        if ops.is_empty() {
            return Self::remove(path);
        }
        write_atomic(path, ops)
    }

    /// Remove a journal file if it exists (ignoring `NotFound`).
    pub(crate) fn remove(path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// Write `ops` to a sibling temp file, `sync_data`, and atomically rename into `path`.
#[cfg(not(target_arch = "wasm32"))]
fn write_atomic(path: &Path, ops: &[Op]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = sibling_tmp_path(path);
    let write_res = (|| -> io::Result<()> {
        let mut f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&tmp)?;
        for op in ops {
            let line = encode_op(op);
            f.write_all(line.as_bytes())?;
            f.write_all(b"\n")?;
        }
        f.flush()?;
        f.sync_data()
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn sibling_tmp_path(path: &Path) -> PathBuf {
    let pid = std::process::id();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("journal");
    path.with_file_name(format!(".{name}.{pid}.tmp"))
}

/// Browser `localStorage`-backed JSONL op journal matching native semantics.
#[cfg(target_arch = "wasm32")]
#[derive(Debug)]
pub(crate) struct OpJournal {
    key: String,
}

#[cfg(target_arch = "wasm32")]
impl OpJournal {
    pub(crate) fn open(path: PathBuf) -> io::Result<Self> {
        Ok(Self {
            key: storage_key(&path),
        })
    }

    pub(crate) fn append_batch(&mut self, ops: &[Op]) -> io::Result<()> {
        if ops.is_empty() {
            return Ok(());
        }
        let mut buf = crate::host::storage_web::local_get(&self.key).unwrap_or_default();
        for op in ops {
            buf.push_str(&encode_op(op));
            buf.push('\n');
        }
        crate::host::storage_web::local_set(&self.key, &buf).map_err(io::Error::other)
    }

    pub(crate) fn load_and_repair(path: &Path) -> io::Result<Recovery> {
        let key = storage_key(path);
        let Some(raw) = crate::host::storage_web::local_get(&key) else {
            return Ok(Recovery::empty());
        };
        let mut ops = Vec::new();
        let mut valid_bytes: u64 = 0;
        let mut discarded_tail = false;
        let mut repaired = String::new();
        for segment in raw.split_inclusive('\n') {
            if !segment.ends_with('\n') {
                discarded_tail = true;
                break;
            }
            let trimmed = segment.trim_end_matches(&['\r', '\n'][..]);
            match decode_op(trimmed) {
                Some(op) => {
                    ops.push(op);
                    valid_bytes += segment.len() as u64;
                    repaired.push_str(segment);
                }
                None => {
                    discarded_tail = true;
                    break;
                }
            }
        }
        if discarded_tail {
            let _ = crate::host::storage_web::local_set(&key, &repaired);
        }
        Ok(Recovery {
            ops,
            discarded_tail,
            valid_bytes,
        })
    }

    pub(crate) fn compact_path(path: &Path, ops: &[Op]) -> io::Result<()> {
        let key = storage_key(path);
        if ops.is_empty() {
            crate::host::storage_web::local_remove(&key);
            return Ok(());
        }
        let mut buf = String::new();
        for op in ops {
            buf.push_str(&encode_op(op));
            buf.push('\n');
        }
        crate::host::storage_web::local_set(&key, &buf).map_err(io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn new(label: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let pid = std::process::id();
            let path = std::env::temp_dir().join(format!("fresh-journal-{label}-{pid}-{n}"));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create scratch dir");
            Self { path }
        }

        fn join(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn sanitize_file_id_strips_unsafe_characters() {
        assert_eq!(
            sanitize_file_id("file_123-abc"),
            Some("file_123-abc".to_owned())
        );
        assert_eq!(
            sanitize_file_id("../etc/passwd"),
            Some("etcpasswd".to_owned())
        );
        assert_eq!(
            sanitize_file_id("a/b\\c:d.jsonl"),
            Some("abcdjsonl".to_owned())
        );
        assert_eq!(sanitize_file_id(""), None);
        assert_eq!(sanitize_file_id("../..//"), None);
    }

    #[test]
    fn default_dir_ends_with_journals() {
        if let Some(dir) = default_dir() {
            assert_eq!(dir.file_name().and_then(|n| n.to_str()), Some("journals"));
        }
    }

    #[test]
    fn compact_and_clear_rewrite_durably_and_allow_further_appends() {
        let dir = Scratch::new("compact");
        let path = dir.join("doc.jsonl");
        let op1 = Op::SetProperty {
            node: 1,
            key: "name".to_owned(),
            value: "One".to_owned(),
            stamp: Stamp::new(1, 1),
        };
        let op2 = Op::SetProperty {
            node: 1,
            key: "name".to_owned(),
            value: "Two".to_owned(),
            stamp: Stamp::new(2, 1),
        };
        let op3 = Op::SetProperty {
            node: 1,
            key: "name".to_owned(),
            value: "Three".to_owned(),
            stamp: Stamp::new(3, 1),
        };

        let mut journal = OpJournal::open(path.clone()).expect("open");
        journal
            .append_batch(&[op1.clone(), op2.clone()])
            .expect("append batch");

        journal
            .compact(std::slice::from_ref(&op2))
            .expect("compact");
        let after_compact = OpJournal::load_and_repair(&path).expect("recover");
        assert!(!after_compact.discarded_tail);
        assert_eq!(after_compact.ops, vec![op2.clone()]);

        journal.append(&op3).expect("append after compact");
        let after_append = OpJournal::load_and_repair(&path).expect("recover");
        assert_eq!(after_append.ops, vec![op2, op3.clone()]);

        journal.clear().expect("clear");
        let after_clear = OpJournal::load_and_repair(&path).expect("recover");
        assert!(after_clear.ops.is_empty());
        assert!(!after_clear.discarded_tail);

        journal.append(&op1).expect("append after clear");
        let final_rec = OpJournal::load_and_repair(&path).expect("recover");
        assert_eq!(final_rec.ops, vec![op1]);
    }

    #[test]
    fn round_trips_multiline_property_values() {
        let dir = Scratch::new("multiline");
        let path = dir.join("multi.jsonl");
        let op = Op::SetProperty {
            node: 42,
            key: "text".to_owned(),
            value: "Line 1\nLine 2\r\nLine 3 \"quoted\"".to_owned(),
            stamp: Stamp::new(9, 2),
        };
        let mut journal = OpJournal::open(path.clone()).expect("open");
        journal.append(&op).expect("append");
        let rec = OpJournal::load_and_repair(&path).expect("recover");
        assert!(!rec.discarded_tail);
        assert_eq!(rec.ops, vec![op]);
    }

    #[test]
    fn ignores_invalid_utf8_trailing_partial_write() {
        let dir = Scratch::new("utf8");
        let path = dir.join("utf8.jsonl");
        let op = Op::RemoveNode {
            node: 7,
            stamp: Stamp::new(1, 1),
        };
        {
            let mut journal = OpJournal::open(path.clone()).expect("open");
            journal.append(&op).expect("append");
        }
        {
            let mut f = OpenOptions::new().append(true).open(&path).expect("reopen");
            // Invalid UTF-8 bytes terminated with a newline.
            f.write_all(&[0xFF, 0xFE, b'\n']).expect("write bad utf8");
            f.flush().expect("flush");
        }
        let rec = OpJournal::load_and_repair(&path).expect("recover");
        assert!(rec.discarded_tail);
        assert_eq!(rec.ops, vec![op]);
    }
}
