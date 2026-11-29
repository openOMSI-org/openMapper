//! Path rules set on many roads at once: a speed limit, the traffic density, priority, trucks,
//! cars or buses put on the chosen paths (lanes) of every selected road in one step, the rules
//! of one path copied onto the others, and sets of rules kept under a name (presets) for other
//! roads. OMSI 2's editor sets them one rule, one path and one spline at a time.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::doc::{Sel, TileKey};
use crate::editor::Editor;
use crate::i18n::tr;
use crate::library::Library;

/// One rule without its path: what is put on each path chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub kind: String,
    #[serde(default)]
    pub value: f64,
    #[serde(default)]
    pub extra: f64,
}

impl Default for Rule {
    fn default() -> Rule {
        Rule { kind: "speedlimit".into(), value: 50.0, extra: 0.0 }
    }
}

impl Rule {
    /// The value a rule of this kind starts from, as the rules section gives it.
    pub fn starting(kind: &str) -> Rule {
        let value = match kind {
            "speedlimit" => 50.0,
            "trafficdensity" => 1.0,
            _ => 0.0,
        };
        Rule { kind: kind.to_string(), value, extra: 0.0 }
    }
}

/// A set of rules kept under a name (the settings' `rule_presets`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

/// Which of a road's paths are meant.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Which {
    #[default]
    All,
    /// Those the traffic goes along the road on (from its start to its end).
    Along,
    /// Those it goes against the road on.
    Against,
    /// These path numbers, whatever they are.
    Numbers(BTreeSet<i32>),
}

/// The paths chosen on each road: which, and of what kinds (cars, pedestrians, rail).
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub which: Which,
    pub kinds: [bool; 3],
}

impl Default for Pick {
    fn default() -> Pick {
        // (the AI's vehicles keep to the lanes and the tracks: footpaths are left out)
        Pick { which: Which::All, kinds: [true, false, true] }
    }
}

impl Pick {
    /// The numbers of the paths chosen on a road of these `paths` (kind, way as its file
    /// says), mirrored or not. A road type not known is only given numbers chosen by hand.
    pub fn paths(&self, paths: &[(i32, i32)], mirror: bool) -> Vec<i32> {
        if let Which::Numbers(n) = &self.which {
            return n.iter().copied().filter(|i| paths.is_empty() || (*i as usize) < paths.len()).collect();
        }
        paths
            .iter()
            .enumerate()
            .filter(|(_, (kind, _))| (0..3).contains(kind) && self.kinds[*kind as usize])
            .filter(|(_, (_, way))| {
                // (a mirrored spline's lanes run the other way)
                let way = match (*way, mirror) {
                    (0, true) => 1,
                    (1, true) => 0,
                    (d, _) => d,
                };
                match self.which {
                    Which::Along => way != 1,
                    Which::Against => way != 0,
                    _ => true,
                }
            })
            .map(|(i, _)| i as i32)
            .collect()
    }
}

/// What is done to the chosen paths.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// These rules put on each, each in place of a rule of its kind there.
    Set(Vec<Rule>),
    /// The rules of this kind taken away (None: all of them).
    Remove(Option<String>),
}

/// `change` made to a road's (or an object's) rules on the paths `paths`. A `[kill_rule]` of
/// a chrono folder is left as it is.
pub fn change_rules(rules: &mut Vec<omsi_map::MapRule>, paths: &[i32], change: &Change) {
    match change {
        Change::Set(set) => {
            for &p in paths {
                for r in set {
                    rules.retain(|q| q.kill || q.path_index != p || q.kind != r.kind);
                    rules.push(omsi_map::MapRule { path_index: p, kind: r.kind.clone(), value: r.value, extra: r.extra, kill: false });
                    if r.kind == "bus" {
                        crate::ui_edit::close_path_to_cars(rules, p);
                    }
                }
            }
        }
        Change::Remove(kind) => rules.retain(|q| q.kill || !paths.contains(&q.path_index) || kind.as_ref().map(|k| *k != q.kind).unwrap_or(false)),
    }
}

/// The rules on one path, to copy onto others.
pub fn of_path(rules: &[omsi_map::MapRule], path: i32) -> Vec<Rule> {
    rules.iter().filter(|r| !r.kill && r.path_index == path).map(|r| Rule { kind: r.kind.clone(), value: r.value, extra: r.extra }).collect()
}

/// The selected roads: (tile, IDCode), their road type's paths and whether they are mirrored.
pub fn selected_roads(ed: &Editor, lib: &Library) -> Vec<(TileKey, i64, Vec<(i32, i32)>, bool)> {
    let Some(doc) = ed.doc.as_ref() else { return Vec::new() };
    ed.selection()
        .into_iter()
        .filter_map(|s| match s {
            Sel::Spline(k, id) => doc.spline(k, id).map(|sp| (k, id, lib.find(&sp.file).map(|a| a.spline_paths.clone()).unwrap_or_default(), sp.mirror)),
            _ => None,
        })
        .collect()
}

impl Editor {
    /// `change` made to the chosen paths of every selected road, in one step of the history.
    /// (roads changed, paths chosen on them)
    pub fn rules_to_selection(&mut self, lib: &Library, pick: &Pick, change: &Change) -> (usize, usize) {
        let roads = selected_roads(self, lib);
        let Some(doc) = self.doc.as_mut() else { return (0, 0) };
        self.history.begin(tr("Path rules on the selection", "Правила путей на выделении"));
        let (mut changed, mut chosen) = (0, 0);
        for (k, id, paths, mirror) in roads {
            let paths = pick.paths(&paths, mirror);
            chosen += paths.len();
            let Some(mut rules) = doc.spline(k, id).map(|s| s.rules.clone()) else { continue };
            let before = rules.clone();
            change_rules(&mut rules, &paths, change);
            if rules == before {
                continue;
            }
            self.history.touch_tile(doc, k);
            if let Some(t) = doc.tiles.get_mut(&k) {
                if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == id && !s.deleted) {
                    s.rules = rules;
                }
                t.touch_content();
            }
            changed += 1;
        }
        self.history.commit();
        (changed, chosen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_map::MapRule;

    fn rule(path: i32, kind: &str, value: f64) -> MapRule {
        MapRule { path_index: path, kind: kind.into(), value, extra: 0.0, kill: false }
    }

    /// Two lanes one each way, a footpath at each side and a track along the middle.
    const STREET: [(i32, i32); 5] = [(1, 2), (0, 0), (2, 0), (0, 1), (1, 2)];

    #[test]
    fn picks_paths_by_way_and_kind() {
        let mut pick = Pick::default();
        assert_eq!(pick.paths(&STREET, false), vec![1, 2, 3]);
        pick.which = Which::Along;
        assert_eq!(pick.paths(&STREET, false), vec![1, 2]);
        // (mirrored, the lane along it is the one the file lays out against it)
        assert_eq!(pick.paths(&STREET, true), vec![3]);
        pick.which = Which::Against;
        pick.kinds = [true, true, false];
        assert_eq!(pick.paths(&STREET, false), vec![0, 3, 4]);
        pick.which = Which::Numbers([4, 7].into_iter().collect());
        assert_eq!(pick.paths(&STREET, false), vec![4]);
        // (a road type not found keeps the numbers chosen, and nothing else)
        assert_eq!(pick.paths(&[], false), vec![4, 7]);
        assert!(Pick::default().paths(&[], false).is_empty());
    }

    #[test]
    fn a_rule_replaces_its_kind_on_each_path() {
        let mut rules = vec![rule(0, "speedlimit", 30.0), rule(0, "trafficdensity", 2.0), rule(1, "speedlimit", 70.0), MapRule { kill: true, ..rule(1, "speedlimit", 60.0) }];
        change_rules(&mut rules, &[0, 1, 2], &Change::Set(vec![Rule { kind: "speedlimit".into(), value: 50.0, extra: 0.0 }]));
        for p in 0..3 {
            let limits: Vec<f64> = rules.iter().filter(|r| r.path_index == p && r.kind == "speedlimit" && !r.kill).map(|r| r.value).collect();
            assert_eq!(limits, vec![50.0], "path {p}");
        }
        // the other kinds and a chrono folder's kill rule stay
        assert!(rules.iter().any(|r| r.path_index == 0 && r.kind == "trafficdensity"));
        assert!(rules.iter().any(|r| r.kill));
        // buses only shuts the path to the cars as well, once
        change_rules(&mut rules, &[2], &Change::Set(vec![Rule::starting("bus")]));
        change_rules(&mut rules, &[2], &Change::Set(vec![Rule::starting("bus")]));
        assert_eq!(rules.iter().filter(|r| r.path_index == 2 && r.kind == "no_cars").count(), 1);
        assert_eq!(rules.iter().filter(|r| r.path_index == 2 && r.kind == "bus").count(), 1);
    }

    #[test]
    fn removes_a_kind_or_all() {
        let mut rules = vec![rule(0, "speedlimit", 30.0), rule(0, "priority", 1.0), rule(1, "speedlimit", 70.0)];
        change_rules(&mut rules, &[0], &Change::Remove(Some("speedlimit".into())));
        assert_eq!(rules, vec![rule(0, "priority", 1.0), rule(1, "speedlimit", 70.0)]);
        change_rules(&mut rules, &[0, 1], &Change::Remove(None));
        assert!(rules.is_empty());
    }

    #[test]
    fn copied_rules_paste_onto_other_paths() {
        let from = vec![rule(2, "speedlimit", 30.0), rule(2, "priority", 1.0), rule(0, "no_cars", 0.0)];
        let copied = of_path(&from, 2);
        assert_eq!(copied.len(), 2);
        let mut rules = vec![rule(1, "speedlimit", 70.0)];
        change_rules(&mut rules, &[0, 1], &Change::Set(copied));
        assert_eq!(rules.len(), 4);
        assert!(rules.iter().all(|r| (r.kind == "speedlimit" && r.value == 30.0) || (r.kind == "priority" && r.value == 1.0)));
    }

    #[test]
    fn presets_come_back_from_the_settings() {
        let presets = vec![Preset { name: "Calm street".into(), rules: vec![Rule { kind: "speedlimit".into(), value: 30.0, extra: 0.0 }, Rule::starting("trucks")] }];
        let mut p = crate::install::Prefs::default();
        p.rule_presets = presets.clone();
        let back: crate::install::Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.rule_presets, presets);
        // settings written before presets existed still read
        let old: crate::install::Prefs = serde_json::from_str("{\"language\":\"de\"}").unwrap();
        assert!(old.rule_presets.is_empty());
    }

    #[test]
    fn sets_the_selection_in_one_step() {
        let mut ed = Editor::default();
        let mut doc = crate::selection::tests::flat_map(1);
        let t = doc.tiles.get_mut(&(0, 0)).unwrap();
        for id in [1, 2, 3] {
            t.tile.splines.push(omsi_map::MapSpline { file: "Splines\\street.sli".into(), id, length: 20.0, mirror: id == 2, ..Default::default() });
        }
        t.tile.splines[0].rules.push(rule(1, "speedlimit", 70.0));
        ed.doc = Some(doc);
        let mut lib = crate::library::roads_for_tests(&[("Splines\\street.sli", 6.0)]);
        lib.assets[0].spline_paths = STREET.to_vec();
        ed.set_selection(vec![Sel::Spline((0, 0), 1), Sel::Spline((0, 0), 2)]);
        let pick = Pick { which: Which::Along, kinds: [true, false, false] };
        assert_eq!(ed.rules_to_selection(&lib, &pick, &Change::Set(vec![Rule { kind: "speedlimit".into(), value: 30.0, extra: 0.0 }])), (2, 2));
        let doc = ed.doc.as_ref().unwrap();
        assert_eq!(doc.spline((0, 0), 1).unwrap().rules, vec![rule(1, "speedlimit", 30.0)]);
        assert_eq!(doc.spline((0, 0), 2).unwrap().rules, vec![rule(3, "speedlimit", 30.0)]);
        assert!(doc.spline((0, 0), 3).unwrap().rules.is_empty());
        // one undo takes back both roads
        ed.undo();
        let doc = ed.doc.as_ref().unwrap();
        assert_eq!(doc.spline((0, 0), 1).unwrap().rules, vec![rule(1, "speedlimit", 70.0)]);
        assert!(doc.spline((0, 0), 2).unwrap().rules.is_empty());
    }
}
