//! A change proposal as one file (`.ompatch`, a zip): what a branch changed against the version
//! it started from, and that version's own copies of the changed files, so the proposal can be
//! merged three ways even into a map that never had that version.

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Commit, Files, Repo};
use crate::i18n::tr;

pub const EXTENSION: &str = "ompatch";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    /// The version the changes are against.
    pub base: String,
    pub message: String,
    pub author: String,
    pub branch: String,
    pub time: u64,
    /// The changed files: their new content (None: removed).
    pub files: BTreeMap<String, Option<String>>,
    /// The same files as the base version has them (None: it had none).
    pub base_files: BTreeMap<String, Option<String>>,
    #[serde(default)]
    pub case: BTreeMap<String, String>,
}

/// Write what version `tip` changed against `base` into `out`. How many files it holds.
pub fn export(repo: &Repo, tip: &str, base: &str, out: &Path) -> anyhow::Result<usize> {
    let (Some(t), Some(b)) = (repo.commit(tip), repo.commit(base)) else { anyhow::bail!(tr("No such version", "Нет такой версии")) };
    let mut files = BTreeMap::new();
    let mut base_files = BTreeMap::new();
    for rel in t.files.keys().chain(b.files.keys()) {
        if t.files.get(rel) != b.files.get(rel) {
            files.insert(rel.clone(), t.files.get(rel).cloned());
            base_files.insert(rel.clone(), b.files.get(rel).cloned());
        }
    }
    // (the messages of the versions since the base, oldest first)
    let before = repo.ancestors(base);
    let mut since: Vec<Commit> = repo.ancestors(tip).iter().filter(|id| !before.contains(*id)).filter_map(|id| repo.commit(id)).collect();
    since.sort_by_key(|c| c.time);
    let message = since.iter().map(|c| super::first_line(&c.message)).filter(|m| !m.is_empty()).collect::<Vec<_>>().join("\n");
    let case = t.case.iter().filter(|(k, _)| files.contains_key(*k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    let m = Manifest { format: 1, base: base.to_string(), message, author: t.author.clone(), branch: t.branch.clone(), time: t.time, files, base_files, case };
    let mut z = zip::ZipWriter::new(std::fs::File::create(out)?);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    z.start_file("manifest.json", opts)?;
    z.write_all(&serde_json::to_vec_pretty(&m)?)?;
    let blobs: std::collections::BTreeSet<&String> = m.files.values().chain(m.base_files.values()).flatten().collect();
    for h in blobs {
        z.start_file(format!("objects/{h}"), opts)?;
        z.write_all(&repo.get(h)?)?;
    }
    z.finish()?;
    Ok(m.files.len())
}

/// A proposal read in.
#[derive(Debug, Clone)]
pub struct Imported {
    pub branch: String,
    pub commit: Commit,
    pub manifest: Manifest,
    /// The map has the version the proposal is against (otherwise its base is made from the
    /// map's last version and the proposal's copies of the changed files).
    pub base_known: bool,
}

pub fn read_manifest(path: &Path) -> anyhow::Result<Manifest> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let mut s = String::new();
    z.by_name("manifest.json")?.read_to_string(&mut s)?;
    Ok(serde_json::from_str(&s)?)
}

/// Read a proposal in as a new branch `proposal/<its branch>`.
pub fn import(repo: &Repo, path: &Path) -> anyhow::Result<Imported> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let manifest = read_manifest(path)?;
    let wanted: std::collections::BTreeSet<&String> = manifest.files.values().chain(manifest.base_files.values()).flatten().collect();
    for h in wanted {
        let mut b = Vec::new();
        z.by_name(&format!("objects/{h}"))?.read_to_end(&mut b)?;
        if super::hash(&b) != *h {
            anyhow::bail!("{}: {h}", tr("a file of the proposal is damaged", "файл предложения повреждён"));
        }
        repo.put(&b)?;
    }
    let _l = super::lock();
    let refs = repo.refs();
    let mut branch = format!("proposal/{}", manifest.branch);
    let mut n = 2;
    while refs.branches.contains_key(&branch) {
        branch = format!("proposal/{}-{n}", manifest.branch);
        n += 1;
    }
    let patch = |mut f: Files, with: &BTreeMap<String, Option<String>>| {
        for (rel, h) in with {
            match h {
                Some(h) => f.insert(rel.clone(), h.clone()),
                None => f.remove(rel),
            };
        }
        f
    };
    let (base, base_known) = match repo.commit(&manifest.base) {
        Some(b) => (b, true),
        None => {
            let Some(head) = repo.head() else { anyhow::bail!(tr("The map has no history yet", "У карты ещё нет истории")) };
            // (with no parent: the merge meets the proposal here, not at the map's last version)
            let files = patch(head.files.clone(), &manifest.base_files);
            let b = repo.record(files, head.case.clone(), Vec::new(), &branch, tr("The version the proposal is against (as it had it)", "Версия, от которой сделано предложение (как в нём)"), &manifest.author)?;
            (b, false)
        }
    };
    let mut case = base.case.clone();
    case.extend(manifest.case.clone());
    let files = patch(base.files.clone(), &manifest.files);
    let message = if manifest.message.is_empty() { tr("Proposal", "Предложение").to_string() } else { manifest.message.clone() };
    let commit = repo.record(files, case, vec![base.id.clone()], &branch, &message, &manifest.author)?;
    Ok(Imported { branch, commit, manifest, base_known })
}
