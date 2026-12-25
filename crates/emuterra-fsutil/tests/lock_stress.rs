//! Stress: many threads taking the same lock and publishing the same file.
//!
//! On Windows a file that was just deleted stays "delete pending" until its last
//! handle closes; `CreateFile`/`MoveFileEx` on that name fail with
//! `ERROR_ACCESS_DENIED`. The lock loop must retry that, not return a hard error.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use emuterra_fsutil::{write_atomic_detailed, FileLock, LockOptions};

const THREADS: usize = 8;
const ROUNDS: usize = 150;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("emuterra-fsutil-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn many_threads_acquire_and_release_the_same_lock() {
    let dir = tmpdir("lock");
    let target = Arc::new(dir.join("settings.toml"));
    let counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let handles: Vec<_> = (0..THREADS)
        .map(|_| {
            let target = Arc::clone(&target);
            let counter = Arc::clone(&counter);
            thread::spawn(move || {
                for _ in 0..ROUNDS {
                    let lock = FileLock::acquire_with(&target, LockOptions::new(30_000, 60_000))
                        .expect("lock must be acquired within the wait budget");
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    drop(lock);
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(
        counter.load(std::sync::atomic::Ordering::SeqCst),
        THREADS * ROUNDS
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn many_threads_write_the_same_file_under_the_lock() {
    let dir = tmpdir("write");
    let target = Arc::new(dir.join("index.toml"));
    let handles: Vec<_> = (0..THREADS)
        .map(|t| {
            let target = Arc::clone(&target);
            thread::spawn(move || {
                for r in 0..ROUNDS {
                    let _lock = FileLock::acquire_with(&target, LockOptions::new(30_000, 60_000))
                        .expect("lock must be acquired within the wait budget");
                    write_atomic_detailed(&target, format!("t = {t}\nr = {r}\n").as_bytes())
                        .expect("atomic write must succeed");
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert!(std::fs::read_to_string(&*target)
        .unwrap()
        .starts_with("t = "));
    let _ = std::fs::remove_dir_all(&dir);
}
