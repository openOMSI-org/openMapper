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

## The second pass

On `claude/deep-refactor-408b5c`, on top of the first. Every commit built and tested green
(`cargo build --release`, `cargo test --release`), the golden files of `src/golden.rs`
unchanged throughout.

### 1. Structure

| File | Before | After |
|---|---:|---:|
| `src/render/mod.rs` | 3 216 | 1 155 (+ `setup`, `models`, `sync`, `ground`, `draw`, `thumbs`) |
| `src/editor.rs` | 4 017 | 1 788 (+ `editor/editing.rs`, `editor/helpers.rs`) |
| `src/ui_crossing.rs` | 2 864 | 1 364 (+ `window`, `paths_panel`, `lights_panel`, `saving`) |
| `crates/mesh/src/edit.rs` | 3 816 | 2 079 (+ `edit/select.rs`, `edit/merge.rs`, `edit/tests.rs`) |

No source file outside tests is over 2 300 lines now (`junction.rs` 2 260, `editor/grab.rs`
2 137). As before, the splits are moves: a method that moved and is called from a sibling
became `pub(super)`, nothing else. Four doc comments that sat on the wrong function were put
back.

**One copy each** of what was written several times: the distance from a point to a segment
(five copies), the small icon button (three) and one-line check box (two), the JSON lists kept
beside a map (groups, saved views), the union-find root (two), the snapping buttons (three),
the openOMSI lane-link rule (the crossing editor had its own copy of `timetable/network.rs`'s).
Dead code out: the thumbnails' sky pipeline (built, never drawn), `v4`, `let _ =`
placeholders, a sum never used in `build_road`, the `hints_seen` setting (read nowhere since
0.1.0).

**The context struct** the first pass suggested was not made: the editor's methods already
reach the document, the assets and the history through `self`; what clippy counts as too many
arguments are geometry values (a road's pieces, heights, anchors, half width), which a struct
would only rename. Left as they are.

### 2. Panics

The `unwrap`s on user paths named in the first pass and the like of them are gone: the
timetable's trips (renamed, deleted or changed in the same frame), its window and the traffic
window when the map is closed under them, the imagery workers' locks (a worker that panicked
no longer takes the window with it), the history window's merge, the satellite picture's tiles.
A float sort in the OpenStreetMap import that panicked on a NaN (a broken way) now sorts it
last. The rest of the 290 outside tests were read through: they follow a check made just above
(a list known not to be empty, a tile just found). A panic on the window's thread still logs
and shows a dialog (`logging.rs`), and the worker threads are caught where they were.

### 3. Broken and unfinished

A read-only audit of `FEATURES.md` against the code (menu → action → handler → effect) found:

* With a map open, Settings and Controls could be reached only through the command search;
  `Ctrl+,` was shown in two menus and bound to nothing; three messages sent people to a
  "View > Controls" that did not exist. Now File > Settings…, Help > Controls, `Ctrl+,`
  (`Cmd::Settings`, a test that every key set has it).
* The command search's Controls opened Settings on whatever tab was last open.
* `F12` read `HOME` only: on Windows the picture went into `Pictures/openMapper` beside the
  program. It uses the home folder with `USERPROFILE` too.
* A tile picture whose pieces could not be written, and a script project whose loader
  (`main.lua`) could not be written, failed without a word; both say so now.
* The View menu had the satellite overlay on/off but not its opacity, which `FEATURES.md`
  promised there.
* "Keep for other maps…" in the right-click menu opened the groups window without the name
  field ready.
* The Russian help of Blender's keys described other keys than the ones bound.

Every `Action` is handled, every setting is read. The junction issues (#43, #142, #147, #150,
#152) have regression tests from 0.2.4–0.2.6; #41 (a plate's asphalt without its road
texture's winter pictures, .cfg and .surf) had none and has one now
(`a_plates_asphalt_brings_its_seasons_cfg_and_surf`). They were run against the OMSI 2
installation here (the ones that need it skip without one) and pass. A sweep test was added on top: a road
with one to four streets into its middle at square, skewed and crowded angles, and streets
meeting the road 4–7 m apart: each time one plate, every road an arm of it, room round every
corner for its footway (`junctions_of_three_to_six_roads_come_out_whole`). It found nothing
new.

### 4. Optimisation: measured

Same machine and method as above (Apple M4, release build, the maps cloned into a content
folder of their own).

| | Berlin-Spandau (329 tiles) | Chistogorsk (2 084 tiles read) |
|---|---:|---:|
| Tiles read | 275 ms | 1 220 ms |
| Map fully built after opening | 1.27 s | 0.58 s (its add-ons are not installed here: little to draw) |
| Frame while the camera turns, CPU: sync + draw + submit | 1.4 ms (whole frame 4.3 ms, 2.2 ms of it waiting for the GPU's image) | - |
| Resident memory (`/usr/bin/time -l`) | 1.15 GB | 0.90 GB |
| **Saving the whole map, before** | - | **110.9 s** |
| **Saving the whole map, after** | - | **7.6 s** (copy on the window's thread 0.16 s) |

The worst offender was saving: each file of a save was written to a staging folder, its old
version copied beside it, and both flushed with `sync_all`, which on macOS is `F_FULLFSYNC`,
a flush of the drive's whole cache at 10–20 ms each: two per file, 6 000 files. Now the files
are staged on up to 8 threads, each handed to the drive with a plain `fsync`, and the drive's
cache is flushed once before the first rename (`doc/transaction.rs`). Nothing is renamed
before every file is staged and flushed, as before, so a failure still rolls back and a crash
still leaves the old map or the new one. Autosaves go through the same code. Measured with
`OPENMAPPER_BIG_MAP=<map, copied first> cargo test --release what_a_big_maps_save_costs --
--ignored --nocapture`.

Reading and drawing were left as they were: a steady frame is 1.4 ms of CPU, and the history's
scan at opening (0.6 s / 2.6 s on a map seen for the first time) runs on its own thread.

### 5. Intuitiveness

* The command search finds every menu command and every keyboard command (the handles,
  editing the mesh, joining, grouping, looking straight down, run as if the key were pressed
  through `Action::RunCmd`); a test checks they are found, each once. Its entries are named as
  the menus name them ("Groups for other maps…", the Game logic tool in Russian).
* Each tool's panel starts with a line on what to click; the same line is the status bar's when
  nothing else is said and there is room (at 1 440 px the bar's switches leave too little).
* Empty lists say what to do: groups, lines, a trip's stops, signal routes, versions.
* Every icon-only button has a tooltip (the last three were in the trolleybus window).

## Left for the next pass

* Memory: 1.15 GB resident for Berlin-Spandau. Most of it is the heap (meshes and pictures kept
  on the CPU side after they are on the GPU is the first thing to look at); not measured
  further here.
* The status bar's hint fits only on wide windows: the switches take the room. Folding them
  sooner, or a second line, would let the hint be read.
* Clippy: 307 `collapsible_if` (left on purpose, as before), the rest unchanged.
* Heuristic junction-arm guessing (`junction.rs`): as before, it needs a set of real junctions
  to measure against first; the sweep test is a start.
* `vcs`: no thumbnails in the history; IDCode renumbering on merge fixes references inside
  tiles only (left out on purpose when the history was made).

