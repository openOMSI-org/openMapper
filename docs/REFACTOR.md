# The 0.3 clean-up: audit, plan and what was done

A pass over all of openMapper before the big release: what was found, what was changed, what it
measured before and after, and what is left. Each step is in commits of its own on
`claude/refactor-and-fixes`; `cargo build --release` and `cargo test --release` passed before
every one of them.

## 1. The safety net

`src/golden.rs` pins what users depend on, byte for byte (the program's version in the files'
headers left out):

* the sample map of `doc/tests.rs` saved: every tile, `.terrain`, `.water`, painting mask and
  `global.cfg`; read and saved whole again it is written the same;
* a road made in the road maker: its `.sli` and textures (its own `.road.json` names where the
  textures came from, so it is read back instead);
* a T junction of a two-lane road: its `.sco` and its mesh; made twice, the same files;
* the timetable's files: `Busstops.cfg`, `StnLinks.cfg`, a `.ttp`, a `.ttr` and a `.ttl`.

A change meant to alter one of these files updates its hash in `golden.rs` on purpose; the test
prints the whole new table. Together with the 772 tests there were before (roads, junctions,
timetable, save, crossing editor, collab, checks), every move below left them green.

## 2. Audit

### Size and tangle

| File | Lines before | After |
|---|---:|---:|
| `src/editor.rs` | 19 147 | 4 017 (+ 14 files in `src/editor/`) |
| `src/ui_crossing.rs` | 6 633 | 2 866 (+ `laying.rs`, `view.rs`, `tests.rs`) |
| `src/app.rs` | 4 729 | 1 091 (+ `actions.rs`, `input.rs`, `frame.rs`, `tests.rs`) |
| `src/ui.rs` | 3 750 | 631 (+ `welcome`, `editor_view`, `left_panel`, `right_panel`, `dialogs`, `tests`) |
| `src/render/mod.rs` | 3 397 | 3 216 (tests out; the rest still to do, see below) |
| `src/junction.rs` | 2 792 | 2 260 (tests out) |
| `src/street_model.rs` | 2 200 | 1 930 (tests out) |

The big files were big because each held one type's every method. They already marked their
sections (`// ---- picking`, `---- roads`, `---- the grab (G)`…), and the split follows those
marks, so a method is found where its section said it was. Every split is a move only: a private
item that moved and is reached from the rest became `pub(super)`, nothing else changed.

### Clippy (`cargo clippy --release`): 526 warnings

* 307 `collapsible_if`: nested `if let` that edition 2024 could write as let chains. Left as
  they are: the code around writes them nested, and rewriting 300 places at once would collide
  with every branch in flight. New code may use let chains.
* 44 `type_complexity`, 17 `too_many_arguments`: the editor's helpers pass the document, the
  assets and the history separately. Worth a context struct when those helpers are next touched.
* The ones that can hide a mistake were looked at one by one:
  * `if_same_then_else` in the crossing editor's save label: both branches said "Save" - made
    one branch (`ui_crossing.rs`);
  * `option_map_unit_fn`, `unnecessary_unwrap` in the new history's merge: rewritten;
  * `neg_cmp_op_on_partial_ord` (14): `!(a < b)` on floats - each is meant to treat NaN as
    "not less", so they stay;
  * a misplaced doc comment (`chain_length`'s description sat on `aj_kept`) - put back.

### Panics a user can hit

267 `unwrap`/`expect` outside tests; most are on values just checked or built. The ones on user
input paths are in `ui_timetable.rs` (`trip_mut(..).unwrap()` after a rename in the same frame)
and `ui_geo.rs` (poisoned mutexes of the imagery workers). Neither was reproduced; they are listed
for the next pass rather than changed blind.

### `TODO`, `FIXME`, `unimplemented!`, `#[ignore]`

No `TODO`, `FIXME` or `unimplemented!` in `src/`. The 9 ignored tests are measurements and
diagnostics on real maps that need files outside the repository (an OMSI 2 installation, a map
named in an environment variable); they say so in their doc comments and are kept.

### Promised features and closed issues

All 65 issues of `openOMSI-org/openMapper` are closed. Rechecked against the current code on the
largest maps found (Berlin-Spandau, 329 tiles; Chistogorsk, 2 114 tiles): `openmapper --check` runs
through both without a panic (234 and 4 264 issues, the latter almost all objects of add-ons not
installed here), and both open, draw and save in the window (`OPENMAPPER_SAVE`). Issues closed recently (#150, #152, #153,
#155) are covered by their own regression tests. Nothing promised in `FEATURES.md` was found
broken in this pass; the areas not walked through by hand are listed under "left".

### The interface

* File > Earlier versions and File > History and branches both "go back": each menu item now
  says what it keeps, and Earlier versions links to the history.
* The history window's buttons that are greyed out (switch, merge, keep a version, restore, new
  branch, rename) now say why when the pointer is on them (save first, choose another branch,
  type a name).

## 3. Optimisation: measured

Measured on an Apple M4 with the release build, the map copied into a content folder of its own
(`OMSI_CONTENT`), `OPENMAPPER_PROFILE=orbit` turning the camera round so every frame sees
something new, `OPENMAPPER_SHOT` ending the run.

| | Berlin-Spandau (329 tiles, 128 MB) | Chistogorsk (2 114 tiles, 1.3 GB) |
|---|---:|---:|
| Tiles read | 218-304 ms | 1 299 ms |
| Map fully built after opening | 1.4 s | (tiles stream in) |
| Frame, CPU (sync + draw + submit) | ≈ 1.4 ms | ≈ 2.0 ms |
| Resident memory | 1.17 GB | 1.03 GB |
| Map check (`--check`) | 3.1 s | 6.4 s |
| History: first version, before | 8.0 s | 60.4 s |
| History: first version, after | **0.3 s** | **2.7 s** |
| History: the same files again | 0.03 s | 0.22 s |
| History kept on disk | 15 MB | 65 MB |

Reading and drawing were already fast (tiles are read on 8 threads, a frame costs a few ms). The
worst offender was new: the history's first version of a big map. Every kept file was flushed to
the disk on its own (`F_FULLFSYNC` on macOS) and compressed on one thread. Now the files are hashed
and compressed on every core and not flushed one by one; a kept file is checked against its hash
when it is read, so one a crash cut short is reported, never used. Measured with
`OPENMAPPER_BIG_MAP=<map> cargo test --release what_a_big_maps_first_version_costs -- --ignored --nocapture`.

## 4. Fixed

* History: a comparison with the map as saved and the version a save keeps could write the
  history's cache at the same moment; they now take turns.
* History: a big map's first version 20 times faster (above).
* History: a kept file left empty by a crash is written again; a damaged one is found out.

## Left for the next pass

* `src/render/mod.rs`: one `impl Renderer` of 2 150 lines with no sections marked yet; mark its
  parts (pipelines, tiles, objects, splines, overlays, thumbnails) first, then move them as above.
* `src/ui_crossing.rs`: the window's own part ("undo" section, 2 300 lines) holds the whole panel;
  split it by tab (paths, lights, saving) once its sections are marked.
* The editor's helpers that take nine or more arguments: a context struct of document, assets
  and history.
* The `unwrap`s on user paths in `ui_timetable.rs` and `ui_geo.rs`, each with a test that makes
  it happen first.
* Heuristic junction-arm guessing (`junction.rs`): no safe improvement was found that keeps every
  pinned junction the same; it needs a set of real junctions to measure against first.
