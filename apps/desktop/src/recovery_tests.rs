//! Standalone local crash-recovery journal verification suite (Phase H).
//!
//! # Current persistence audit in `apps/desktop/src/`
//!
//! - `assets.rs` writes content-addressed image bytes to disk under
//!   `~/Library/Application Support/Fresh/assets` (macOS) or
//!   `$XDG_DATA_HOME/fresh/assets` (other platforms).
//! - `session.rs` keeps document ops in `client::Live<NativeSocket>` in memory
//!   and syncs them over WebSocket to the document Durable Object.
//! - There is **no local append-only op journal on disk yet**.
//!
//! # Recommendation for Stage 2
//!
//! Persist unsynced/committed `crdt::Op` entries to a per-file append-only
//! JSON-Lines journal under `<app_data>/journals/<file_id>.jsonl` with
//! `sync_data()` after each batch. On reload, replay complete lines, truncate
//! any incomplete trailing partial write, and compact once the Durable Object
//! acknowledges the batch.
//!
//! This module stays self-contained in `#[cfg(test)]` using unique temp
//! directories under `std::env::temp_dir()`, never touching the user's home.

#[cfg(test)]
mod tests {
    use std::fs::{self, File, OpenOptions};
    use std::io::{BufRead, BufReader, Write};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use crdt::{Document, FracIndex, Op, Stamp};
    use serde_json::json;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let pid = std::process::id();
            let path = std::env::temp_dir().join(format!("fresh-recovery-{label}-{pid}-{n}"));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn join(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[derive(Debug)]
    struct Recovery {
        ops: Vec<Op>,
        discarded_tail: bool,
        valid_bytes: u64,
    }

    fn encode_op(op: &Op) -> String {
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
        serde_json::to_string(&value).expect("serialize op")
    }

    fn decode_op(line: &str) -> Option<Op> {
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        let kind = v.get("kind")?.as_str()?;
        let stamp = Stamp::new(
            v.get("lamport")?.as_u64()?,
            v.get("actor")?.as_u64()? as u32,
        );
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

    /// Minimal append-only JSON-Lines op journal used to verify crash recovery.
    struct OpJournal {
        path: PathBuf,
        file: File,
    }

    impl OpJournal {
        fn open(path: PathBuf) -> std::io::Result<Self> {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let file = OpenOptions::new().create(true).append(true).open(&path)?;
            Ok(Self { path, file })
        }

        fn append_committed(&mut self, op: &Op) -> std::io::Result<()> {
            let line = encode_op(op);
            self.file.write_all(line.as_bytes())?;
            self.file.write_all(b"\n")?;
            self.file.flush()?;
            self.file.sync_data()
        }

        fn recover_and_repair(path: &Path) -> std::io::Result<Recovery> {
            if !path.exists() {
                return Ok(Recovery {
                    ops: Vec::new(),
                    discarded_tail: false,
                    valid_bytes: 0,
                });
            }
            let file = File::open(path)?;
            let mut reader = BufReader::new(file);
            let mut ops = Vec::new();
            let mut valid_bytes: u64 = 0;
            let mut discarded_tail = false;
            let mut buf = String::new();

            loop {
                buf.clear();
                let read = reader.read_line(&mut buf)?;
                if read == 0 {
                    break;
                }
                if !buf.ends_with('\n') {
                    discarded_tail = true;
                    break;
                }
                let trimmed = buf.trim_end_matches(&['\r', '\n'][..]);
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

        fn path(&self) -> &Path {
            &self.path
        }
    }

    fn sample_ops() -> Vec<Op> {
        let first = FracIndex::middle();
        let second = FracIndex::between(Some(&first), None);
        vec![
            Op::InsertNode {
                node: 10,
                parent: 1,
                index: first.clone(),
                stamp: Stamp::new(1, 1),
            },
            Op::SetProperty {
                node: 10,
                key: "name".to_owned(),
                value: "Hero".to_owned(),
                stamp: Stamp::new(2, 1),
            },
            Op::InsertNode {
                node: 20,
                parent: 10,
                index: first,
                stamp: Stamp::new(3, 1),
            },
            Op::SetProperty {
                node: 20,
                key: "class".to_owned(),
                value: "px-4 py-2".to_owned(),
                stamp: Stamp::new(4, 1),
            },
            Op::MoveNode {
                node: 20,
                parent: 1,
                index: second,
                stamp: Stamp::new(5, 1),
            },
            Op::RemoveNode {
                node: 10,
                stamp: Stamp::new(6, 1),
            },
        ]
    }

    #[test]
    fn recovers_every_committed_op_across_drop_and_reload() {
        let dir = TempDir::new("full");
        let path = dir.join("doc.jsonl");
        let ops = sample_ops();

        let mut expected = Document::new();
        {
            let mut journal = OpJournal::open(path.clone()).expect("open journal");
            for op in &ops {
                expected.apply(op);
                journal.append_committed(op).expect("append op");
            }
            // Simulated abrupt exit: drop without explicit close method.
            drop(journal);
        }

        let recovery = OpJournal::recover_and_repair(&path).expect("recover");
        assert!(!recovery.discarded_tail);
        assert_eq!(recovery.ops, ops);

        let mut replayed = Document::new();
        replayed.apply_all(&recovery.ops);
        assert_eq!(replayed.get(20, "class"), expected.get(20, "class"));
        assert_eq!(replayed.is_removed(10), expected.is_removed(10));
        assert_eq!(replayed.children(1), expected.children(1));
    }

    #[test]
    fn ignores_truncated_trailing_partial_write() {
        let dir = TempDir::new("partial");
        let path = dir.join("doc.jsonl");
        let committed = sample_ops();
        let uncommitted = Op::SetProperty {
            node: 20,
            key: "class".to_owned(),
            value: "px-8 py-4".to_owned(),
            stamp: Stamp::new(7, 1),
        };

        {
            let mut journal = OpJournal::open(path.clone()).expect("open journal");
            for op in &committed {
                journal.append_committed(op).expect("append committed");
            }
            // Simulate a crash midway through writing an uncommitted keystroke.
            let encoded = encode_op(&uncommitted);
            let half = encoded.len() / 2;
            journal
                .file
                .write_all(&encoded.as_bytes()[..half])
                .expect("write partial tail");
            journal.file.flush().expect("flush partial");
        }

        let recovery = OpJournal::recover_and_repair(&path).expect("recover");
        assert!(recovery.discarded_tail);
        assert_eq!(recovery.ops, committed);
        assert!(recovery.valid_bytes > 0);
    }

    #[test]
    fn ignores_corrupt_trailing_line_even_with_newline() {
        let dir = TempDir::new("corrupt");
        let path = dir.join("doc.jsonl");
        let committed = &sample_ops()[..2];

        {
            let mut journal = OpJournal::open(path.clone()).expect("open journal");
            for op in committed {
                journal.append_committed(op).expect("append");
            }
            journal
                .file
                .write_all(b"{\"kind\":\"set_property\",\"broken\":\n")
                .expect("write corrupt line");
            journal.file.flush().expect("flush");
        }

        let recovery = OpJournal::recover_and_repair(&path).expect("recover");
        assert!(recovery.discarded_tail);
        assert_eq!(recovery.ops, committed);
    }

    #[test]
    fn append_after_recovery_repairs_tail_cleanly() {
        let dir = TempDir::new("repair");
        let path = dir.join("doc.jsonl");
        let first = Op::SetProperty {
            node: 10,
            key: "name".to_owned(),
            value: "Before".to_owned(),
            stamp: Stamp::new(1, 1),
        };
        let second = Op::SetProperty {
            node: 10,
            key: "name".to_owned(),
            value: "After".to_owned(),
            stamp: Stamp::new(2, 1),
        };

        {
            let mut journal = OpJournal::open(path.clone()).expect("open");
            journal.append_committed(&first).expect("append first");
            journal
                .file
                .write_all(b"{\"kind\":\"set_proper")
                .expect("partial write");
            journal.file.flush().expect("flush");
        }

        let first_recovery = OpJournal::recover_and_repair(&path).expect("first recover");
        assert!(first_recovery.discarded_tail);
        assert_eq!(first_recovery.ops, vec![first.clone()]);

        {
            let mut journal = OpJournal::open(path.clone()).expect("reopen");
            assert_eq!(journal.path(), path.as_path());
            journal.append_committed(&second).expect("append second");
        }

        let second_recovery = OpJournal::recover_and_repair(&path).expect("second recover");
        assert!(!second_recovery.discarded_tail);
        assert_eq!(second_recovery.ops, vec![first, second]);
    }

    #[test]
    fn missing_and_empty_journals_recover_empty() {
        let dir = TempDir::new("empty");
        let missing = dir.join("does-not-exist.jsonl");
        let r1 = OpJournal::recover_and_repair(&missing).expect("missing");
        assert!(!r1.discarded_tail);
        assert!(r1.ops.is_empty());

        let empty = dir.join("empty.jsonl");
        let _j = OpJournal::open(empty.clone()).expect("create empty");
        let r2 = OpJournal::recover_and_repair(&empty).expect("empty");
        assert!(!r2.discarded_tail);
        assert!(r2.ops.is_empty());
    }
}
