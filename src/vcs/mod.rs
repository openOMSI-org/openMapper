//! The map's history: every save kept as a version, branches, comparing and merging versions,
//! change proposals as files and who changed what. Versions are the map's files as they were
//! (the files `doc::sync::stamp` counts as the map's), kept beside the content folder's maps in
//! `openMapper/history/<map folder>`: each file once by its content (`objects/`), each version a
//! list of them (`commits/`), the branches in `refs.json`.

pub mod blame;
pub mod diff;
pub mod merge;
pub mod patch;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::Digest as _;

use crate::doc::safe::{self, Op};

/// A version's files: their path in the map folder (lower case, `/`) and their content's hash.
pub type Files = BTreeMap<String, String>;

/// The branch a map's history starts on.
pub const MAIN: &str = "main";

/// One version of the map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Commit {
    pub id: String,
    /// The version it was made from (two for a merge; none for the first).
    pub parents: Vec<String>,
    pub branch: String,
    pub message: String,
    pub author: String,
    /// Seconds since 1970.
    pub time: u64,
    pub files: Files,
    /// The files whose name on disk is not all lower case: as it is written.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub case: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
}

/// The branches and the one the map is on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Refs {
    pub head: String,
    pub branches: BTreeMap<String, String>,
}

/// What the files were when last hashed: path -> (size, written, hash), so a version of a big
/// map only reads the files that changed.
#[derive(Default, Serialize, Deserialize)]
struct Cache {
    files: BTreeMap<String, (u64, u64, String)>,
}

/// One map's history.
#[derive(Debug, Clone)]
pub struct Repo {
    pub root: PathBuf,
    pub map_dir: PathBuf,
}

/// One writer at a time: a version recorded after a save on its thread and one asked for in
/// the window must not both move the branch.
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn hash(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes through a temporary name, as the map's own files are.
fn write_json<T: Serialize>(p: &Path, v: &T) -> anyhow::Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    safe::write_atomic(p, &serde_json::to_vec_pretty(v)?)?;
    Ok(())
}

impl Repo {
    /// The history of the map in `map_dir` (beside the content folder's maps, as its backups are:
    /// the game never reads it).
    pub fn of(map_dir: &Path) -> Repo {
        let folder = map_dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let content = map_dir.parent().and_then(Path::parent).unwrap_or(map_dir);
        Repo { root: content.join("openMapper").join("history").join(folder), map_dir: map_dir.to_path_buf() }
    }

    pub fn exists(&self) -> bool {
        self.root.join("refs.json").is_file()
    }

    pub fn refs(&self) -> Refs {
        std::fs::read(self.root.join("refs.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| Refs { head: MAIN.into(), branches: BTreeMap::new() })
    }

    fn save_refs(&self, r: &Refs) -> anyhow::Result<()> {
        write_json(&self.root.join("refs.json"), r)
    }

    fn blob_path(&self, h: &str) -> PathBuf {
        self.root.join("objects").join(&h[..2.min(h.len())]).join(h)
    }

    /// Keep a file's content (once, however many versions have it). Its hash.
    pub fn put(&self, bytes: &[u8]) -> anyhow::Result<String> {
        let h = hash(bytes);
        let p = self.blob_path(&h);
        // (one left empty by a crash is written again)
        if std::fs::metadata(&p).map(|m| m.len() == 0).unwrap_or(true) {
            std::fs::create_dir_all(p.parent().unwrap_or(&self.root))?;
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            z.write_all(bytes)?;
            // (a name of its own for each writer: two files of the same content may be kept at once)
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let tmp = p.with_file_name(format!(".{h}.{}.{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            // (not flushed to the disk file by file: on macOS that is a full flush each, 60 s for
            // the first version of a map of 2000 tiles instead of 3. A file a crash cut short is
            // found by its hash when it is read)
            if let Err(e) = std::fs::write(&tmp, z.finish()?).and_then(|_| std::fs::rename(&tmp, &p)) {
                let _ = std::fs::remove_file(&tmp);
                return Err(e.into());
            }
        }
        Ok(h)
    }

    pub fn get(&self, h: &str) -> anyhow::Result<Vec<u8>> {
        let z = std::fs::read(self.blob_path(h)).map_err(|e| anyhow::anyhow!("{h}: {e}"))?;
        let mut out = Vec::new();
        flate2::read::ZlibDecoder::new(&z[..]).read_to_end(&mut out).map_err(|e| anyhow::anyhow!("{h}: {e}"))?;
        if hash(&out) != h {
            anyhow::bail!("{h}: {}", crate::i18n::tr("a file kept in the history is damaged", "файл в истории повреждён"));
        }
        Ok(out)
    }

    pub fn commit(&self, id: &str) -> Option<Commit> {
        std::fs::read(self.root.join("commits").join(format!("{id}.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok())
    }

    fn write_commit(&self, c: &Commit) -> anyhow::Result<()> {
        write_json(&self.root.join("commits").join(format!("{}.json", c.id)), c)
    }

    /// The tip of the branch the map is on.
    pub fn head(&self) -> Option<Commit> {
        let r = self.refs();
        r.branches.get(&r.head).and_then(|id| self.commit(id))
    }

    /// Every version a branch leads to, newest first.
    pub fn timeline(&self) -> Vec<Commit> {
        let r = self.refs();
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        let mut todo: Vec<String> = r.branches.values().cloned().collect();
        while let Some(id) = todo.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(c) = self.commit(&id) {
                todo.extend(c.parents.iter().cloned());
                out.push(c);
            }
        }
        out.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| b.id.cmp(&a.id)));
        out
    }

    /// `id` and every version before it.
    pub fn ancestors(&self, id: &str) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut todo = vec![id.to_string()];
        while let Some(id) = todo.pop() {
            if seen.insert(id.clone()) {
                if let Some(c) = self.commit(&id) {
                    todo.extend(c.parents);
                }
            }
        }
        seen
    }

    /// The version both came from, the nearest to `b`. Two histories that share none (a
    /// proposal whose base this map has never had) meet at the first version of `b`'s.
    pub fn merge_base(&self, a: &str, b: &str) -> Option<String> {
        let of_a = self.ancestors(a);
        let mut seen = BTreeSet::new();
        let mut todo = VecDeque::from([b.to_string()]);
        let mut root = None;
        while let Some(id) = todo.pop_front() {
            if of_a.contains(&id) {
                return Some(id);
            }
            if !seen.insert(id.clone()) {
                continue;
            }
            match self.commit(&id) {
                Some(c) if c.parents.is_empty() => root = root.or(Some(id)),
                Some(c) => todo.extend(c.parents),
                None => {}
            }
        }
        root
    }

    /// The map's files as they are on disk now, each kept in the store. Only the files whose
    /// size or time changed since they were last looked at are read.
    pub fn files_now(&self) -> anyhow::Result<(Files, BTreeMap<String, String>)> {
        // (one at a time: a comparison with the map as saved and the version a save keeps both
        // write what they hashed)
        let _l = lock();
        self.scan()
    }

    fn scan(&self) -> anyhow::Result<(Files, BTreeMap<String, String>)> {
        let stamp = crate::doc::sync::stamp(&self.map_dir);
        let cache_path = self.root.join("cache.json");
        let old: Cache = std::fs::read(&cache_path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut cache = Cache::default();
        let mut files = Files::new();
        let mut case = BTreeMap::new();
        let mut todo: Vec<(&String, PathBuf)> = Vec::new();
        for (rel, (size, time)) in &stamp.files {
            let on_disk = safe::own_path(&self.map_dir, rel);
            if let Ok(r) = on_disk.strip_prefix(&self.map_dir) {
                let r = r.to_string_lossy().replace('\\', "/");
                if r != *rel {
                    case.insert(rel.clone(), r);
                }
            }
            match old.files.get(rel) {
                Some((s, t, h)) if s == size && t == time && self.blob_path(h).is_file() => {
                    files.insert(rel.clone(), h.clone());
                }
                _ => todo.push((rel, on_disk)),
            }
        }
        // the files to read, hashed and compressed on every core (a big map's first version
        // reads all of it)
        let next = std::sync::atomic::AtomicUsize::new(0);
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
        let done: Vec<anyhow::Result<(String, String)>> = std::thread::scope(|sc| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    sc.spawn(|| {
                        let mut out = Vec::new();
                        while let Some((rel, p)) = todo.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                            out.push(std::fs::read(p).map_err(anyhow::Error::from).and_then(|b| self.put(&b)).map(|h| ((*rel).clone(), h)));
                        }
                        out
                    })
                })
                .collect();
            workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
        });
        for d in done {
            let (rel, h) = d?;
            files.insert(rel, h);
        }
        for (rel, h) in &files {
            let (size, time) = stamp.files[rel];
            cache.files.insert(rel.clone(), (size, time, h.clone()));
        }
        write_json(&cache_path, &cache)?;
        Ok((files, case))
    }

    /// Keep a version and move `branch` onto it.
    pub fn record(&self, files: Files, case: BTreeMap<String, String>, parents: Vec<String>, branch: &str, message: &str, author: &str) -> anyhow::Result<Commit> {
        let time = now();
        let id = hash(format!("{parents:?}{branch}{message}{author}{time}{files:?}{}", std::process::id()).as_bytes())[..20].to_string();
        let c = Commit { id, parents, branch: branch.to_string(), message: message.to_string(), author: author.to_string(), time, files, case, thumbnail: None };
        self.write_commit(&c)?;
        let mut r = self.refs();
        r.branches.insert(branch.to_string(), c.id.clone());
        if r.head.is_empty() {
            r.head = branch.to_string();
        }
        self.save_refs(&r)?;
        Ok(c)
    }

    /// The map's files as a new version on the branch it is on, unless they are the same as
    /// that branch's last one (None then). The first version of a map starts its history.
    pub fn snapshot(&self, message: &str, author: &str) -> anyhow::Result<Option<Commit>> {
        let _l = lock();
        self.snapshot_held(message, author)
    }

    fn snapshot_held(&self, message: &str, author: &str) -> anyhow::Result<Option<Commit>> {
        let started = std::time::Instant::now();
        let (files, case) = self.scan()?;
        crate::render::profile::log_time(&format!("history: {} files looked at", files.len()), started);
        let r = self.refs();
        let head = r.branches.get(&r.head).and_then(|id| self.commit(id));
        if head.as_ref().is_some_and(|h| h.files == files) {
            return Ok(None);
        }
        let parents = head.map(|h| vec![h.id]).unwrap_or_default();
        Ok(Some(self.record(files, case, parents, &r.head, message, author)?))
    }

    /// A version's message, written anew (the version stays where it is).
    pub fn set_message(&self, id: &str, message: &str) -> anyhow::Result<()> {
        let _l = lock();
        let Some(mut c) = self.commit(id) else { anyhow::bail!("{id}: no such version") };
        c.message = message.to_string();
        self.write_commit(&c)
    }

    pub fn create_branch(&self, name: &str, at: &str) -> anyhow::Result<()> {
        let _l = lock();
        let name = name.trim();
        let mut r = self.refs();
        if name.is_empty() || r.branches.contains_key(name) {
            anyhow::bail!("{name}: {}", crate::i18n::tr("a branch of this name is there already", "ветка с таким именем уже есть"));
        }
        r.branches.insert(name.to_string(), at.to_string());
        self.save_refs(&r)
    }

    pub fn rename_branch(&self, from: &str, to: &str) -> anyhow::Result<()> {
        let _l = lock();
        let to = to.trim();
        let mut r = self.refs();
        if to.is_empty() || r.branches.contains_key(to) {
            anyhow::bail!("{to}: {}", crate::i18n::tr("a branch of this name is there already", "ветка с таким именем уже есть"));
        }
        let Some(id) = r.branches.remove(from) else { anyhow::bail!("{from}: no such branch") };
        r.branches.insert(to.to_string(), id);
        if r.head == from {
            r.head = to.to_string();
        }
        self.save_refs(&r)
    }

    /// Not the branch the map is on. Its versions stay in the store.
    pub fn delete_branch(&self, name: &str) -> anyhow::Result<()> {
        let _l = lock();
        let mut r = self.refs();
        if r.head == name {
            anyhow::bail!(crate::i18n::tr("The map is on this branch: switch to another first", "Карта на этой ветке: сначала переключитесь на другую"));
        }
        r.branches.remove(name);
        self.save_refs(&r)
    }

    /// Put `files` into the map folder: every map file they do not have goes, the old ones kept
    /// in a backup first as a save keeps them.
    fn write_files(&self, files: &Files, case: &BTreeMap<String, String>) -> anyhow::Result<()> {
        let now = crate::doc::sync::stamp(&self.map_dir);
        let old: Cache = std::fs::read(self.root.join("cache.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut ops = Vec::new();
        for (rel, h) in files {
            // (unchanged since it was hashed: not written again)
            let same = matches!((old.files.get(rel), now.files.get(rel)), (Some((s, t, oh)), Some((ns, nt))) if s == ns && t == nt && oh == h);
            if !same {
                let name = case.get(rel).unwrap_or(rel);
                ops.push(Op::Write(safe::own_path(&self.map_dir, name), self.get(h)?));
            }
        }
        for rel in now.files.keys().filter(|k| !files.contains_key(*k)) {
            ops.push(Op::Remove(safe::own_path(&self.map_dir, rel)));
        }
        if ops.is_empty() {
            return Ok(());
        }
        for op in &ops {
            if let Some(d) = op.path().parent() {
                std::fs::create_dir_all(d)?;
            }
        }
        safe::backup(&self.map_dir, &ops, &[])?;
        safe::commit(&ops)?;
        // (what was just written is known: hashed again only if it changes)
        self.scan()?;
        Ok(())
    }

    /// Go over to `branch`: what is on disk is kept as a version first, then the branch's
    /// last version is written. The map has to be read again afterwards.
    pub fn switch(&self, branch: &str, author: &str) -> anyhow::Result<()> {
        let _l = lock();
        self.snapshot_held(crate::i18n::tr("Changes before switching branch", "Изменения перед сменой ветки"), author)?;
        let mut r = self.refs();
        let Some(c) = r.branches.get(branch).and_then(|id| self.commit(id)) else { anyhow::bail!("{branch}: no such branch") };
        self.write_files(&c.files, &c.case)?;
        r.head = branch.to_string();
        self.save_refs(&r)
    }

    /// The map as it was in version `id`, as a new version on the branch it is on: nothing
    /// after it is lost.
    pub fn restore(&self, id: &str, author: &str) -> anyhow::Result<Commit> {
        let _l = lock();
        let Some(old) = self.commit(id) else { anyhow::bail!("{id}: no such version") };
        self.snapshot_held(crate::i18n::tr("Changes before restoring a version", "Изменения перед возвратом версии"), author)?;
        self.write_files(&old.files, &old.case)?;
        let r = self.refs();
        let parents = r.branches.get(&r.head).cloned().into_iter().collect();
        let msg = format!("{} «{}»", crate::i18n::tr("Restored the version", "Возвращена версия"), first_line(&old.message));
        self.record(old.files, old.case, parents, &r.head, &msg, author)
    }

    /// Merge `theirs` into the branch the map is on with what `choice` says for each part, write
    /// the result and keep it as a version with both parents.
    pub fn merge_into_head(&self, theirs: &str, choice: &BTreeMap<String, merge::Side>, author: &str) -> anyhow::Result<Commit> {
        let _l = lock();
        self.snapshot_held(crate::i18n::tr("Changes before merging", "Изменения перед слиянием"), author)?;
        let Some(mine) = self.head() else { anyhow::bail!("no version yet") };
        let Some(their) = self.commit(theirs) else { anyhow::bail!("{theirs}: no such version") };
        let base = self.merge_base(&mine.id, theirs).and_then(|b| self.commit(&b));
        let m = merge::merge(self, base.as_ref().map(|b| &b.files).unwrap_or(&Files::new()), &mine.files, &their.files, choice)?;
        let mut case = their.case.clone();
        case.extend(mine.case.clone());
        case.retain(|k, _| m.files.contains_key(k));
        self.write_files(&m.files, &case)?;
        let msg = format!("{} «{}» ({})", crate::i18n::tr("Merged", "Слияние"), their.branch, first_line(&their.message));
        let r = self.refs();
        self.record(m.files, case, vec![mine.id, their.id], &r.head, &msg, author)
    }
}

pub fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

/// The undo steps made since `seen` (the steps there were at the last version), as a message:
/// "Move ×3, Delete". The oldest steps a full undo list let go are allowed for.
pub fn message_of_steps(seen: &[String], now: &[String]) -> String {
    let skip = (0..=seen.len()).find(|&k| now.len() >= seen.len() - k && now[..seen.len() - k] == seen[k..]).map(|k| seen.len() - k).unwrap_or(0);
    let mut out: Vec<(String, usize)> = Vec::new();
    for l in &now[skip..] {
        match out.last_mut() {
            Some((last, n)) if last == l => *n += 1,
            _ => out.push((l.clone(), 1)),
        }
    }
    out.iter().map(|(l, n)| if *n > 1 { format!("{l} ×{n}") } else { l.clone() }).collect::<Vec<_>>().join(", ")
}
