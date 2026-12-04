//! Who put an object or spline on the map and who changed it last: the versions of the branch,
//! oldest first, looked at only where its tile's file changed.

use super::diff::{self, What};
use super::{Commit, Repo};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Blame {
    /// The version it came in with.
    pub added: Option<Commit>,
    /// The last version that changed it (moved it, or anything else).
    pub changed: Option<Commit>,
}

/// The versions `tip` was made from along its first parents, oldest first.
fn line(repo: &Repo, tip: &str) -> Vec<Commit> {
    let mut out = Vec::new();
    let mut at = repo.commit(tip);
    while let Some(c) = at {
        at = c.parents.first().and_then(|p| repo.commit(p));
        out.push(c);
    }
    out.reverse();
    out
}

/// Blame for element `id` of tile file `rel` (lower case) up to version `tip`.
pub fn blame(repo: &Repo, tip: &str, rel: &str, what: What, id: i64) -> anyhow::Result<Blame> {
    let mut b = Blame::default();
    let mut last_hash: Option<&String> = None;
    let mut last: Option<diff::Element> = None;
    let versions = line(repo, tip);
    for c in &versions {
        let h = c.files.get(rel);
        if h == last_hash && last_hash.is_some() {
            continue;
        }
        last_hash = h;
        let now = match h {
            Some(h) => diff::element_map(&diff::parse_tile(rel, &repo.get(h)?)).remove(&(what, id)),
            None => None,
        };
        match (&last, &now) {
            (None, Some(_)) => {
                b.added = Some(c.clone());
                b.changed = Some(c.clone());
            }
            (Some(x), Some(y)) if x != y => b.changed = Some(c.clone()),
            _ => {}
        }
        last = now;
    }
    Ok(b)
}
