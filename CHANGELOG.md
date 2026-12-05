# Changelog

Releases are tagged `v<version>`; the downloads are on the
[Releases](https://github.com/turbo-devv/openMapper/releases) page, each with the notes of its
version from this file.

## 0.3.3 - 2026-12-05

### Fixed
- **openMapper stopped when the complex junction window opened** with an arm that traffic only leaves by (a one-way street out, or every lane set to "out"): it looked for the arrows of a lane coming in where there was none. Such an arm now simply has no arrows.
- **Ground showing through a bus bay's footway**: the footway laid along the bay's new kerb now aligns the ground to itself as the road it was taken from does.

## 0.3.2 - 2026-12-05

### Added
- **Custom shapes** (Objects tool > New custom shape), as the Custom Shapes tool of OMSI editors: **Create shape from edges** (one road's width, the space between two kerbs or edges, or an outline of splines) or **Draw shape**, clicking its vertices on the ground or a road as a lake's shore, with holes and relief vertices inside. Vertices, edges, faces or the whole mesh are picked and moved with handles or typed in. Without a texture it shows rainbow bands (the hue going round along U), so the mapping and its stretch show at a glance; a Blender-like UV grid is the other look, and the UV layout is exported to paint a texture over. The shape's textures lie numbered along the bottom of the view and are given to the picked faces; Faces UV mapping assigns, moves, scales (with a lock), turns, mirrors and fits them, with mapping presets saved by name; the texture's moisture, puddles, terrain mapping, surface, alpha mode, winter and snow pictures and PBR are set in the panel. **Fit To Mesh** lays the shape on what is under it while it is dragged: roads and splines with their height, grade and cant, objects, else the ground. Mesh resolution, Export to o3d; saved as an object OMSI 2 loads, and edited again from openMapper.
- **Import dialog with a live preview**: a model, picture or drawing brought in shows as it will come out, with its unit and scale, up axis and front, origin, meshes per piece / one / per material, normals, flipped or double-sided faces, UV set, vertex colours, transparency, textures copied or written as PNG or DXT DDS at power-of-two sizes, collision, folder and name; the options are remembered per kind of file, and large models load on threads of their own with progress. New formats: **.stl** (binary and ASCII), **.ply**, **pictures** (.png .jpg .bmp .tga .dds) as a sign, a decal or a standee sized in metres, and **.svg** drawings, flat or extruded, with their holes. OBJ textures are found in more places, and glTF strips, fans, mirrored nodes, double-sided materials and several UV sets come in right.
- **Presets and a toolbox** (Edit > Save as preset…, Edit > Toolbox…): the selected objects, roads with their links, rows of objects and start points are kept as a preset with a name, a category, tags and a picture, in `<content>/openMapper/presets`, and shared as one `.ompreset` file. The toolbox lists them by category with pictures, search, favourites and the recently used; a preset is clicked or dragged onto the map, its ghost following the cursor (R or Ctrl+wheel turn it), its roads' free ends caught by road ends nearby, each placing one undo step. What the install lacks is listed. The saved groups become presets of the category Groups.

### Changed
- **Spline editor rebuilt**: a road's cross-section is edited as one mesh, in 2D and 3D. Corners and faces are picked by click, box and Shift, moved, turned and scaled with handles or numbers, duplicated, mirrored, split, extended and deleted; corners where strips meet move as one, lanes and height profiles with them. Textures are added, swapped and given to faces from the strip at the bottom, their mapping (assign, fit, shift, mirror, U and V scale) and the texture's moisture, puddles, terrain mapping, surface and season pictures set in the panel. The `.sli` is kept whole: comments and unknown blocks stay, an untouched file is written back byte for byte. Every edit is undone with Ctrl+Z.
- **Complex junctions in an editor of their own**: a window with the junction from above and in 3D, like the spline editor. Arms are dragged to turn and lengthen them, corners pulled by their radius or as free curves, lanes moved and widened; turn lanes with arrows, bus lanes and cycle lanes, splitter islands, slip lanes behind an island, arms off the centre and at grades of their own, islands, zebra crossings and patches of another surface drawn anywhere, kerbs lowered at crossings, tram tracks through, and the ways from lane to lane taken away, added and bent. Who goes first: nobody, a main road with the side roads giving way, or traffic lights green in stages, written as OMSI 2 reads them. A junction is **saved under a name as one object** (Sceneryobjects\\openMapper\\Junctions) with its mesh, paths and lights: it shows in the objects' catalogue and is placed like any object, as many times as wanted, snapping onto road ends; saved again, every copy changes, and a copy's properties open it in the editor. Building a junction into the roads at one place stays as the second way. The old drawing board and its custom junctions are gone (junctions made with it still load).
- **Bus bay tool rebuilt** (Roads tool): the bay is shown where it would go, on the side of the road the cursor is on, and laid with a click. The kerb always moves out, never into the roadway; the road before and after keeps its type; the bay's asphalt repeats at the road's own scale; the footway bends out round it with its walkers' path, and the bus lane leaves and rejoins the outer lane. Stop length, depth and tapers are set in the panel; markings and a bus stop only when ticked. One undo removes the whole bay.
- **Trolleybus wire made plain, with previews**: the wire set (formerly the kit) names your own model for each part, now also a span wire across the road and a crossing piece beside the wire spline, mast, frog and section insulator, each picked from the catalogue (those named like the part first), from the map or from disk; the window says which parts are missing and what is then not shown. The previews draw the set's very models on a straight, a bend, a frog, a crossing and a junction, and in the pictures of the picker. Roads are clicked to lay the wire, the result shown before the click; supports stand closer on bends; a set changed later, or its wire spline swapped for a higher or lower one, lays the map's wire again in one undo step.
- **The right-click menu made for what was clicked**: an object, a road, several things, the ground and its tile, and the space beside the map each get their own entries, with icons, keys, hints and why an entry is greyed out. New among them: select the same type on the tile or the map, replace from a searched list, align and reset rotation or scale, put on the nearest road, hide or lock, straighten, join, retype a road, its heights and rows, a junction or a bus bay where the click was, copy a road's profile, line up several things, Save as preset…, level the ground round a point, turn the camera round it, copy coordinates, add a tile, a tile's properties, export and removal.
- **The plan of the map redrawn** (File > Export a plan of the map): drawn as the map is built, every road at its width with its pavements and verges, curves cut every degree, junctions, squares, paving, house footprints, trees, water, tracks, overhead wires, stops, street names and the lines in colour. A window with a live preview offers styles (detailed, clean schematic, transit map, blueprint, print-friendly, and one's own), each layer on or off with its colours, widths and text sizes, the background (none, a colour, or the tiles filled: only the map's or the whole rectangle, now optional), the area, paper, scale, legend, scale bar, north arrow and title. Saved as an SVG with a layer for each kind of thing, for Inkscape or Illustrator, or as a PNG.

### Fixed
- **Automatic junctions with slanted asphalt**: the plate's texture ran along whichever arm came last in its order, often the side road of a T, so it lay slanted across the main road. It now runs along the main road through the junction, chosen from the junction's shape, and its asphalt keeps each road type's own scale.
- **Roundabouts joined crookedly**: the ring is laid at the height its roads meet it, every road comes in along the ring's radius, square to it, rising or falling to its height, and entries too close to leave a piece of ring between them are moved apart instead of cutting the ring away.
- **A road crossing another exactly where two of its pieces join** now gets its junction.
- **Ground layers cut off at the bottom** (#165): with many ground textures the Paint tool's list ran past the bottom of the window and the last layers could not be reached. Past eight layers the list now scrolls in a box of its own, the layer chosen (or just added, moved or removed) is brought into view, and the whole Paint panel scrolls when the window is too short for it.

## 0.3.1 - 2026-12-04

### Changed
- **Branches made plain** (File > History and branches…): the window says which branch you are on, and picking another in "Switch branch" goes there at once. "+ New branch" asks for a name and the version to start from, and switches to it unless told not to. "Merge into …" lists the other branches with how many versions each has that yours does not. Renaming, deleting (asked once more) and sending a branch as a proposal are under "More", and the (i) beside the branch explains what branches are for. A version's "New branch from here" starts a branch at that version.
- **openMapper has a website**: [turbo-devv.github.io/openMapper](https://turbo-devv.github.io/openMapper/), with the downloads of the latest release, the documentation and this changelog. The project now lives at [turbo-devv/openMapper](https://github.com/turbo-devv/openMapper); the editor looks for updates there, and the About window and every link point there.

### Fixed
- **Saving on Windows failed with "Access is denied (os error 5)"** (#163): the copy kept to roll a save back was flushed to the drive through a read-only handle, which Windows refuses. It is now written and flushed through a handle of its own, so maps whose files are read-only save too.
- **Traffic lights whose script runs its own lamps** (#164): OMSI 2 reads a crossing's light number from a signal head's first text, and openMapper wrote that number over it. A head whose script names its first text for something else (Moskur's lights: `Green_time`, the seconds of their countdown) is no longer taken for a light of the crossing: its texts are kept as typed, nothing is linked or overwritten when it is placed, and the map check no longer says its light is not one of the crossing's. It can still be linked by hand with "Link to an object".

## 0.3.0 - 2026-12-03

### Added
- **History and branches: versions of the map, as git keeps them for code** (File > History and branches…): every save is kept as a version with the edits it brings as its message, and "Keep a version" keeps one by hand; each file is kept once in `<content>/openMapper/history/<map>`, never in the map. A version shows what it changed, as a list and marked on the map: objects and splines added, removed, moved or changed, tiles whose ground changed, the timetable, traffic and settings files; any two versions, or one and the map as saved, can be compared. Branches are made from any version, switched, renamed and deleted; an old version can be restored as a new one or opened as a branch. A branch merges into the current one from the version both came from, object by object and spline by spline (text files line by line), with conflicts and every incoming change decided one by one, and new objects numbered alike on both sides given new IDCodes. A branch's changes go to others as one `.ompatch` file that they open as a branch to look at and merge. "Who changed it?" names the versions that added the selected object or spline and changed it last.
- **Every command found in the search** (`Ctrl+K`): what was only in the menus (Reload from disk, Quit, Deselect, the satellite overlay, the names of stops, flattening the terrain, ground textures) and every keyboard command (the move, rotate and scale handles, editing the mesh, joining and grouping objects, looking straight down) is found by its name.
- **Each tool says what to click**: the tool's panel starts with a line on what the mouse does with it, also shown in the status bar when there is room; empty lists (groups, lines, a trip's stops, signal routes, the history's versions) say how to fill them.
- **The satellite overlay's opacity in the View menu**, as the features list had it.
- **Tiles exported as OBJ** (Tiles tool > Export objects and splines as OBJ…): a click chooses a tile, Shift+click adds more, and every object, road and row of objects on them is written into one OBJ for Blender (#157).
- **Vertex and edge snap land on a spline's profile**, not only on objects (#157).
- **Spline editor** (Tools > Spline editor, or from a spline selected on the map): a `.sli` road's cross-section edited in 2D (vertices, height profile, paths, the origin, with a grid and a ruler of the widths) and seen in 3D with its length, radius, grade, cant and seasons; textures assigned from a palette, UVs fitted, mirrored and scaled, profiles duplicated or mirrored, another `.sli` merged beside it. A spline of the OMSI 2 installation is saved into the content folder, never over the installation's (#159).
- **Terrain brush "To the surface"**: the ground under the brush is fitted to just below the objects and splines covering it, with an offset to set, sloped surfaces keeping their slope (#158).
- **Lean with the surface**: an object, a row along a road or an attached object is tilted to lie flush on the object or spline under it, its facing kept; the rotation fields now step by 0.01° (#161).
- **Plants chosen several at once** for the plant brush, **paths of a crossing snapped to their neighbours' ends in one go**, and **Hide trees** in the View menu and the command search (#159).

### Changed
- **Sculpting is drawn live**: the ground follows the brush at full frame rate on tiles with roads, and the road cuts are made again once the stroke pauses instead of on every frame (#160). Vertex and edge snap aim where the cursor points (#158).
- **A whole map saved in 8 s instead of 111**: every file of a save was flushed out of the drive's cache on its own, twice, and on macOS such a flush costs 10 to 20 ms; Chistogorsk's 2 084 tiles took almost two minutes. The files are now prepared on several threads and the drive's cache is flushed once, before any of them replaces an old file. Autosaves go the same way.
- **A big map's history starts in seconds**: the first version of Chistogorsk (2 114 tiles, 14 000 files) is kept in 2.7 s instead of a minute, Berlin-Spandau's in 0.3 s; the files are read on every core, and one a crash damaged is found out when it is read.
- **Each way back says what it keeps**: File > Earlier versions (the files the last 10 saves replaced) and File > History and branches (every version) explain themselves on hover, and a greyed-out button of the history says what it waits for.
- **The code split into smaller files** (`src/editor/`, `src/app/`, `src/ui/`, `src/ui_crossing/`), moved only, with tests that pin what a map, a road, a junction and the timetable are written as byte for byte; see `docs/REFACTOR.md`.

### Fixed
- **Turning the view keeps the tiles and aerial photos under the camera**: they follow where the camera stands, not the point it looks at, so turning no longer drops the tiles underneath or reloads every aerial photo (#157).
- **Settings and Controls with a map open**: File > Settings… and Help > Controls are in the menus again, and `Ctrl+,`, shown in the menus all along, opens Settings; the messages that sent people to a "View > Controls" that was not there say Help > Controls.
- **F12 on Windows** saves the picture into Pictures in the user's folder, not beside the program.
- **Failures that were silent are said**: a tile picture whose pieces could not be written, and a script project whose loader could not be written (the window said "Saved"), now say so.
- **No crash** from the timetable's trips, the imagery workers, the traffic and history windows when what they point at went in the same frame, nor from a broken OpenStreetMap way.
- The snapping buttons named V and L as their keys; they are on `Shift+V` and `Shift+L`. The Russian help of Blender's keys said what the keys are not.
- **History**: comparing a version with the map as saved while a save kept a version could fail to write the history's cache.

## 0.2.6 - 2026-12-01

### Added
- **Fork tool: one road splitting in two** (Roads tool > Fork Tool): a click on a road's free end splits it there, as a Y or with a slip road leaving it to the right or left (a motorway exit). Two branch roads are laid side by side, their edges meeting at a narrow gore so that nothing lies over anything else (no flickering roadways drawn on one another), and the gap is filled by a plate of its own with the road's asphalt, kerbs and markings. Its AI paths send each lane into the branch on its side, with the blinker on for the branch that turns off, and bring the branches' lanes back into the road; none leads from one branch into the other. The angle between the branches, their length and the fork's length can be set, and an exit's slip road can be of the road type chosen in the Roads tool. All of it is one undo step, and the plate stays a fork when it is made again. Draw on from the branches' ends with the Roads tool.
- **Objects along the road take turns side to side**: with "Both sides" on, "Take turns side to side" starts the row on the other side half a step on, one object on each side in turn, as street lamps often stand. The panel says how many objects a click will place, and the message after it counts the objects, not only the rows.
- **Switch off reloading the map by itself** (File menu): "Reload the map when its files change" stops openMapper reading the map in again every time another program writes its files; "Reload objects and textures when their files change" does the same for the catalogue and the models. Both are on by default and remembered; File > Reload from disk still reads the map in by hand, and switched back on, what changed meanwhile is read in (asked first where the map has changes not saved).
- **The map check brings back rows the game refused for their road's chain**: where a row along a road is not shown because the road counts its chain from too short a distance, "Fix" gives the road the distance its links say, and the row stands where it was meant to.

### Fixed
- **No junction cut off between two others** (#152): a street meeting the road a little further past a junction than the 0.2.5 fix reached left a sliver of road a few metres long between two plates. Junctions with less than 10 m of road between them are now made one. Such a plate, its streets coming in offset from one another, had its roadway folded over itself and over the footways at its corners; it is now laid once over, and its footways run along its long kerbs at their full width instead of narrowing and tilting where a road type lists the kerb and the footway in a different order on each side.
- **Every object placed along a road stands** (#155): on a road that another road was later drawn into the start of, the road kept counting its chain from 0 while its links said it lay further along, and the game (and the view) refused every row put on it, so whole stretches stood empty. Placing objects along the road now gives such roads the distance their links say first, and a road drawn into another's start carries its chain on into it.

## 0.2.5 - 2026-11-29

### Added
- **Path rules on many roads at once** (#151): with roads selected, "Rules on many paths" in their properties picks all their paths, those along or against the road, or paths by number (lanes, tracks, footpaths), and sets or removes a speed limit, traffic density, priority, trucks, cars or buses on every one of them in one undoable step. One path's rules can be copied and pasted onto the selection, and kept under a name to put on other roads later.

### Fixed
- **Ground painted in more than nine layers shows** (#153): the layers past the eighth painted one were left out of the view (the car park at Augustaplatz on Bad Hügelsdorf stood unpainted). Up to 64 layers are drawn.
- **A zebra crossing's path runs on to the footways** (#150): it ended on the kerb, linked to nothing, and the pedestrians who came onto it stood there holding up the traffic.
- **A street meeting the road just past a junction joins it** (#152): the piece of road left between the two was too short to keep, and both junctions were made into curves. The street now becomes an arm of that junction, whose middle moves halfway towards it; a street drawn on over the road there joins it the same way.
- **Junctions of five or six roads have whole footways** (#152): roads joined to a junction at sharp angles left corners rounded tighter than their footways were wide, and the paving folded over itself in steps. Each road is now cut back far enough for every corner.

## 0.2.4 - 2026-11-25

### Added
- **Turn an object about the axis pressed after R** (#143): X turns its pitch, Y its bank, Z (or no key) its heading as before; the same key again goes back to the heading. The object stays where it stands.
- **Link a whole selection to one object at once** (#144): with several objects selected, "Linked objects" sets the object they all take their state from (`[varparent]`), a row of signal heads on one crossing or the displays of one stop, in one step, and unlinks them at once too.

### Changed
- **The crossing editor opens on an object that has no path yet** (#146): it is where the first one is drawn.
- **A Tab pressed on an object by mistake leaves nothing behind** (#145): the copy of its own made to read its mesh is handed to the map object only at the first change, and goes again if there was none.

### Fixed
- **Streets that meet a road a few metres apart each get their own arm** (#142): a road drawn into a junction a little off its middle was bent round to the junction's centre. It now comes in straight where it is aimed, an arm of its own.
- **Junctions a chrono scenario puts in have lanes** (#147): the line editor and the AI lanes view read a tile without the chrono scenarios active today, which the view draws, so on maps that build their roads through chrono (Grande Porto 2022) no lanes showed there and a line's way could not be picked through them.
- Scripts run on mlua 0.12, and `url` is at 2.5.9 (RUSTSEC-2026-0592).

## 0.2.3 - 2026-11-23

### Added
- **The right footway can have a texture of its own** (#139): in the road maker, with "a different one on the right" ticked, a second selector gives the right footway its own picture (grass, gravel), the left one keeps the first, and both previews show them. Left as "like the left one" it runs on as before.
- **Left-hand roads** (#138): the road maker has a Traffic choice, keeps right or keeps left, which sets the way the lanes' paths run (a one-way road keeps its way); a new road type starts on the map's own side. On a left-hand map every new road whose lanes keep right and which is drawn as wide on one side as on the other is now laid mirrored, so its lanes run the left-hand way, and the roundabout ring with it: no path to flip by hand. A road drawn on from another of the same type goes on as that one is.

## 0.2.2 - 2026-11-22

### Changed
- **A road's length, radius or end heading can be changed with roads joined on after it** (#136): those pieces move and turn with the new end and keep their own length, radius and gradients, where the edit was refused before or the next piece was bent to keep its far end. R on one spline turns the chain after it with it, still joined, and mitres the joint with the piece before it as OMSI does.

### Fixed
- **Lines: picking a trip's paths by hand no longer loops back to the start of the line** (#135, #130): a path clicked past the end of the way was put in as a way round between the line's first paths wherever it led back to them round the block. It now goes where it adds the least driving; a way round must replace part of the way or mend a gap. A trip whose way is found only part of the way keeps that part, so picking by hand goes on from where it stops instead of from nothing. The list of the way's paths opens while picking and shows more of them.
- **Aerial imagery stays sharp on maps with more than 64 tiles of pictures** (#134): every tile went up at 512 pixels. The tile under the camera now goes up at 4096, the eight round it at 2048 and the sixteen round those at 1024.
- **An object marked Solid (collides) stops the bus** (#128): its `.sco` lacked `[fixed]`, without which OMSI 2 gives vehicles no collision.
- **Objects put on a road drawn on from another road's end show** (#131): the new road's chain distance started at 0, so the game and the editor dropped objects within the old road's length of its start.

## 0.2.1 - 2026-11-20

### Changed
- **Picking under the cursor is fast on city-sized maps**: on a map of 485 tiles, moving the mouse over the view took one to two seconds per pick, now a few milliseconds. While the view is still moving the cursor follows the ground, and what stands under it is looked for once the view settles, or at once when you click.
- **The whole interface is translated again in all 26 languages**: the trolleybus wire, the script editor and debugger, and the newer checks and hints showed in English.

### Fixed
- The light theme was called "traffic light" in every language but English and Russian (and the mesh editor's light setting too).
- Hungarian: a road's cant is *túlemelés*.
- Updated crates: rfd 0.18 (file dialogs), zip 9.5, ureq.

## 0.2.0 - 2026-11-18

### Added
- **The map's scripts as a project, with an editor and a debugger** (Map > Scripts): scripts that start in a chosen order when the map is played (each can be switched off; one that fails leaves the others running), modules they share (`require("modules.util")`) and data files, as an openOMSI folder plugin. A small IDE: tabs, Lua and Rust in colour, line numbers, indenting that follows the code, completion of the game's whole API with its help, find and replace, go to a line, mistakes found as one types. **Run and debug the scripts in the editor** (`F5`) with the game's `omsi` API: a clock at a chosen time and speed, the game's events sent by hand, breakpoints (`F9`), pause, step over / into / out (`F10`, `F11`, `Shift+F11`), the call stack, every frame's variables and a console that evaluates in the frame stopped at. Any object gets a script of its own (Lua or OMSI 2's `.osc`; an object of the installation becomes the map's own copy first); Lua scripts of scenery objects are listed and run against their objects on the map. **Build .oop** packs the scripts into one file to share (obfuscated, with the permissions they need, signed when a key is given), and a **Rust plugin** of the map is made, edited and built with `cargo`. A map's old one-file script becomes its first script. The ready-made "light switched by a script" and the ready-made scripts are gone: any object, any script, started from an empty one.
- **A light theme** beside the dark one, and one that follows the system (View > Theme, the settings, the welcome screen). Every panel, window, chart and editor reads in both; the map drawings of the crossing, complex junction, mark and UV editors stay dark so their lane colours mean the same.
- **Trolleybus overhead wire** (Map > Trolleybus wire…): laid over the kerb lane of selected roads, over the lanes of a junction, drawn by hand span by span, or read from the map's wire splines; sections, insulators and a switch at every frog (power, indicator, radio with route codes or fixed; starting straight, branched or at random), written as openOMSI's `trolley.txt`. What shows it on the map is the map maker's own content (made in Blender or anywhere), named in a **kit**: a `.cfg` for this map or for every map, written by hand or in its window, giving the wire spline, the mast, frog and section insulator objects, how far apart masts stand, how far from the wire and how they are turned. openMapper ships no wire or mast models and makes none: it lays the kit's files, and a changed kit puts its new files in place on what is laid. The map check covers the wire.
- **Next / previous road piece** (`.` / `,`, `Shift` adds to the selection), as in OMSI 2's editor.
- **Line up / Space evenly** for three or more selected objects.
- **The ruler measures areas**: `Shift`+click the corners of an outline for its area and perimeter.
- **Go to a tile** from Find in map (`tile 3 -2`).
- Windows keep their places and sizes from one start to the next (View > Put the windows back in their first places); panels keep their widths.
- **Material Symbols for every action**, the same icon wherever it shows: every menu entry, panel, window, button and command of the search has one, and no symbol is drawn as text any more (they showed as empty boxes).
- A command search box in the toolbar, with commands it lacked. Empty lists say what to do. Every key the interface shows is the one set in the controls.
- The MCP server: `shot` (the map in 3D without a window, with labels and imagery to compare), `raster`, the street model (`build_streets`, `auto_junctions`, `street_check`), authoring by hand (`road_type`, `plate`, `lay_spline`, `complex_junction`), the ground formed from what lies on it (`form_ground`, `track_beds`, `paint_area`, `ground_under`), the trolleybus wire, and the scripts project (`script`, which also runs the scripts).

### Changed
- **openMapper reads maps with openOMSI's newest readers** (5455 commits of the game later): `.x` models, textures, `[visible]` blocks, the terrain fitted round aligned splines, and more, as the game reads them.
- **Rows of objects along roads are placed by the game's own code**: an object on a tile border is drawn once and not lost, a row's last object stands at the chain's end, old tiles count rows along the chain; rows the game hides are named in the map check.
- Vertex and edge snapping are on `Shift+V` and `Shift+L` (`V` and `L` were already the move handles and the Lines window, so they never worked).
- The interface is faster on big maps: on a city of 4214 tiles a frame takes 7–11 ms instead of 10–60, the map's numbers and the overview are no longer worked out several times a second while the catalogue is read, and double-click selects a long road at once.

### Fixed
- **Undoing a road no longer rewrites every tile on the next save** (and deletes their light maps); a step keeps only the tiles it changed, so a big map no longer holds a copy of itself per step.
- **Blocks of `global.cfg` openMapper does not know are kept** where they were, instead of being lost on the first save.
- **Maps from OMSI 1**: linked splines go on from the one before (they all sat in a tile's corner), a map without start points takes its tiles' entry objects, rows keep their places after a save, and the AI lists' depots are no longer lost.
- Tunnel mouths no longer get a curtain of grass, a terrain cutter deep under the ground cuts nothing, and an aligned road in a trough gets ground fitted to it instead of a hole.
- The crossing editor: saving in place shows the new paths and lights at once; leaving the map asks about unsaved crossing edits; opening the crossing being edited again keeps the edits; opening another one starts afresh.
- Undo after a junction rebuild, a removed AI-path point, Put on a road and several MCP edits puts everything back, also on other tiles.
- Opening Solnechnogorsk and maps with splines far off their tiles no longer crashes or hangs the overview and the check.
- The street check puts a step between two joined roads right instead of swapping it.
- The Roads tool's panel no longer widens itself; the status bar's hint is never cut off.
- A sign hung on another whose pole is on the next tile is written after its parent, so OMSI 2 no longer drops it.
- In multiplayer, two editors no longer hand out the same IDCodes.
- The crossing editor fits a 1366×768 screen at 150 %, and turning a path's end after Connect the roads no longer undoes the link.
- The street check also checks roads joined start to start.
- A missing model no longer holds the street check, road ends, `raster` and `shot` for a minute each.
- Saving and forming the ground on maps with broken splines far off their tiles (Solnechnogorsk) no longer panics or loops; the MCP server exits after a crash instead of hanging on a dialog.
- An idle frame no longer walks every spline in view and looks for the water texture on disk; deleting a big selection and every MCP edit no longer look the whole map through.

## 0.1.25 - 2026-11-15

### Added
- **Pick a trip's paths by hand** (Lines and timetable > a trip > Pick the paths on the map): a click adds a path and the ones leading to it, a path beside the route takes the place of the branch it goes round, a path of the route is taken out; the way may run on before the first stop and after the last. A gap in a trip's way is shown in the trip, on the map and in the map check (#122, #71).
- **All trips** in one list, those no timetable uses too, to open, edit or delete; a tour's departure can take any trip of the map, and a trip's line can be changed (#71).
- **Time from stop to stop**: a trip's time profiles are edited one stop at a time, added, renamed and deleted, and each departure picks its own (#116).
- All five ways OMSI 2 serves a stop, named plainly: Always, Wait for departure time, Not served (checkpoint), On demand, Always + wait for departure time (#71).
- **Complete to** (`J`): a new piece of spline between two free ends of the selected splines, the two left as they are; pressed again, it closes the loop (#113).
- **Snap scenery objects** vertex to vertex (`V`) and edge to edge (`L`), also along a road (#123).
- **The open map follows changes made to it by other programs** (OMSI 2's editor among them), and File > Reload from disk reads it again; changes made to the OMSI 2 folder's map since openMapper's copy was saved can be brought over (#119).

### Changed
- The ends of kerbs, walls and fences are caught at the middle of their profile, where they are drawn (#55).
- The invisible AI-path splines are no longer drawn under openMapper's own lane lines (#66).
- The crossing editor shows the lanes and joints round even the largest junctions (#121).

### Fixed
- **Maps saved by openMapper open in original OMSI 2 again**: the files it makes have names OMSI 2 reads (a scaled object's copy was `name~s1.8_1.4_1.8.sco`; old ones are renamed when the map is opened), objects hung on others are written after them, and the editor camera stays on a tile the map has (#100, #73, #63).
- AI paths of road objects follow the object's height field, as its mesh does, and lanes link up to 3 m apart in height (#120).
- A trip's way drives the short pieces of a junction in place of jumping over them, so the game's GPS keeps to the line (#122).
- A road type named in Cyrillic keeps its painted markings (#104).
- The camera no longer moves by itself after Alt + Tab (#115).
- Picking an object made in openMapper no longer widens the panel and shifts the view (#51).
- Running out of graphics memory no longer closes the editor (#62).
- The installer says when it is the package for another processor, in place of Windows' "This app can't run on your PC" (#102).

## 0.1.24 - 2026-11-09

### Added
- **The MCP server drives the editor itself**: an agent works on a map with every tool a person has (the tools' settings, clicks, brush strokes, selection, the menu's commands, undo and redo), sees it in a picture from above (`render`), searches the catalogue, and does in one call what takes many clicks: roads, roundabouts, bus pockets, objects by the hundred, named stops, start points, AI paths, hills, ramps, lakes and rivers, paint, plants, whole bus lines with their way and timetable (`make_line`), the check's fixes, the map's script, new maps and exports. `batch` runs many calls at once as one undo step. `--mcp` no longer needs a map to start with.

### Fixed
- A merge of undo steps inside another one no longer takes in steps from before it.

## 0.1.23 - 2026-11-08

### Added
- **Tram and train lines**: a trip's way is found on the tracks when its stops stand by them, and a trip can be set to drive on the roads or on the tracks (Lines and timetable > a trip > Drives on). A trip found on the tracks stays there.
- **The crossing editor, reworked**: a path is shaped on the deck in short pieces, with its own angle at each end; paths are joined, split (`K`) and picked several at a time (Ctrl or Shift), and what they share is set for all of them at once. A new path starts from a nearby path's end, or the picked one is carried on to one, turning automatically, left or right. The paths can be edited on the map itself, in 3D, with the panel beside it; Connect the roads lines the crossing's ends up with the road lanes round it; the traffic light page is laid out as the game's own window. Save writes into the object's own file and keeps the file as it was as a `.bak` (or, as before, into a copy), and no longer reads the whole catalogue again.
- **R in the Blender key set** takes hold of the selection and turns it with the pointer: numbers type the angle, a click or Enter keeps the turn, Esc or a right click puts it back.
- **N** carries the selected spline on from its end, outside the roads tool.
- A typed radius and the middle grip can bend a road tighter than 6 m and past a half turn.
- The status bar's switches are remembered from one start to the next.

### Changed
- The lines between linked records are thin and dashed, also to and from a record laid along a road.
- The roads tool's start and snap marks are smaller.

### Fixed
- **The Crossing paths window** no longer lays its paths out in one row wider than the screen, with the drawing pushed off it (#108).
- The road maker lays the lanes, markings and middle strip of a road with more lanes one way than the other about their own centreline.
- Leaving mesh edit no longer makes the object vanish until its files are read again.
- A row on a spline after one taken away by a chrono `[delete]` names the right spline.

## 0.1.22 - 2026-11-04

### Added
- **Crossing paths**: edit a crossing object's paths, blocking, traffic lights and spline helpers (Tools > Crossing paths of the picked object…, its properties, or a right-click), on a drawing from above. The object is copied into openMapper's own folder and the map pointed at the copy; the original file is never touched.
- **Trains** in the AI paths tool: an invisible rail lane for the AI's trains, and rail paths in its catalogue.
- **Keep the ground under roads** in the terrain tool: turned off, the brush shapes the ground under and beside roads as freely as anywhere else.
- Attach to the spline takes every free object selected, in one undo step.

### Changed
- Ctrl+S writes the map on another thread, so the view keeps drawing. A test drive, an export, closing or quitting waits until the files are on disk, and an edit made during the write is kept for the next save.
- With a limited number of tiles loaded, the tiles round the camera load as it moves; a click on empty ground is no longer needed.
- Junctions of the same shape share one object, wherever they lie, whichever way they face and whichever road came first. A junction made from now on is that object turned into place, and its kerb texture starts afresh at each arm.
- A road's radius can be typed down to 0.01 m, to three decimals.
- Ctrl+D duplicates in every key set, also while a text field has the keyboard.

### Fixed
- **A single road can be turned**: C shows the turning handle, and it and R turn the road about its start.
- **Rail lanes are shown** among the AI's lanes, in their own colour.
- A new spline or object gets an IDCode above every one on the map, so it is no longer the same record as an existing road when a map's NextIDCode is behind.
- Lanes through an object road follow the slope stored in its paths, so they meet a sloping or banked spline at the height of its lane.

## 0.1.21 - 2026-11-02

### Added
- **Polygons**: click the corners of an area on the map (`Shift+P`), or fill the outline that the selected roads and splines make end to end (`P`: kerbs round an island, for instance). A flat sheet or a slab of a chosen thickness, in a plain colour or a texture, as an object you can edit as a mesh. The click mode stays on for the next polygon; it is also in the right-click menu, the command search and the panel of selected splines.
- **Along a spline** in the terrain tool brings the ground under a spline (and the pieces joined to it) to its height. A second click in the same place picks the next thing behind the first.
- **An eyedropper** on the road list, the object list and the asset grid reads the object or spline under the next click and jumps to that file; Attach to the spline waits for a click on the spline to stand on.
- Holding Ctrl while moving an object or road lays it onto a nearby path end of the same kind; F9 steps to the next path.

### Changed
- The ring that shows where a spline end would be laid on a surface is smaller and fainter, and drawn only in the roads tool.
- Updated the `zip` and `ureq` crates.

### Fixed
- With Surface snap on, a new spline follows an object face or road from start to end, not only at the two ends.

## 0.1.20 - 2026-11-01

### Added
- A spline end can be laid on a road edge or an object face (and turned), a footpath, fence or cable can be drawn onto a free end near the cursor without joining it into a road, and a signal head on a spline takes a crossing's light (set for every selected head at once).
- Trees, bushes and grass get a random turn and a random size when placed, as in OMSI 2's editor.

### Changed
- "Load 100 tiles at a time" is now "Load all tiles at once" (the tick is the other way round).

### Fixed
- **Bus stops standing on a spline can be picked for a trip** and show their stop settings.
- A menu scale other than 100% no longer moves the pointer away from what it selects.
- A spline drawn in front of a building can be selected (the one the ray meets first), and a spline is picked by the surface it is drawn as.
- The roads tool keeps to nearby splines, and editor-only streets are batched per tile.

## 0.1.19 - 2026-10-30

### Added
- **A Settings window** (File > Settings…, or the command search): General (language, interface size, camera style, OMSI 2's controls, how many tiles are loaded at once), Graphics, Camera, Keys and Mouse in tabs.
- **Camera speeds and sensitivities**: flying speed, keyboard speed over the map, what Shift multiplies it by, the speed of turning with Q / E, looking round, orbiting, panning, the wheel's step, the up-and-down and wheel inversions, and whether flying builds up speed. They are kept, and one button puts them back.
- **The graphics API can be chosen** (Settings > Graphics, or View > Graphics API): Auto, DirectX 12, Vulkan, Metal or OpenGL, as far as the system has them. A choice that cannot start falls back to Auto; `OPENMAPPER_BACKEND=dx12` sets it for one run. Takes effect after a restart.
- The key list in Settings can be searched by command or by key.
- A spline can be started from the end of a kerb, a wall or a footpath (the ends of splines that no road joins were never offered).

### Fixed
- The complex junction editor draws a junction's plate as the map does: the roadway in its asphalt, the kerbs and footways with their own textures, and no bristling fans at the corners.
- Settings open from the start page too, before a map is chosen.
- **"Buses only" on a path now keeps the cars off it**: it also writes `no_cars` for that path (`bus` alone only opens a path to buses), as OMSI 2's editor does.
- **Invisible streets and AI paths are seen with the editor's switch** (what the game does not show), and the join of two free ends of an AI path.
- The Discord links in the README and the issue template point to the right server.
- Clicking an object made of many materials (a merged lamp, for instance) no longer widens the properties panel with the long texture names, which slid the map view away under the click.

## 0.1.18 - 2026-10-29

URGENT UPDATE: IMPORTANT FIXES

### Added
- **Blender's keys** (View > Preset Key Shortcut (from other applications), or View > Controls): a third set of keys beside openMapper's own and OMSI 2's editor: G moves the selection, Shift+S scales it, X deletes, Tab edits the mesh (its keys were Blender's already), Shift+A adds an object, Shift+D duplicates, F3 searches for a command, Numpad 7 looks straight down. W A S D and Q E move the camera there as they do everywhere else, so Blender's scale is on Shift+S and its select all is left to the menu. Any key can be changed in View > Controls, and a key of your own is kept when the set changes.
- **OMSI 2's editor as one switch, mouse and keys**: View > Preset Key Shortcut (from other applications) > "OMSI 2's editor: mouse and keys" now brings the keys of OMSI 2's own map editor with the mouse: G moves the selection, R turns it, N puts a new object at the cursor and goes into move mode for it, Enter confirms what is being drawn (the road is built on Ctrl+Enter), Del deletes, and the tile grid moves to Shift+G. Every key stays changeable in View > Controls, where the three sets are chosen and one's own keys are kept across them.
- **A press drags only in openMapper's own keys**: in OMSI 2's and Blender's key sets a press on something and a drag of it now only picks it; the move there is G, as it is in those editors (a click no longer carries a whole selection off by accident). The Move / Rotate / Scale arrows, a road's grips and a mesh's vertices are dragged as before, and openMapper's own keys keep dragging the selection as they always did.
- **Blender's grab, in OMSI 2's and Blender's key sets**: G takes hold of the selection at once and it follows the pointer (no handles to find first), X, Y or Z locks the move to that axis (the same key again lets it go free), numbers typed say how far it goes (`.` and `-` as well), a click or Enter lets it go and a right click or Esc puts everything back where it was, with one undo step either way. The bottom bar says the axis and how far it has gone.
- **Faster on big maps, especially while a great many things are selected**: reading the selection no longer costs more the more is in it; a grab reads the links of what it carries once, when it takes hold, instead of walking the whole map for every piece on every frame; every piece is looked up in its tile from a place read once, instead of the tile being walked for each of them; what a grab carries is moved out and back rather than copied every frame; the selected things are put in a fixed order by numbers rather than by a name made for each of them; the AI paths of a selection of thousands are no longer looked up in the assets on every frame (the tint says what is picked), and the handles' size is read for one thing alone, which is the only time it is drawn; and the entry points of the map (`[entry]`) are found from an index instead of the whole map being walked for each of them. A whole 485-tile map with all 117,553 of its things selected and held by G (the worst case there is) now follows the pointer in about 55 ms a frame, where it stood at 43 seconds a frame and the window stopped answering. The log now says "a frame took 0.5 s", and which part of a grab was slow when something does take long; `cargo test --release --bin openmapper what_a_big_selection_costs -- --ignored --nocapture` measures it on a real map.
- **Moving things no longer draws the whole map again**: while things are held, the overview map in the corner is left as it was and made again once they are let go (each frame of a move of something in a 485-tile map drew all of its roads into a picture of its own, 25 ms of a frame); the "Parallel copy" and overhead-wire section of the properties no longer looks up every one of the selected splines in the catalogue on every frame (one look-up, of the road being copied, instead of thousands); the Move / Rotate / Scale handles read their middle from a sample of a selection of thousands rather than from each of them; and the handles no longer ask what is selected twice a frame. A thing, or a few, held by G now draws that whole map in about 12 ms a frame (80 a second), where it took 36 ms.

### Changed
- **A spline, not only a road**: what follows a spline is now attached and let go in the word a map file uses, since a road is only one kind of spline: "Attach to the spline" and "Detach from the spline" (繁中 依附到 Spline／從 Spline 分離, 簡中 依附到样条线／从样条线分离), where the buttons said "the road". Nothing about what they do has changed.

## 0.1.17 - 2026-10-29

URGENT UPDATE: IMPORTANT FIXES

## 0.1.16 - 2026-10-28

### Changed
- **A map's own aerial photos at their own size**: the size a photo is put up at on the graphics card comes from how many are held at once (the window round the camera), not from how many the map has, so a map with hundreds of photos shows the ones near the camera at 1024 or 2048 instead of 512 a side.
- **Faster on big maps**: the overview map's roads are drawn once into a picture instead of being laid out again in every frame, the scene's materials are no longer collected anew in every frame, and which picture a tile shows is looked up on the disk once a second rather than every frame (a map of 66,000 splines went from about 10 to 45 frames a second).

### Fixed
- **Start-up on old GL drivers** ([#48](https://github.com/turbo-devv/openMapper/issues/48)): a driver without surface view formats (such as a GeForce GTX 550 Ti on driver 391.35) no longer ends start-up with "Downlevel flags SURFACE_VIEW_FORMATS are required"; the frame is made sRGB itself and the interface draws into it.

## 0.1.15 - 2026-10-27

### Added
- **A crossing's signal heads show their light**: the lenses of a signal head are kept (dark) as an object loads, and a crossing's program lights them red, red and yellow, green, yellow as OMSI does; a head that cannot be linked to a crossing shows red.
- **A clock in the view**: View > Time of day offers "let time run" at 1x, 5x and 60x, which speeds up the sun and the signal programs together; the bottom bar shows the hour, and a click on it starts or stops the clock.
- **A map's own aerial photos**: Satellite and terrain has an "OMSI's aerial photos" section that finds the photos OMSI's editor keeps beside the map (`maps/aerials/<map>/tile_X_Y.map.aerial.jpg`), copies them into the map's imagery and records them in `geo.json`; the copying runs in the background, and only the photos of the tiles near the camera can be held on the graphics card.

### Changed
- **Traditional Chinese** uses the terminology of OMSI's own maps and one word for a thing (圖塊, 貼圖, 車廠, 修正).
- Dependencies: Tokio 1.53.3 (patched), zip 9.0.5, sha2 0.11, pollster 1.0.

### Fixed
- **Start-up on old graphics drivers**: when an adapter is found but its device cannot be opened, the next graphics backend (then GL, then the software one) is tried instead of ending start-up.

## 0.1.14 - 2026-10-27

### Changed
- **Auto-Junction in the complex junction editor works as in the Roads tool**: draw the roads as they are, and where they cross, one ends on another's middle, or three or more end at one place, they are cut back by the room the junction needs and a plate is laid with rounded kerbs, footways and lanes through it ("Plate with kerbs and footways", on by default; turns, rounded corners and straight-on pieces are off by default). It is drawn in the editor, saved into custom junctions and objects, and put on the map with the drawing.
- **Bus pocket**: the bay is the road's own type widened along the kerb its traffic keeps to (left on a left-hand road), the other side stays exactly where it was, so a bay no longer pushes the kerb inward on one side; nothing has to be picked. It works on a closed ring road, which before reported a bay as laid while none was; a bay that could not be finished is now rolled back whole.
- **Complex junction editor**: the plate's lanes and kerbs follow the road type's own sides whichever way a road was drawn (before, a road drawn away from the junction had its left/right and lane directions mirrored), and the Lanes view shows the lanes as they will be, the roads cut back and the turns through the plate.

## 0.1.13 - 2026-10-26

### Added
- **Auto-Junction builds the junction** in the complex junction editor: from the arms it lays turns (of each arm's road type) between neighbouring arms, rounded corners of a set radius where the roads' middle lines meet, and a piece straight on between arms that face each other. Each is a switch under Auto-Junction; the built pieces are listed in Layers as "auto", are kept in step with the drawing, never touch pieces drawn by hand, and are put on the map and saved like the others.
- **Bus pocket settings**: the bay's own width (a road type made in the road maker is written again with that pocket lane), the taper into and out of the bay set separately (or kept alike), as a ratio or as a length in metres, and a bay always gets a taper at both ends: near a road's end or a junction it slides along the road to where there is room, and where there is none nothing is changed (no step in the road).
- **Complex junction editor, rebuilt**: Auto-Align (a piece goes on in line with the piece it starts from, tangent arcs in two clicks, lines in steps of 15°), Auto-Adapt (a road of another width keeps the edge on the side it bends to, with a taper), Auto-Junction (arms are found from the roads' free ends), a Curve tool for complex turns (a smooth path through any number of points), a Preview of the junction with the roads running out of its arms and the AI's lanes, zoom (wheel, pinch, buttons, F to fit), undo and redo, drag handles at a piece's ends, numbers for the picked piece, mirror, turn, reverse and copy.

- **Controls as in OMSI 2's editor** ([#44](https://github.com/turbo-devv/openMapper/issues/44)): a new submenu in the View menu next to Camera, then called "Advanced users", off by default. With it on, the middle button turns the view, the right button held and moved up and down zooms, a right click on the ground goes there (Shift + right click opens the menu), the arrows move the camera and the wheel zooms. The scheme is put together from what players report of the original editor, so tell us what differs.

### Changed
- **Junction plates keep the road's texture format** ([#41](https://github.com/turbo-devv/openMapper/issues/41)): the asphalt made for a plate is written in the format of the road's own texture (bmp, dds, tga, jpg) as `<name>_junction.<ext>`, with its seasonal pictures made the same way and its .cfg and .surf files copied alongside.
- **Equal junctions share one object** ([#43](https://github.com/turbo-devv/openMapper/issues/43)): plates that come out the same (shape, lanes, textures) are one object file and one model, named by their contents, instead of a copy for every junction.

### Fixed
- **Start-up hangs leave a trace** ([#40](https://github.com/turbo-devv/openMapper/issues/40)): the program logs the stage it is at, writes to the log when the window does not answer for ten seconds (`logs/openmapper.log` in openOMSI's data folder), and lists the installation's maps on a thread of its own.

## 0.1.12 - 2026-10-26

### Fixed
- **A junction's roadway is as high as the roads' surface** ([#39](https://github.com/turbo-devv/openMapper/issues/39)): road types drawn above the line they are laid along (the road maker's own sit 10 cm over it) got a junction whose asphalt lay that much under the roads and the kerbs; the plate's roadway now takes the height of the roads' surface.
- **No crash on exit on Wayland** ([#37](https://github.com/turbo-devv/openMapper/issues/37)): the program ends right after saving instead of tearing its threads down in order, which crashed in libwayland-client on some Linux systems.

## 0.1.11 - 2026-10-26

### Added
- **Top view and side view in the road maker**: the road type being made is drawn from above (footways, kerbs, lanes with their lines and arrows, the middle strip, the pocket, a scale) as well as in section; two tabs under the settings switch between them.
- **Bus Pocket Tool** (Roads tool, a box with the others): tick it, pick the road type of the pocket, set how long the bay is at full width, and press on a road: that stretch of the road takes the pocket's type, the roads at both ends taper to its width with plates (lanes joined for the AI), one undo step. It stays on, pocket after pocket, until unticked. The road maker has a new Bus pocket lane (right of the roadway, before the footway; ready-made "Street with a bus pocket") for the road type a pocket is laid with.
- **Complex junction editor** (Tools > Complex junction editor…, also in the Roads tool's panel): a top-view editor where a junction is drawn out of small splines of any type in the catalogue (asphalt, road markings, footways, kerbs) with the line and arc tools, snapping to the grid and to each other's ends, moved, lifted over the asphalt and put in order. "Put on the map" lays them as ordinary, separate splines at the middle of the view (turned by a number of degrees); nothing about them is automatic.
- **Custom junctions**: the same drawing with its arms marked (where a road comes in, which way it faces, of which type) is saved as a junction piece of the content folder: a scenery object with the drawing's mesh, helpers at the arms and lanes for the AI along every lane of its pieces; it shows in the catalogue under Junctions. With "Use in automatic junctions" on, the Roads tool's automatic junctions put it where roads meet as its arms do (the same number of roads, facing about the same ways, of about the same type): the roads are cut back to its arms and bent onto them, and the plate openMapper would make is left out. "Use my custom junctions where they fit" in the Roads tool turns that off.

## 0.1.9 - 2026-10-26

### Fixed
- **Test drive no longer starts two sessions**: openMapper keeps track of the openOMSI it started; a second click or key press while it runs starts nothing.
- **Fewer freezes with no apparent cause**: the autosave copies only the changed tiles on the main thread and makes their files on another; the ground textures are looked for on a thread of its own (a big installation's folders held the window at the start and after every change of content files); the catalogue of switches is made once per library, not on every frame when a library has none; sorting the catalogue no longer allocates in every comparison; what a running openOMSI writes into the content folder no longer makes the catalogue and models start over.

### Changed
- **The bottom bar scales with the window**: when it is too narrow for all the switches (Auto-Terrain, Auto-Junction, Auto-Adapt, Auto-Align...) the last ones go into a "···" menu instead of vanishing one after another; the cursor position, the counts and the graphics card's name give way first.
- **Test drive asks what to drive** (the button, F5): where to start (where the camera looks, a start point, a bus stop, or just this view), the vehicle or none, the time of day, the weather, the traffic and the passengers. While a session runs the button reads "Close test drive" and ends it.

### Added
- **Export from the right-click menu**: right-click any object or road, then Export... writes it as O3D, OBJ, FBX, GLB or X (as text, or in binary form), through the system's file dialog.
- Simple bridge over from openMapper to other apps (MCP)

## 0.1.8 - 2026-10-25

### Fixed
- **A cable, a fence or a footpath no longer joins a junction** ([#24](https://github.com/turbo-devv/openMapper/issues/24)): drawn near a junction plate or a road end, splines nothing drives on took them for roads and became arms of the junction or snapped to its places. Only roads join now, and holding Ctrl while drawing joins nothing, not even a road (no arm, no junction made where it crosses another road).

### Changed
- **How many tiles are loaded at once is a choice** ([#29](https://github.com/turbo-devv/openMapper/issues/29)): View > Tiles loaded at once: 9, 25, 49, 100 (as before) or 225 tiles round the camera, the others hidden until a click on the empty zone, for big or very detailed maps that were too heavy.

### Added
- **Roads of different width are joined by a taper** ([#30](https://github.com/turbo-devv/openMapper/issues/30)): where a road is drawn on from the end of one of another width (a 4-lane into a 6-lane), or two such roads meet at a node, a plate that narrows or widens at 1:10 is laid between them, with its lanes joined, as for a junction of two roads. Roads of one width are joined as before. Auto-Adapt in the bottom bar (on by default) turns it off.
- **Compulsory stops, request stops and termini**: a bus stop has a kind (Game logic > Bus stops while placing, and in the stop's properties). A compulsory stop always has people waiting and every bus stops; a request stop only serves a bus when somebody gets on or off; a terminus has everybody get off. Each trip says how its buses serve every stop (Lines > a trip > How the stops are served: always, when wanted, drive through, when early: OMSI 2's own `[profile_otherstopping]`), by default from the stop's kind.
- **How many people wait, get off and where**: a stop's properties hold the most and the fewest people waiting, how many get off (the weight among the stops ahead), the length of the stop and the side of its platform, as OMSI 2 and openOMSI read them from the stop's texts.
- **Split a pair of stops, and no stop names twice**: the two stops across a road keep one name (renaming one renames the other) until "Split" gives one a name of its own; stops put down by hand get a name no other stop far from them has; a stop whose name another far stop has says so with a button to make it different; the map check lists stops sharing a name with one click to fix.
- **A junction piece on a road's end**: select a road with a free end and choose a junction piece (the ones made for its road type first): it is turned and put so its place for that road meets the end. Road types can name the junction piece they are joined with by preference (Road types and junctions).
- **A better road maker**: ready-made roads to start from (quiet street, main road, avenue with a green strip, one-way street, country road, service road), a middle strip with a texture of its own that can stand as high as the footways with a kerb along it, a footway of one width on the left and another on the right (or none on one side).
- **Scripts** (Map > Scripts): the map's own Lua script for openOMSI (written into the content folder's `plugins`, run on this map only, checked as you type, with ready-made scripts to start from) and the object scripts (`.osc`) of OMSI 2 and openOMSI, checked by openOMSI's own compiler; a light switched by a script (during certain hours, blinking, in certain months) can be made in one click. The map's Lua script goes into the map's shared zip; importing it does not install it (it is code).
- **Which vehicles drive a line** (Lines > a line > Vehicles): OMSI 2's `car_use/*.ocu` files: for a span of dates the vehicle types its tours are given (only these, or mostly these with a share), and a fleet number for a single tour.

## 0.1.7 - 2026-10-25

### Fixed
- **Signs and gantries take the picture the map names** ([#28](https://github.com/turbo-devv/openMapper/pull/28)): an object whose material is declared `[matl_freetex]` ships no picture on purpose, the map's label for the object names one; openMapper ignored the tag and drew a blank board. Now the Hong Kong gantries, light boxes and bus huts show their pictures, each placement its own, and the map check no longer calls such a slot's missing picture missing.
- **A sign panel or road marking is no longer eaten by the road it stands on** ([#26](https://github.com/turbo-devv/openMapper/pull/26)): a picture with no transparency at all is drawn solid, so it keeps its whole face instead of being cut in bands. A sign whose picture the content does not ship stays bare, as in the game, instead of taking a same-named picture from another folder.
- **Fences and guard rails no longer flicker** ([#27](https://github.com/turbo-devv/openMapper/pull/27)): splines are drawn from the side their faces face, as OMSI draws them, so the two faces a couple of centimetres apart stop fighting in the depth buffer (`OPENMAPPER_NO_CULL=1` draws both sides again, for a comparison).
- **Junction plates came out a dull dark grey** beside the roads they join: they were laid with the installation's dark junction asphalt. They are made of the asphalt of the roads that meet there again (the widest road's, cut so no patch comes along in rows), the installation's only where those roads have none. Use Map > Make the junctions again for junctions made before.

## 0.1.6 - 2026-10-25

### Added
- **The interface speaks all twenty-eight languages of openOMSI** (View > Language, and the command palette): English, German, French, Russian, Ukrainian, Belarusian, Kazakh, Polish, Czech, Hungarian, Spanish, Catalan, Brazilian and European Portuguese, Italian, Dutch, Swedish, Turkish, Japanese, Traditional and Simplified Chinese, Korean, Thai, Vietnamese, Indonesian, Malay, Filipino and Hindi, every text translated. The system's language is taken when none is chosen (also on Windows and for `pt-BR`, `zh-Hant`...). Chinese, Japanese, Korean, Thai and Hindi are drawn with the system's own font (a system without one keeps those languages' texts in English instead of squares). Translators work in `locales/<code>.tsv` and need no Rust; CI checks that no text lacks a translation (see CONTRIBUTING.md).

### Changed
- **Quicker names over stops and start points**: looking up an object in the catalogue no longer allocates, and the map picture's file is checked once a second instead of every frame.

### Fixed
- **Objects were drawn from both sides** ([#20](https://github.com/turbo-devv/openMapper/issues/20)): text on OMSI's helpers and signs (stop signs, numbers) showed through mirrored, and windows modelled once per side showed twice. The back of a face shows nothing now, as in the game.
- **A long object name or path broke the properties panel** ([#21](https://github.com/turbo-devv/openMapper/issues/21)): a name without spaces made the panel wider than its range, its rows were cut off and the view shifted on a click. Long names and paths wrap anywhere, long names on buttons are shortened.
- **Junction plates are written with both sides** ([#23](https://github.com/turbo-devv/openMapper/issues/23)): a game that culls back faces by another rule than the one tested no longer leaves a gap where the plate should be. Use Edit > Make the junctions again for junctions made before.

## 0.1.5 - 2026-10-24

### Changed
- **A selected object glows orange** (soft, translucent, over the whole object) instead of wearing a ball or an outline; a selected road glows the same way and no longer has lines along its sides.
- **The move, rotate and scale handles follow the size of the selected object**: a small object gets short handles, a big mesh long ones, never shorter than a few dozen points on the screen.
- **README.md names the files of the latest release**: the release workflow updates the download table by itself.

### Fixed
- **Selecting a big junction mesh drew a huge cone and cloud**: the lines and dots to the objects hanging on it are thin now and as big as those objects.

### Added
- **A Windows installer and a macOS disk image**, as openOMSI has: `openMapper-<version>-windows-<arch>-setup.exe` installs for the user alone (no administrator rights, Start menu entry, desktop shortcut, listed under Settings > Apps, removed cleanly: maps and settings are never touched) and `openMapper-<version>-macos-<arch>.dmg` opens to a window with the app and an Applications folder to drag it onto. Both are in openMapper's own look. The zips stay.

## 0.1.4 - 2026-10-24

### Added
- **Multiplayer** (File > Multiplayer…): several people edit one map at once. One hosts the map open in their openMapper; the others join on the same network or from anywhere through a free Cloudflare quick tunnel (openOMSI's own). Tiles, the global settings and groups are shared as they are made; an edit made on a tile somebody else changed first is put back and its author told. Undo leaves the others' edits alone, and each editor hands out IDCodes of its own. The others' cursors, names and selections are drawn in the view in their colours. The timetable, the traffic and the descriptions stay the host's for now, and the host saves the map.

- **Load 100 tiles at a time** (View > Load 100 tiles at a time, off by default; asked once when a map is first opened): as in OMSI 2's own editor, only the 100 tiles nearest the camera are kept on the graphics card and drawn; the rest are hidden. A click on the empty zone loads the 100 tiles round that place and hides the earlier ones, so very big maps stay light.
- **Styled Markdown** in the release notes of the update window: headings, bold, italics, `code`, code blocks, lists, quotes, rules and links.

### Changed
- A window nobody touches redraws about 20 times a second instead of every frame.
- New editor installations start with Medium graphics ([#15](https://github.com/turbo-devv/openMapper/issues/15)).
- Both ZIP dependencies and TLS updated; ZIP 9 compatibility fixed ([#14](https://github.com/turbo-devv/openMapper/pull/14)).

### Fixed
- **The editor starts on native Wayland**: an 8-bit window format is picked first ([#19](https://github.com/turbo-devv/openMapper/pull/19)).
- **A save that cannot finish rolls the map files back** instead of leaving them half written ([#13](https://github.com/turbo-devv/openMapper/pull/13)).
- **The Map editor camera** looks and flies like a 3D editor's: the right button held looks round (the cursor held and hidden), W A S D fly with Q down and E up, the wheel sets the speed meanwhile and otherwise zooms to the cursor, the middle button pans.
- **Unity-style camera was jerky** with the right button: the cursor is held and hidden while it looks round, the turn comes from the mouse's own motion applied once per frame (no more jumps at the screen's edge), and lifting the eye over the ground is shown at once instead of easing while the view turns.
- **A road can leave a junction** ([#18](https://github.com/turbo-devv/openMapper/issues/18)): clicking on a junction's plate (anywhere on it, its corners and the open side too) starts a new road from its middle, as another arm of it. The road ends at the plate's edge and a loose road end at it no longer takes the click.
- **Out of graphics memory** ([#16](https://github.com/turbo-devv/openMapper/issues/16)): a tile of plain ground now costs the graphics card only its terrain (the paint masks and the ground cut are made only for tiles that have paint or roads, and one shared blank is used otherwise), so a map of thousands of tiles fits. If the graphics memory still runs out, the editor lets go of what it can build again and goes on instead of closing; blocks are no longer set aside beyond what is used.

## 0.1.3 - 2026-10-24

### Changed
- **Selection no longer covers what is selected** ([#11](https://github.com/turbo-devv/openMapper/issues/11)): a selected road or object is not painted orange any more. A road shows a thin outline along its two edges, an object a small ball; the road, kerb or object stays visible under it.
- **Grips are balls sized by the road**: the points that reshape a selected spline are small shaded balls, as big as the spline is wide (a kerb's small, a street's larger) and never smaller than a few pixels however far the camera is. They are picked by the ray through the ball, with room beyond its edge, so a click near the edge works.
- The licence is GNU AGPL v3 only (`AGPL-3.0-only`), as openOMSI's; the earlier MIT notice stays for the versions distributed under it.
- Dependencies updated: `rfd` 0.17, `base64` 0.23, `tiny-skia` 0.12, `serde_json`, and the GitHub Actions of the release setup.

### Fixed
- The version badge in the README showed a fixed number; it now follows the latest release by itself.

## 0.1.2 - 2026-10-23

### Added
- **Hot reload**: new, changed and removed objects, splines and textures in the content folder (and, a little slower, in the OMSI 2 folder) show up in the catalogue and on the map by themselves, a moment after the files stop changing. Nothing to press; what openMapper writes itself does not trigger it.
- **Test drive in the original OMSI 2** (Map > Test drive in OMSI 2): the saved map and the objects, roads and textures made for it are copied into the OMSI 2 folder (asked once) and OMSI 2 is started (Windows).
- **Pictures and patterns**: Objects > Shapes and lamps > Picture / pattern: a picture or texture becomes a panel object (on the ground like a decal, or standing like a sign) that is placed, moved, turned and scaled like any object; repeats make a pattern; transparency is taken from the picture.
- **Light sources** (a lamp that glows and lights the ground round it, at night or always) and **sound sources** (a .wav that plays where the marker stands, with a reach and a volume; the marker shows in the editor only).
- **A log file**: `~/.openomsi/logs/openmapper.log` (the last run's as `openmapper.previous.log`), with the version and the graphics adapter, every warning, and the message, place and backtrace of a crash. A crash of the program shows where the log is.

### Fixed
- **Maps made or saved in openMapper did not open in OMSI 2's own editor**: global.cfg lacked the sixth line of `[backgroundimage]` OMSI 2 reads (it took the next keyword for it), and tiles lacked the empty line after `[terrain]` and `[water]`, the line for the mirror flag of a spline and the `Object Nr.` lines OMSI 2's editor writes. Tiles and global.cfg of the stock maps are now written back the way OMSI 2 wrote them, and the ground painting masks have the header of OMSI 2's own.
- Satellite imagery and terrain: a download that fails (dropped connection, a busy server) is tried again twice, then the tile again; a tile that fails no longer ends the job at three in a row by chance; an error inside the job ends it with a message instead of leaving the window waiting; the picture of a tile is built in place instead of held twice in memory (the usual end of long runs); locks poisoned by a crash elsewhere no longer cascade.
- Start on older graphics drivers (Windows 10): the editor tries every graphics backend, then OpenGL alone, then the software adapter, before giving up, and uses the most edge smoothing the adapter can really do.
- "This app can't run on your PC" on Windows 10: it is the ARM64 download on an Intel / AMD PC. Each Windows zip now has WHICH-FILE.txt saying which to use and how to tell, and the program has a manifest for Windows 10 and 11.
- A crash with a wgpu validation error ("Texture … has been destroyed"): the interface's textures are now freed after the frame that may still draw them is submitted.
- The mouse wheel over the world map (satellite choice) zooms the map only and no longer scrolls the panel beside it; the zoom steps are finer.

### Changed
- Rust 2024 edition (rust-version 1.85).

## 0.1.1 - 2026-10-23

### Added
- **Updates from GitHub**: at start openMapper looks for a newer release and offers it (Install and restart, Not now, or never offer again). Help > Updates chooses what happens: offer, install and restart by itself, or never look. The download is checked against the release's SHA256SUMS, the program's file is replaced and openMapper starts again once nothing is unsaved.
- The Objects tool shows the points where roads and junction pieces can be joined (free road ends and the helper points of pieces on the map); a junction piece lines up with another piece's point as well as with a road end.

### Fixed
- Google imagery: when Google refuses with "not available for your account and region" (accounts billed in the European Economic Area get no Google satellite tiles) the message now says so and what to do ([#7](https://github.com/turbo-devv/openMapper/issues/7)).
- An object put on a road stays on it, turned along the road when Auto-Align is on, at the road's own height, instead of being pushed to the roadside or sunk in the ground under a raised road.

## 0.1.0 - 2026-10-23

The first release: a map editor for [openOMSI](https://github.com/turbo-devv/openOMSI-fork) that opens, edits and saves
OMSI 2 maps. Builds for Windows, macOS and Linux, each for x64 and ARM64. It needs an installed
OMSI 2; the original folder is never written to, maps and imported assets go into openOMSI's
content folder.

### Drawing and shaping
- **Roads**: two clicks make an arc that continues smoothly from a road end, joins another end with an S-curve or bend, is cut into OMSI splines and linked with its neighbours; drawing by numbers (length, radius, heading), "keep the height" for bridges and embankments, roundabouts, parallel copies (a second track, the other carriageway), tracks with overhead wire.
- **Road shape**: drag end and middle dots, heights, gradients and cant at both ends, length and radius by numbers, skew and ground cut away for tunnels, lay on the ground, reverse direction, join, the height profile coloured by gradient, and the knife (`K`) that cuts a road where you click.
- **Junctions** made automatically where roads meet or cross (asphalt plate, `[path]` lanes, footpaths round the corners), with **traffic lights** (OMSI light programs and signal heads on poles) and **zebra crossings**; junctions moved or turned carry the roads along.
- **Switches**: a track drawn off another's middle lays OMSI 2's own switch; Auto-Switch, Auto-Junction and Auto-Align switches in the status bar.
- **Road types**: a road maker (lanes each way, widths, middle strip, footways, kerb, textures) writing an ordinary OMSI spline, and per type how its junctions are made.
- **Objects**: a catalogue with the installation's folder tree and thumbnails, an assets panel with search and filters, lining up with the nearest road, objects along a road as spline attachment rows, copies in a row or a grid, hanging and linked objects, texts shown with OMSI's fonts, groups on the map and groups kept for other maps.
- **Select, Move, Rotate and Scale** tools with handles on the ground; location, rotation and scale by numbers, scaled copies of an object's type.
- **Plants**: a plant brush with a plant mix, clearing, and filling an outline (a wood, a park).
- **Terrain**: raise, lower, smooth, flatten and roughen brushes, ramps, level ground under a building, height maps exported and laid back as 16-bit PNG or TIFF.
- **Paint**: the ground's texture layers with detail textures and repeats, painting along a road, painting by slope and height.
- **Tiles**: add 300 × 300 m tiles or a ring of them, remove them, water and street-lamp light maps per tile, tiles taken from another map.
- **Own pictures** on tiles (a scan, a plan), turned, mirrored and scaled by eye.

### Real places
- **Satellite and terrain**: a world map to place the map on, imagery cut exactly to each tile from Esri, official orthophotos of several countries or your own Google, Mapbox, MapTiler or any XYZ, WMTS or WMS source, and terrain heights.
- **From OpenStreetMap**: roads, one-way streets, tram and railway tracks with switches, bus stops, bus lines with their trips, trees and woods, lakes and rivers, and buildings matched to the catalogue's models, in one undo step.
- **GPS tracks** (GPX, KML, GeoJSON) to trace or to build roads from.

### Game logic, timetable and traffic
- Start points, bus stops (in pairs on both sides), car parks, AI paths, sound sources and path rules (speed limits, density, priority, vehicle kinds).
- **Lines and timetable**: lines, trips and tours written as OMSI 2's `TTData`, routes found along the roads, departures from a first and a last time, copies of lines, holidays.
- **Traffic and AI**: road and passenger density over the day, car groups and depots, parked cars and people.
- **Depot files** (`.hof`) made from the map's lines with destinations, stops and IBIS routes, and edited in a window of their own.
- **Signal routes**, **chrono scenarios** (the map's changes over the years, with their own timetable and AI lists), **map settings**, **calendar and place**, number plates, descriptions in several languages.

### Your own models
- **Import** of mods (folders and zips), `.sco` folders and 3D models (OBJ, glTF / GLB, FBX, X, O3D) with their materials, textures and PBR maps; imported models keep their pieces as meshes.
- **Meshes**: shapes and lamps, a mesh editor (vertices, edges and faces; extrude, inset, bevel, loop cut, bridge, spin, mirror and more), booleans, a modifier stack, materials with transparency, glow, normal and ORM maps, UV maps with a UV editor, baking, lamps, street lamps and signal heads, and export to OBJ, glTF, GLB, FBX, Collada, USD, STL, PLY, 3MF, OFF, `.x` and `.o3d`.
- **PBR maker**: normal, roughness, metal and occlusion maps made from a texture, written as openOMSI reads them.

### Checking, testing and sharing
- **Test drive** in openOMSI with one key (`F5`), from the nearest start point or with a free camera.
- **Check in openOMSI** runs the game's own checks unseen and shows what they found; **Map check** names missing files, roads not joined, stops without a lane, ID clashes and more, many fixed with one click; `openmapper --check` does it without a window.
- **Safe saving**: every file written under a temporary name first, the last ten saves kept, autosave every three minutes, earlier versions brought back from the File menu.
- **Export for sharing** as a zip laid out like OMSI 2, **a plan of the map** as an SVG, and import of both.

### Workspace
- A viewport like Unity's scene view with fly, orbit and trackpad controls, a map-editor camera, an overview map, saved views, layers, names in the view, time of day with sun and shadows, seasons, graphics quality and PBR.
- **Controls** window: every key can be changed; a search for any command (`Ctrl+K`); find in map; the right-click menu; an outliner of everything on the map; undo and redo for every action with a history list.
- **New map** from OMSI 2's template, a getting-started checklist, a written tutorial, and the interface in English and Russian at 80–150 % size.
