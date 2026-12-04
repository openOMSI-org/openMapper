//! The map's history on a small map saved for real: versions kept once, branches switched back
//! and forth, what changed, merges clean and in conflict, proposals and who changed what.

use std::collections::BTreeMap;

use omsi_map::MapObject;

use super::diff::{Kind, What};
use super::merge::Side;
use super::*;
use crate::doc::tests::{sample_map, scratch};
use crate::doc::Document;
use crate::install::Roots;

fn setup(name: &str) -> (Roots, Repo) {
    let roots = scratch(&format!("vcs-{name}"));
    let mut doc = sample_map(&roots);
    crate::doc::save(&mut doc).unwrap();
    let repo = Repo::of(&doc.dir);
    repo.snapshot("first", "tester").unwrap().unwrap();
    (roots, repo)
}

fn load(roots: &Roots, repo: &Repo) -> Document {
    Document::load(roots, &repo.map_dir.join("global.cfg"), |_| {}).unwrap()
}

/// Read the map, change it, save it whole and keep the version.
fn edit(roots: &Roots, repo: &Repo, message: &str, f: impl FnOnce(&mut Document)) -> Commit {
    let mut doc = load(roots, repo);
    f(&mut doc);
    doc.tiles.values_mut().for_each(|t| t.dirty = true);
    doc.global_dirty = true;
    crate::doc::save(&mut doc).unwrap();
    repo.snapshot(message, "tester").unwrap().expect("the edit changed nothing")
}

fn object(doc: &Document, id: i64) -> Option<&MapObject> {
    doc.tiles.values().flat_map(|t| t.tile.objects.iter()).find(|o| o.id == id)
}

fn move_object(doc: &mut Document, id: i64, x: f64) {
    doc.tiles.values_mut().flat_map(|t| t.tile.objects.iter_mut()).find(|o| o.id == id).unwrap().pos[0] = x;
}

fn add_object(doc: &mut Document, x: f64) -> i64 {
    let id = doc.new_id();
    doc.tiles.get_mut(&(1, 0)).unwrap().tile.objects.push(MapObject { file: "Sceneryobjects\\new.sco".into(), id, pos: [x, 10.0, 0.0], ..Default::default() });
    id
}

#[test]
fn a_file_is_kept_once() {
    let _map = crate::doc::one_map();
    let (roots, repo) = setup("dedup");
    let a = repo.put(b"same bytes").unwrap();
    assert_eq!(repo.put(b"same bytes").unwrap(), a);
    assert_eq!(repo.get(&a).unwrap(), b"same bytes");
    // a file a crash left empty is written again; one damaged is found out, not used
    let kept = repo.root.join("objects").join(&a[..2]).join(&a);
    std::fs::write(&kept, b"").unwrap();
    repo.put(b"same bytes").unwrap();
    assert_eq!(repo.get(&a).unwrap(), b"same bytes");
    std::fs::write(&kept, b"not what it was").unwrap();
    assert!(repo.get(&a).is_err());
    std::fs::remove_file(&kept).unwrap();
    let count = || walk(&repo.root.join("objects"));
    let before = count();
    // (one tile's objects changed: only that file is new)
    let c = edit(&roots, &repo, "moved", |d| move_object(d, 8, 50.0));
    let first = repo.commit(&c.parents[0]).unwrap();
    let differ: Vec<&String> = c.files.keys().filter(|k| c.files.get(*k) != first.files.get(*k)).collect();
    assert!(!differ.is_empty() && differ.len() < c.files.len(), "{differ:?}");
    assert!(count() <= before + differ.len());
    // the same files again: no new version
    assert!(repo.snapshot("again", "tester").unwrap().is_none());
    let _ = std::fs::remove_dir_all(&roots.content);
}

fn walk(d: &std::path::Path) -> usize {
    std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| if e.path().is_dir() { walk(&e.path()) } else { 1 }).sum()
}

fn size(d: &std::path::Path) -> u64 {
    std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| if e.path().is_dir() { size(&e.path()) } else { e.metadata().map(|m| m.len()).unwrap_or(0) }).sum()
}

#[test]
fn branches_switch_back_and_forth() {
    let _map = crate::doc::one_map();
    let (roots, repo) = setup("branches");
    let first = repo.head().unwrap();
    repo.create_branch("idea", &first.id).unwrap();
    repo.switch("idea", "tester").unwrap();
    assert_eq!(repo.refs().head, "idea");
    let c = edit(&roots, &repo, "on the idea", |d| move_object(d, 8, 77.0));
    assert_eq!(c.branch, "idea");
    assert_eq!(c.parents, vec![first.id.clone()]);
    repo.switch(MAIN, "tester").unwrap();
    assert_eq!(object(&load(&roots, &repo), 8).unwrap().pos[0], 10.25);
    repo.switch("idea", "tester").unwrap();
    assert_eq!(object(&load(&roots, &repo), 8).unwrap().pos[0], 77.0);
    // a file the other branch has not goes
    std::fs::write(repo.map_dir.join("extra.txt"), "x").unwrap();
    repo.snapshot("with a file", "tester").unwrap().unwrap();
    repo.switch(MAIN, "tester").unwrap();
    assert!(!repo.map_dir.join("extra.txt").exists());
    repo.rename_branch("idea", "plan").unwrap();
    assert!(repo.refs().branches.contains_key("plan"));
    assert!(repo.delete_branch(MAIN).is_err());
    repo.delete_branch("plan").unwrap();
    // restoring the first version keeps what came after
    let before = repo.head().unwrap();
    let back = repo.restore(&first.id, "tester").unwrap();
    assert_eq!(back.files, first.files);
    assert_eq!(back.parents, vec![before.id]);
    let _ = std::fs::remove_dir_all(&roots.content);
}

#[test]
fn a_diff_tells_what_changed() {
    let _map = crate::doc::one_map();
    let (roots, repo) = setup("diff");
    let a = repo.head().unwrap();
    let mut new_id = 0;
    let b = edit(&roots, &repo, "all sorts", |d| {
        move_object(d, 7, 130.0);
        d.tiles.get_mut(&(0, 0)).unwrap().tile.objects.retain(|o| o.id != 8);
        new_id = add_object(d, 20.0);
        d.tiles.get_mut(&(1, 0)).unwrap().tile.splines[0].length = 90.0;
        d.tiles.get_mut(&(0, -1)).unwrap().terrain.heights[5] = 3.0;
    });
    let d = diff::diff(&repo, &a.files, &b.files).unwrap();
    let kind = |w: What, id: i64| d.items.iter().find(|i| i.what == w && i.id == id).map(|i| i.kind);
    assert_eq!(kind(What::Object, 7), Some(Kind::Moved));
    assert_eq!(kind(What::Object, 8), Some(Kind::Removed));
    assert_eq!(kind(What::Object, new_id), Some(Kind::Added));
    assert_eq!(kind(What::Spline, 10), Some(Kind::Changed));
    assert_eq!(kind(What::Spline, 9), None);
    assert!(d.ground.contains(&(0, -1)));
    assert!(d.files.iter().any(|f| f.rel == "global.cfg"));
    // the place of the added object, on the map
    let added = d.items.iter().find(|i| i.id == new_id).unwrap();
    assert_eq!(added.at, crate::doc::tile_origin((1, 0)) + glam::DVec2::new(20.0, 10.0));
    let _ = std::fs::remove_dir_all(&roots.content);
}

/// Branch `other` from the first version with `theirs` on it, `mine` on main; back on main.
fn two_sides(roots: &Roots, repo: &Repo, mine: impl FnOnce(&mut Document), theirs: impl FnOnce(&mut Document)) -> Commit {
    let first = repo.head().unwrap();
    repo.create_branch("other", &first.id).unwrap();
    repo.switch("other", "tester").unwrap();
    let t = edit(roots, repo, "theirs", theirs);
    repo.switch(MAIN, "tester").unwrap();
    edit(roots, repo, "mine", mine);
    t
}

#[test]
fn edits_apart_merge_cleanly() {
    let _map = crate::doc::one_map();
    let (roots, repo) = setup("clean");
    let t = two_sides(&roots, &repo, |d| move_object(d, 7, 140.0), |d| {
        move_object(d, 8, 60.0);
        d.tiles.get_mut(&(1, 0)).unwrap().tile.splines[0].length = 95.0;
    });
    let m = repo.merge_into_head(&t.id, &BTreeMap::new(), "tester").unwrap();
    assert_eq!(m.parents.len(), 2);
    let doc = load(&roots, &repo);
    assert_eq!(object(&doc, 7).unwrap().pos[0], 140.0);
    assert_eq!(object(&doc, 8).unwrap().pos[0], 60.0);
    assert_eq!(doc.tiles[&(1, 0)].tile.splines[0].length, 95.0);
    // (the row on spline 9 still names it)
    let t0 = &doc.tiles[&(0, 0)].tile;
    assert_eq!(t0.splines[t0.spline_attachments[0].spline_index as usize].id, 9);
    let _ = std::fs::remove_dir_all(&roots.content);
}

#[test]
fn the_same_object_changed_twice_is_a_conflict() {
    let _map = crate::doc::one_map();
    let (roots, repo) = setup("conflict");
    let t = two_sides(&roots, &repo, |d| move_object(d, 7, 140.0), |d| move_object(d, 7, 150.0));
    let mine = repo.head().unwrap();
    let base = repo.merge_base(&mine.id, &t.id).unwrap();
    let m = merge::merge(&repo, &repo.commit(&base).unwrap().files, &mine.files, &t.files, &BTreeMap::new()).unwrap();
    let conflicts: Vec<&merge::Part> = m.parts.iter().filter(|p| p.conflict).collect();
    assert_eq!(conflicts.len(), 1, "{:?}", m.parts);
    assert!(conflicts[0].key.contains("Object") && conflicts[0].key.ends_with(":7"));
    // theirs chosen
    let choice = BTreeMap::from([(conflicts[0].key.clone(), Side::Theirs)]);
    repo.merge_into_head(&t.id, &choice, "tester").unwrap();
    assert_eq!(object(&load(&roots, &repo), 7).unwrap().pos[0], 150.0);
    let _ = std::fs::remove_dir_all(&roots.content);
}

#[test]
fn ids_taken_on_both_sides_are_numbered_on() {
    let _map = crate::doc::one_map();
    let (roots, repo) = setup("clash");
    let (mut a, mut b) = (0, 0);
    let t = two_sides(&roots, &repo, |d| a = add_object(d, 30.0), |d| b = add_object(d, 60.0));
    assert_eq!(a, b, "both sides took the same IDCode");
    let m = repo.merge_into_head(&t.id, &BTreeMap::new(), "tester").unwrap();
    assert_eq!(m.parents.len(), 2);
    let doc = load(&roots, &repo);
    let new: Vec<&MapObject> = doc.tiles[&(1, 0)].tile.objects.iter().filter(|o| o.file.contains("new.sco")).collect();
    assert_eq!(new.len(), 2);
    assert_ne!(new[0].id, new[1].id);
    let highest = doc.tiles.values().flat_map(|t| t.tile.objects.iter().map(|o| o.id).chain(t.tile.splines.iter().map(|s| s.id))).max().unwrap();
    assert!(doc.global.next_id_code > highest, "{} <= {highest}", doc.global.next_id_code);
    let _ = std::fs::remove_dir_all(&roots.content);
}

#[test]
fn text_files_merge_by_their_lines() {
    let none = BTreeMap::new();
    let (out, parts) = merge::text_merge_for_test("a\nb\nc\nd\n", "A\nb\nc\nd\n", "a\nb\nc\nD\n", &none);
    assert_eq!(out, "A\nb\nc\nD\n");
    assert!(parts.iter().all(|p| !p.conflict));
    let (out, parts) = merge::text_merge_for_test("a\nb\n", "a\nx\n", "a\ny\n", &none);
    assert_eq!(out, "a\nx\n");
    assert_eq!(parts.iter().filter(|p| p.conflict).count(), 1);
    // a change of theirs left out
    let skip = BTreeMap::from([(parts[0].key.clone(), Side::Mine)]);
    let (out, _) = merge::text_merge_for_test("a\nb\n", "a\nb\n", "a\nz\n", &skip);
    assert_eq!(out, "a\nb\n");
}

#[test]
fn a_proposal_goes_and_comes_back() {
    let _map = crate::doc::one_map();
    let (roots, repo) = setup("patch");
    let first = repo.head().unwrap();
    repo.create_branch("tram", &first.id).unwrap();
    repo.switch("tram", "tester").unwrap();
    let tip = edit(&roots, &repo, "longer road", |d| d.tiles.get_mut(&(1, 0)).unwrap().tile.splines[0].length = 120.0);
    repo.switch(MAIN, "tester").unwrap();
    edit(&roots, &repo, "mine", |d| move_object(d, 7, 140.0));
    let file = roots.content.join("tram.ompatch");
    assert!(patch::export(&repo, &tip.id, &first.id, &file).unwrap() > 0);
    // into this map: its base is known
    let imp = patch::import(&repo, &file).unwrap();
    assert!(imp.base_known);
    assert_eq!(imp.branch, "proposal/tram");
    assert_eq!(imp.commit.files, tip.files);
    repo.merge_into_head(&imp.commit.id, &BTreeMap::new(), "tester").unwrap();
    let doc = load(&roots, &repo);
    assert_eq!(doc.tiles[&(1, 0)].tile.splines[0].length, 120.0);
    assert_eq!(object(&doc, 7).unwrap().pos[0], 140.0);

    // into a copy of the map with a history of its own: the base comes with the proposal
    let copy = roots.content.join("maps").join("Copy");
    std::fs::create_dir_all(&copy).unwrap();
    for e in std::fs::read_dir(&roots.content.join("maps").join("Roundtrip")).unwrap().flatten() {
        if e.path().is_file() {
            std::fs::copy(e.path(), copy.join(e.file_name())).unwrap();
        }
    }
    let other = Repo::of(&copy);
    other.snapshot("copied", "someone").unwrap().unwrap();
    // (and a change of its own since)
    std::fs::write(other.map_dir.join("note.txt"), "x").unwrap();
    other.snapshot("a note", "someone").unwrap().unwrap();
    let imp = patch::import(&other, &file).unwrap();
    assert!(!imp.base_known);
    let m = other.merge_into_head(&imp.commit.id, &BTreeMap::new(), "someone").unwrap();
    assert!(m.files.contains_key("note.txt"));
    let _ = std::fs::remove_dir_all(&roots.content);
}

#[test]
fn blame_finds_who_added_and_changed() {
    let _map = crate::doc::one_map();
    let (roots, repo) = setup("blame");
    let first = repo.head().unwrap();
    let moved = edit(&roots, &repo, "moved the lime tree", |d| move_object(d, 8, 33.0));
    let other = edit(&roots, &repo, "something else", |d| move_object(d, 7, 140.0));
    let b = blame::blame(&repo, &other.id, "tile_0_0.map", What::Object, 8).unwrap();
    assert_eq!(b.added.map(|c| c.id), Some(first.id));
    assert_eq!(b.changed.map(|c| c.id), Some(moved.id));
    let _ = std::fs::remove_dir_all(&roots.content);
}

#[test]
fn a_message_lists_the_steps_since() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(message_of_steps(&s(&["Move"]), &s(&["Move", "Move", "Move", "Delete"])), "Move ×2, Delete");
    assert_eq!(message_of_steps(&s(&["a", "b"]), &s(&["b", "c"])), "c");
    assert_eq!(message_of_steps(&[], &s(&["x"])), "x");
}

/// A measurement, not a check: how long the first version of a big map takes, and what it keeps
/// (`OPENMAPPER_BIG_MAP=<a map folder, copied first> cargo test --release what_a_big_maps_first_version_costs
/// -- --ignored --nocapture`).
#[test]
#[ignore]
fn what_a_big_maps_first_version_costs() {
    let Some(map) = std::env::var_os("OPENMAPPER_BIG_MAP").map(std::path::PathBuf::from) else {
        eprintln!("OPENMAPPER_BIG_MAP not set: skipped");
        return;
    };
    let repo = Repo::of(&map);
    let _ = std::fs::remove_dir_all(&repo.root);
    let t = std::time::Instant::now();
    let c = repo.snapshot("first", "tester").unwrap().unwrap();
    let first = t.elapsed();
    let t = std::time::Instant::now();
    assert!(repo.snapshot("again", "tester").unwrap().is_none());
    eprintln!("{} files: first version {:.1} s, the same again {:.2} s, kept {} files, {:.0} MB", c.files.len(), first.as_secs_f64(), t.elapsed().as_secs_f64(), walk(&repo.root), size(&repo.root) as f64 / 1e6);
}
