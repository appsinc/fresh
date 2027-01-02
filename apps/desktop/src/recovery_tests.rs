//! Production crash-recovery op-journal and subprocess `SIGKILL` test suite (Phase H).
//!
//! Exercises `crate::journal::OpJournal` and its integration with `session.rs`
//! inside unique temp directories under `std::env::temp_dir()`, never touching
//! the user's home directory.

#[cfg(test)]
mod tests {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use crdt::{Document, FracIndex, Op, Stamp};

    use crate::journal::{OpJournal, encode_op, path_in};
    use crate::session::with_journal_dir;
    use crate::{State, api};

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

    fn offline_api() -> api::Api {
        api::Api::at("http://127.0.0.1:1".to_owned(), "test-token".to_owned())
    }

    fn file_row(id: &str, name: &str) -> api::FileRow {
        api::FileRow {
            id: id.to_owned(),
            name: name.to_owned(),
            project: None,
            updated_at: 0,
        }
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
                journal.append(op).expect("append op");
            }
            // Simulated abrupt exit: drop without explicit close method.
            drop(journal);
        }

        let recovery = OpJournal::load_and_repair(&path).expect("recover");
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
                journal.append(op).expect("append committed");
            }
            // Simulate a crash midway through writing an uncommitted keystroke.
            let encoded = encode_op(&uncommitted);
            let half = encoded.len() / 2;
            let mut raw = OpenOptions::new().append(true).open(&path).expect("reopen");
            raw.write_all(&encoded.as_bytes()[..half])
                .expect("write partial tail");
            raw.flush().expect("flush partial");
        }

        let recovery = OpJournal::load_and_repair(&path).expect("recover");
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
                journal.append(op).expect("append");
            }
            let mut raw = OpenOptions::new().append(true).open(&path).expect("reopen");
            raw.write_all(b"{\"kind\":\"set_property\",\"broken\":\n")
                .expect("write corrupt line");
            raw.flush().expect("flush");
        }

        let recovery = OpJournal::load_and_repair(&path).expect("recover");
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
            journal.append(&first).expect("append first");
            let mut raw = OpenOptions::new().append(true).open(&path).expect("reopen");
            raw.write_all(b"{\"kind\":\"set_proper")
                .expect("partial write");
            raw.flush().expect("flush");
        }

        let first_recovery = OpJournal::load_and_repair(&path).expect("first recover");
        assert!(first_recovery.discarded_tail);
        assert_eq!(first_recovery.ops, vec![first.clone()]);

        {
            let mut journal = OpJournal::open(path.clone()).expect("reopen");
            assert_eq!(journal.path(), path.as_path());
            journal.append(&second).expect("append second");
        }

        let second_recovery = OpJournal::load_and_repair(&path).expect("second recover");
        assert!(!second_recovery.discarded_tail);
        assert_eq!(second_recovery.ops, vec![first, second]);
    }

    #[test]
    fn missing_and_empty_journals_recover_empty() {
        let dir = TempDir::new("empty");
        let missing = dir.join("does-not-exist.jsonl");
        let r1 = OpJournal::load_and_repair(&missing).expect("missing");
        assert!(!r1.discarded_tail);
        assert!(r1.ops.is_empty());
        assert!(
            !missing.exists(),
            "loading a missing journal must not create it"
        );

        let empty = dir.join("empty.jsonl");
        let _j = OpJournal::open(empty.clone()).expect("create empty");
        let r2 = OpJournal::load_and_repair(&empty).expect("empty");
        assert!(!r2.discarded_tail);
        assert!(r2.ops.is_empty());
    }

    #[test]
    fn session_replays_journal_on_open_persists_new_ops_and_compacts() {
        let dir = TempDir::new("session");
        let file_id = "file_crash_replay_1";
        let journal_path = path_in(&dir.path, file_id).expect("journal path");
        let ops = sample_ops();

        // Pre-populate the crash journal as if an earlier process exited abruptly.
        {
            let mut journal = OpJournal::open(journal_path.clone()).expect("open");
            journal.append_batch(&ops).expect("append committed ops");
        }

        with_journal_dir(Some(dir.path.clone()), || {
            let mut s = State {
                api: Some(offline_api()),
                auth_auto: false,
                ..State::default()
            };
            s.open(file_row(file_id, "Recovered doc"));

            assert_eq!(s.doc.editor.document().get(20, "class"), Some("px-4 py-2"));
            assert!(s.doc.editor.document().is_removed(10));
            assert_eq!(s.doc.link.pending().len(), ops.len());

            // A new local edit persisted via sync_journal lands durably on disk.
            let extra = Op::SetProperty {
                node: 20,
                key: "name".to_owned(),
                value: "Updated after restart".to_owned(),
                stamp: Stamp::new(7, 1),
            };
            s.doc.incorporate(std::slice::from_ref(&extra));
            s.sync_journal();

            let recovered = OpJournal::load_and_repair(&journal_path).expect("recover");
            assert!(!recovered.discarded_tail);
            assert_eq!(recovered.ops.len(), ops.len() + 1);
            assert_eq!(recovered.ops.last(), Some(&extra));

            // Direct persist_journal_ops also appends cleanly.
            let direct = Op::SetProperty {
                node: 20,
                key: "class".to_owned(),
                value: "px-6".to_owned(),
                stamp: Stamp::new(8, 1),
            };
            s.persist_journal_ops(std::slice::from_ref(&direct));
            let after_direct = OpJournal::load_and_repair(&journal_path).expect("recover direct");
            assert_eq!(after_direct.ops.len(), ops.len() + 2);
            assert_eq!(after_direct.ops.last(), Some(&direct));

            // Compacting reconciles disk back to the live pending queue.
            s.compact_journal();
            let after_compact = OpJournal::load_and_repair(&journal_path).expect("recover compact");
            assert_eq!(after_compact.ops.len(), ops.len() + 1);
        });
    }

    #[test]
    fn session_with_auth_auto_false_never_touches_default_home_journal() {
        let mut s = State {
            api: Some(offline_api()),
            auth_auto: false,
            ..State::default()
        };
        s.open(file_row("file_headless_isolation", "Headless"));
        assert!(
            s.journal_path().is_none(),
            "headless state with auth_auto == false must not resolve a $HOME journal path"
        );
        assert_eq!(s.replay_journal(), 0);
        s.persist_journal_ops(&sample_ops());
        s.sync_journal();
        s.compact_journal();
    }

    /// Child entrypoint for [`kill_9_mid_edit_recovers_every_committed_op`].
    ///
    /// Returns immediately during normal test runs when
    /// `FRESH_RECOVERY_CHILD_JOURNAL` is unset.
    #[cfg(unix)]
    #[test]
    fn kill_9_child_helper() {
        let Ok(path) = std::env::var("FRESH_RECOVERY_CHILD_JOURNAL") else {
            return;
        };
        let path = PathBuf::from(path);
        let committed = sample_ops();
        let uncommitted = Op::SetProperty {
            node: 20,
            key: "class".to_owned(),
            value: "px-12 py-6 bg-red-500".to_owned(),
            stamp: Stamp::new(99, 1),
        };

        let mut journal = OpJournal::open(path.clone()).expect("child open journal");
        for op in &committed {
            journal.append(op).expect("child append committed op");
        }

        // Write a partial uncommitted trailing byte slice without newline so
        // SIGKILL leaves a genuine torn tail on disk.
        let encoded = encode_op(&uncommitted);
        let half = encoded.len() / 2;
        let mut raw = OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("child reopen raw");
        raw.write_all(&encoded.as_bytes()[..half])
            .expect("child write partial tail");
        raw.flush().expect("child flush partial tail");

        println!("\nREADY");
        std::io::stdout().flush().expect("child flush stdout");

        // Block until the parent sends SIGKILL (bounded so an orphan never hangs).
        for _ in 0..300 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[cfg(unix)]
    #[test]
    fn kill_9_mid_edit_recovers_every_committed_op() {
        use std::io::{BufRead, BufReader, Read};
        use std::os::unix::process::ExitStatusExt;
        use std::process::{Command, Stdio};

        let dir = TempDir::new("kill9");
        let path = dir.join("sigkill.jsonl");
        let exe = std::env::current_exe().expect("current test binary");

        let mut child = Command::new(exe)
            .args([
                "--exact",
                "recovery_tests::tests::kill_9_child_helper",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("FRESH_RECOVERY_CHILD_JOURNAL", &path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn child test process");

        let stdout = child.stdout.take().expect("child stdout pipe");
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let mut ready = false;
        loop {
            line.clear();
            let n = reader.read_line(&mut line).expect("read child stdout");
            if n == 0 {
                break;
            }
            if line.trim() == "READY" || line.trim().ends_with("READY") {
                ready = true;
                break;
            }
        }

        if !ready {
            let mut stderr = String::new();
            if let Some(mut err) = child.stderr.take() {
                let _ = err.read_to_string(&mut stderr);
            }
            let status = child.wait().expect("wait exited child");
            panic!("child never printed READY (status={status:?}, stderr={stderr})");
        }

        // Send genuine SIGKILL (kill -9) to the live child process.
        let pid = child.id();
        let kill_status = Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status()
            .expect("invoke kill -9");
        assert!(kill_status.success(), "kill -9 must succeed");

        let exit = child.wait().expect("wait for SIGKILL child");
        assert_eq!(
            exit.signal(),
            Some(9),
            "child must die from signal 9 (SIGKILL), got {exit:?}"
        );

        // 1 & 2. Re-open the journal in the parent: every committed op survives
        // byte-identically and the partial uncommitted tail is cleanly truncated.
        let committed = sample_ops();
        let recovery = OpJournal::load_and_repair(&path).expect("recover after SIGKILL");
        assert!(
            recovery.discarded_tail,
            "partial uncommitted trailing write must be detected and truncated"
        );
        assert_eq!(
            recovery.ops, committed,
            "every committed op must survive SIGKILL byte-identically"
        );

        let mut expected = Document::new();
        expected.apply_all(&committed);
        let mut replayed = Document::new();
        replayed.apply_all(&recovery.ops);
        assert_eq!(replayed.get(20, "class"), expected.get(20, "class"));
        assert_eq!(replayed.is_removed(10), expected.is_removed(10));
        assert_eq!(replayed.children(1), expected.children(1));

        // 3. Appending a new op after recovery works cleanly with no corrupt tail.
        let after_op = Op::SetProperty {
            node: 20,
            key: "name".to_owned(),
            value: "Post-crash edit".to_owned(),
            stamp: Stamp::new(100, 1),
        };
        {
            let mut reopened = OpJournal::open(path.clone()).expect("reopen after SIGKILL");
            reopened
                .append(&after_op)
                .expect("append new op after recovery");
        }

        let second_recovery =
            OpJournal::load_and_repair(&path).expect("reload after post-recovery append");
        assert!(
            !second_recovery.discarded_tail,
            "journal must be clean after repair and append"
        );
        let mut all_expected = committed;
        all_expected.push(after_op);
        assert_eq!(second_recovery.ops, all_expected);
    }
}
