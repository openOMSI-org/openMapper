//! A failed installation rolls back the files already changed. Staging lives beside each
//! destination, so renames never cross file systems. This is not crash recovery: the
//! map's regular backups are still needed after a power loss or a failed rollback.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::safe::Op;

static SERIAL: AtomicU64 = AtomicU64::new(0);

struct Staged {
    dir: PathBuf,
    original: bool,
}

#[derive(Default)]
struct Staging {
    entries: Vec<Staged>,
    preserve: bool,
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.preserve {
            for entry in &self.entries {
                if let Err(e) = std::fs::remove_dir_all(&entry.dir) {
                    log::warn!("{}: {e}", entry.dir.display());
                }
            }
        }
    }
}

fn directory(parent: &Path) -> io::Result<PathBuf> {
    loop {
        let n = SERIAL.fetch_add(1, Ordering::Relaxed);
        let dir = parent.join(format!(".openmapper-save-{}-{n}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Ok(()) => return Ok(dir),
            Err(e) => return Err(e),
        }
    }
}

fn remove_file(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

/// One file's replacement and its rollback copy, beside it.
fn stage(op: &Op) -> io::Result<Staged> {
    let path = op.path();
    let original = match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => true,
        Ok(_) => return Err(io::Error::other(format!("not a regular file: {}", path.display()))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let dir = directory(parent)?;
    let staged = Staged { dir: dir.clone(), original };
    let ready = (|| {
        if original {
            // The copy is written through a handle of its own, opened for writing: on Windows
            // FlushFileBuffers refuses a read-only handle with "Access is denied (os error 5)"
            // (#163), and `fs::copy` would also carry a read-only attribute over to the copy.
            let old = dir.join("old");
            let mut copy = std::fs::File::create(&old)?;
            io::copy(&mut std::fs::File::open(path)?, &mut copy)?;
            to_drive(&copy)?;
            drop(copy);
            std::fs::set_permissions(&old, std::fs::metadata(path)?.permissions())?;
        }
        if let Op::Write(_, bytes) = op {
            let mut file = std::fs::File::create(dir.join("new"))?;
            file.write_all(bytes)?;
            to_drive(&file)?;
        }
        Ok(())
    })();
    match ready {
        Ok(()) => Ok(staged),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

/// A file's data handed to the drive. On macOS `sync_all` also flushes the drive's cache
/// (F_FULLFSYNC, 10 to 20 ms each): a whole map's save took two minutes. There a plain fsync
/// is made per file and the cache is flushed once for all of them (`flush_drive`).
fn to_drive(f: &std::fs::File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor is the open file's own for the length of the call
        if unsafe { libc::fsync(f.as_raw_fd()) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }
    #[cfg(not(target_os = "macos"))]
    f.sync_all()
}

/// The drive's cache written out, through any one staged file (macOS; elsewhere each file's
/// fsync already did).
fn flush_drive(entries: &[Staged]) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    if let Some(f) = entries.iter().flat_map(|e| [e.dir.join("new"), e.dir.join("old")]).find(|p| p.exists()) {
        std::fs::File::open(f)?.sync_all()?;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = entries;
    Ok(())
}

pub fn commit(ops: &[Op]) -> anyhow::Result<()> {
    install(ops, |_, op, dir| match op {
        Op::Write(path, _) => std::fs::rename(dir.join("new"), path),
        Op::Remove(path) => remove_file(path),
    })
}

fn install(ops: &[Op], mut apply: impl FnMut(usize, &Op, &Path) -> io::Result<()>) -> anyhow::Result<()> {
    let mut staging = Staging::default();
    let mut paths = std::collections::HashSet::new();
    for op in ops {
        anyhow::ensure!(paths.insert(op.path()), "duplicate save destination: {}", op.path().display());
    }
    // No destination changes until both its replacement and its rollback copy are ready. A
    // whole map is thousands of files: they are staged on several threads.
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    let chunk = ops.len().div_ceil(threads).max(1);
    let staged: Vec<Vec<io::Result<Staged>>> = std::thread::scope(|s| {
        let workers: Vec<_> = ops.chunks(chunk).map(|part| s.spawn(move || part.iter().map(stage).collect::<Vec<_>>())).collect();
        workers.into_iter().map(|w| w.join().unwrap_or_else(|_| vec![Err(io::Error::other("a thread staging the save stopped"))])).collect()
    });
    let mut failed = None;
    for r in staged.into_iter().flatten() {
        match r {
            Ok(entry) => staging.entries.push(entry),
            Err(e) => failed = failed.or(Some(e)),
        }
    }
    if let Some(e) = failed {
        return Err(e.into());
    }
    // (every staged file is on the drive; one flush of its cache makes them all stay there
    // before any of them takes an old file's place)
    flush_drive(&staging.entries)?;
    for (i, (op, entry)) in ops.iter().zip(&staging.entries).enumerate() {
        if let Err(error) = apply(i, op, &entry.dir) {
            let mut failed = Vec::new();
            for (done, kept) in ops[..i].iter().zip(&staging.entries[..i]).rev() {
                let result = if kept.original {
                    std::fs::rename(kept.dir.join("old"), done.path())
                } else {
                    remove_file(done.path())
                };
                if let Err(e) = result {
                    failed.push(format!("{}: {e} (original: {})", done.path().display(), kept.dir.join("old").display()));
                }
            }
            if !failed.is_empty() {
                staging.preserve = true;
                anyhow::bail!("{}: {error}; rollback failed: {}", op.path().display(), failed.join("; "));
            }
            anyhow::bail!("{}: {error}; changes rolled back", op.path().display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Many files staged on several threads land each in its own place, the old ones replaced,
    /// and no staging folder is left behind.
    #[test]
    fn many_files_staged_at_once_each_land_in_place() {
        let root = std::env::temp_dir().join(format!("openmapper-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        for i in (0..200).step_by(3) {
            std::fs::write(root.join(format!("f{i}")), b"old").unwrap();
        }
        let ops: Vec<Op> = (0..200).map(|i| Op::Write(root.join(if i % 2 == 0 { format!("f{i}") } else { format!("sub/f{i}") }), format!("new {i}").into_bytes())).collect();
        commit(&ops).unwrap();
        for (i, op) in ops.iter().enumerate() {
            assert_eq!(std::fs::read_to_string(op.path()).unwrap(), format!("new {i}"));
        }
        let left = |d: &Path| std::fs::read_dir(d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".openmapper-save")).count();
        assert_eq!(left(&root) + left(&root.join("sub")), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_late_failure_restores_replaced_removed_and_new_files() {
        let root = std::env::temp_dir().join(format!("openmapper-rollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("replace"), b"old").unwrap();
        std::fs::write(root.join("remove"), b"keep").unwrap();
        let ops = vec![
            Op::Write(root.join("replace"), b"new".to_vec()),
            Op::Remove(root.join("remove")),
            Op::Write(root.join("created"), b"new".to_vec()),
            Op::Write(root.join("last"), b"last".to_vec()),
        ];
        for fail_at in 0..ops.len() {
            let result = install(&ops, |i, op, dir| {
                if i == fail_at {
                    return Err(io::Error::other("simulated filesystem failure"));
                }
                match op {
                    Op::Write(path, _) => std::fs::rename(dir.join("new"), path),
                    Op::Remove(path) => remove_file(path),
                }
            });
            assert!(result.is_err());
            assert_eq!(std::fs::read(root.join("replace")).unwrap(), b"old");
            assert_eq!(std::fs::read(root.join("remove")).unwrap(), b"keep");
            assert!(!root.join("created").exists());
            assert!(!root.join("last").exists());
            assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        }
        commit(&ops).unwrap();
        assert_eq!(std::fs::read(root.join("replace")).unwrap(), b"new");
        assert!(!root.join("remove").exists());
        assert!(root.join("created").is_file() && root.join("last").is_file());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A read-only original is replaced and its rollback copy keeps the original's permissions
    /// (#163: the copy used to be synced through a read-only handle, which Windows refuses).
    #[test]
    fn a_read_only_original_is_staged_and_replaced() {
        let root = std::env::temp_dir().join(format!("openmapper-readonly-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("map.ter");
        std::fs::write(&file, b"old").unwrap();
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms).unwrap();
        let staged = stage(&Op::Write(file.clone(), b"new".to_vec())).unwrap();
        assert_eq!(std::fs::read(staged.dir.join("old")).unwrap(), b"old");
        assert!(std::fs::metadata(staged.dir.join("old")).unwrap().permissions().readonly());
        let mut perms = std::fs::metadata(staged.dir.join("old")).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(staged.dir.join("old"), perms.clone()).unwrap();
        std::fs::set_permissions(&file, perms).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn preparation_failure_cleans_up_without_changing_files() {
        let root = std::env::temp_dir().join(format!("openmapper-stage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("blocked")).unwrap();
        std::fs::write(root.join("first"), b"old").unwrap();
        let ops = [Op::Write(root.join("first"), b"new".to_vec()), Op::Write(root.join("blocked"), vec![])];
        assert!(commit(&ops).is_err());
        assert_eq!(std::fs::read(root.join("first")).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_failed_rollback_keeps_the_original_for_manual_recovery() {
        let root = std::env::temp_dir().join(format!("openmapper-rollback-failed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let first = root.join("first");
        std::fs::write(&first, b"original").unwrap();
        let ops = [Op::Remove(first.clone()), Op::Write(root.join("last"), vec![])];
        let error = install(&ops, |i, op, _| {
            if i == 0 {
                return std::fs::remove_file(op.path());
            }
            // Another process puts a directory where the original must be restored.
            std::fs::create_dir(&first)?;
            Err(io::Error::other("simulated installation failure"))
        }).unwrap_err();
        assert!(error.to_string().contains("rollback failed"));
        let originals: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path().join("old")).filter(|p| p.is_file()).collect();
        assert_eq!(originals.len(), 1);
        assert_eq!(std::fs::read(&originals[0]).unwrap(), b"original");
        std::fs::remove_dir_all(root).unwrap();
    }
}
