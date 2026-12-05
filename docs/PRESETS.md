# Presets

A preset is a piece of a map kept under a name, to put down again in any map from the
toolbox: a stop with its shelter and signs, a crossing with its lights and zebras, a stretch of
street with its lamps. Edit > Save as preset… keeps the selection; Edit > Toolbox… lists the
presets by category.

## Where they are kept

Each preset is a folder of its own in `<content>/openMapper/presets/` (the content folder is
openOMSI's, outside every map; the game never reads this one). The folder's name is the preset's
id: favourites and the recently used remember it by that, so renaming a preset leaves the folder
as it is. `toolbox.json` beside the folders holds the favourites and the recently used.

A deleted preset goes to `<content>/openMapper/bin/presets/`, from where it can be moved back.

Presets kept as "Groups for other maps" by openMapper 0.3 and earlier
(`<content>/openMapper/groups/*.map`) become presets of the category "Groups" the first time the
toolbox runs; their files go to `<content>/openMapper/bin/groups/`.

## The files

```
Bus stop with shelter/
  preset.json    what it is
  content.map    what it holds
  thumb.png      its picture, 256 × 256
```

### preset.json

```json
{
  "format": 1,
  "name": "Bus stop with shelter",
  "category": "Stops",
  "tags": ["bus", "shelter"],
  "description": "Both sides, with the sign and a bin",
  "entries": [{ "object": 4, "name": "Depot" }],
  "files": ["Sceneryobjects\\Haltestellen\\shelter.sco", "Splines\\Strassen\\road_7m.sli"],
  "objects": 5,
  "splines": 2,
  "size": [24.0, 11.5],
  "made": "20261205-140312"
}
```

* `format`: 1. A newer program may add fields; an older one reads what it knows.
* `name`, `category`, `tags`, `description`: what the toolbox shows and searches.
* `entries`: the objects that are start points (`[entrypoints]` of `global.cfg`), by their
  IDCode in `content.map`, with their names. A tile file has no place for them.
* `files`: every object and spline file the preset uses, relative to the OMSI folder as a map
  names them. What an install lacks is known from this list before `content.map` is read.
* `objects`, `splines`, `size` (metres east-west and north-south), `made` (UTC): shown in the
  toolbox.

### content.map

An OMSI 2 tile file (`[object]`, `[spline]`, `[splineAttachement]`, `[attachObj]` and the rest,
written as openMapper writes a map's tiles), in UTF-8 with its byte order mark, laid round the
point (0, 0): the middle of the selection it was made from, on the ground there.

* An object's height is above the ground under it, unless its type stands at an absolute height
  (`[absheight]`): then it is above the middle's ground.
* A spline's height is above the middle's ground; put down, the preset's middle stands on the
  ground (or at the height of the road end it was caught by) and the ground is brought to its
  roads.
* Splines keep their links to each other (`prev` / `next` IDCodes); links to splines the preset
  does not hold are 0. Rows of objects keep to their splines and hanging objects to what they
  hang on, by IDCode.
* IDCodes are the preset's own: put down, every thing gets a new one from the map.

## Sharing

Export… in a preset's right-click menu writes one `.ompreset` file: a zip holding the three
files. The import button of the toolbox takes such files in (only those three files are read
out of the zip), beside any preset of the same name, never over it.

A preset names the files it uses but does not carry them. Put down on an install that lacks
some, the toolbox lists them; they go into the map all the same (shown as markers until the
files are installed), or are left out when "Leave out what uses them" is ticked.

## Putting one down

Click a preset in the toolbox, then click in the view as often as wanted; or drag it onto the
map to put it down there once. R / Shift+R or Ctrl+wheel turn it by the angle step. A free end
of its splines that comes within 5 m of a free road end, facing into it within 35°, is caught:
the preset is turned and moved so the two meet, at the road's height (Shift puts it down
freely). Put down, every free end of it that meets a free end of the map's (within 0.3 m,
facing it within 12°, about level) is linked to it, so traffic runs on through. Each placing is
one undo step. Esc or a right click ends it.
