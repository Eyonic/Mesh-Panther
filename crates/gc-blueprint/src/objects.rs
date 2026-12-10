//! More than one object in a project: each has its own drawings, one of
//! them is the one being drawn, and the others are shown with it where
//! they are put.

use crate::{fit, Blueprint, Mesh, Object, Other, OBJECT};

type Triangle = [[f32; 3]; 3];

impl Blueprint {
    /// All objects of the project as one solid to print: each as it is
    /// drawn (flat on its own underside), laid beside each other in rows
    /// no wider than `wide`, `gap` apart. With one object, just that one.
    pub fn plate(&self, detail: f32, wide: f32, gap: f32) -> Mesh {
        let mut all: Vec<(u32, Mesh)> = vec![(self.made, crate::build(self, detail))];
        if !self.print_one {
            all.extend(self.objects.iter().map(|o| (o.bp.made, crate::build(&o.bp, detail))));
        }
        if all.len() == 1 {
            return all.remove(0).1;
        }
        all.sort_by_key(|o| o.0);
        let mut out = Mesh { vertices: Vec::new(), triangles: Vec::new() };
        // (Where the next goes, and how deep the row is so far.)
        let (mut x, mut y, mut deep) = (0.0f32, 0.0f32, 0.0f32);
        for (_, mesh) in all {
            let Some((lo, hi)) = mesh.bounds() else { continue };
            let size = [hi[0] - lo[0], hi[1] - lo[1]];
            if x > 0.0 && x + size[0] > wide {
                (x, y, deep) = (0.0, y + deep + gap, 0.0);
            }
            let first = out.vertices.len() as u32;
            out.vertices.extend(mesh.vertices.iter().map(|p| [p[0] - lo[0] + x, p[1] - lo[1] + y, p[2] - lo[2]]));
            out.triangles.extend(mesh.triangles.iter().map(|t| t.map(|i| i + first)));
            x += size[0] + gap;
            deep = deep.max(size[1]);
        }
        out
    }

    /// The names of all objects in the order they were made.
    pub fn objects_in_order(&self) -> Vec<String> {
        let mut all: Vec<(u32, String)> = std::iter::once((self.made, self.own_name())).chain(self.objects.iter().map(|o| (o.bp.made, o.name.clone()))).collect();
        all.sort_by_key(|o| o.0);
        all.into_iter().map(|o| o.1).collect()
    }

    /// The names of all objects, this one first.
    pub fn object_names(&self) -> Vec<String> {
        std::iter::once(self.own_name()).chain(self.objects.iter().map(|o| o.name.clone())).collect()
    }

    /// What this object is called ("Object 1" until it is given a name).
    pub fn own_name(&self) -> String {
        if self.name.trim().is_empty() { "Object 1".to_string() } else { self.name.clone() }
    }

    /// A name no object has yet.
    pub fn free_name(&self, like: &str) -> String {
        let taken = self.object_names();
        if !like.is_empty() && !taken.iter().any(|n| n == like) {
            return like.to_string();
        }
        let stem = if like.is_empty() { "Object" } else { like };
        (2..).map(|n| format!("{stem} {n}")).find(|name| !taken.contains(name)).unwrap_or_default()
    }

    /// Add an object to the project, put with its lowest, leftmost,
    /// nearest corner at `at`. Returns which entry of `with` shows it.
    pub fn add_object(&mut self, name: &str, mut bp: Blueprint, at: [f32; 3]) -> usize {
        self.name = self.own_name();
        let name = self.free_name(name);
        (bp.with, bp.objects, bp.name) = (Vec::new(), Vec::new(), name.clone());
        bp.made = self.objects.iter().map(|o| o.bp.made).fold(self.made, u32::max) + 1;
        self.objects.push(Object { name: name.clone(), bp: Box::new(bp) });
        self.with.push(Other::new(format!("{OBJECT}{name}"), at));
        self.with.len() - 1
    }

    /// The drawings of the object that entry `which` of `with` shows.
    pub fn object_of(&self, file: &str) -> Option<&Blueprint> {
        let name = file.strip_prefix(OBJECT)?;
        self.objects.iter().find(|o| o.name == name).map(|o| &*o.bp)
    }

    /// Take an object out of the project.
    pub fn remove_object(&mut self, name: &str) {
        let file = format!("{OBJECT}{name}");
        if let Some(at) = self.with.iter().position(|o| o.file == file) {
            self.with.remove(at);
            // (What rode on it rides on nothing; the ones after it count one less.)
            for other in &mut self.with {
                other.rides = match other.rides as usize {
                    r if r == at + 1 => 0,
                    r if r > at + 1 => other.rides - 1,
                    _ => other.rides,
                };
            }
        }
        self.objects.retain(|o| o.name != name);
    }

    /// Give this object, or another one, a new name.
    pub fn rename_object(&mut self, old: &str, new: &str) -> bool {
        let new = new.trim();
        if new.is_empty() || new == old || self.object_names().iter().any(|n| n == new) {
            return false;
        }
        if self.own_name() == old {
            self.name = new.to_string();
            return true;
        }
        let (was, now) = (format!("{OBJECT}{old}"), format!("{OBJECT}{new}"));
        for other in self.with.iter_mut().filter(|o| o.file == was) {
            other.file = now.clone();
        }
        for object in self.objects.iter_mut().filter(|o| o.name == old) {
            object.name = new.to_string();
            object.bp.name = new.to_string();
        }
        true
    }

    /// Make the object that entry `which` of `with` shows the one being
    /// drawn. Everything stays where it is: this object and all the
    /// others are then shown with that one, seen from where it lies.
    /// `own` is this object's solid; `solid` gives that of another part
    /// by the file of its entry.
    pub fn switch_object(&mut self, which: usize, own: &Mesh, solid: &dyn Fn(&str) -> Option<Mesh>) -> bool {
        let Some(chosen) = self.with.get(which).cloned() else {
            return false;
        };
        let Some(name) = chosen.file.strip_prefix(OBJECT).map(str::to_string) else {
            return false;
        };
        let Some(index) = self.objects.iter().position(|o| o.name == name) else {
            return false;
        };
        // Seen from the chosen object: turned back, and turned over again
        // if it lies upside down.
        let (sin, cos) = (-chosen.turn).to_radians().sin_cos();
        let back = |p: [f32; 3]| {
            let p = [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos, p[2]];
            if chosen.over { [p[0], -p[1], -p[2]] } else { p }
        };
        let low = |triangles: &[Triangle]| {
            let mut low = [f32::MAX; 3];
            for p in triangles.iter().flatten().map(|p| back(*p)) {
                for k in 0..3 {
                    low[k] = low[k].min(p[k]);
                }
            }
            low
        };
        let still = |other: &Other| Other { pose: 0.0, ..other.clone() };
        let turned = chosen.turn != 0.0 || chosen.over;
        let chosen_solid = solid(&chosen.file);
        // Where the chosen object's own corner (of its block) is, seen that way.
        let corner = match &chosen_solid {
            Some(mesh) => {
                let raw: Vec<Triangle> = (0..mesh.triangles.len()).map(|t| mesh.corners(t)).collect();
                let (placed, mut raw_low) = (low(&fit::placed(mesh, &still(&chosen))), [f32::MAX; 3]);
                for p in raw.iter().flatten() {
                    for k in 0..3 {
                        raw_low[k] = raw_low[k].min(p[k]);
                    }
                }
                [placed[0] - raw_low[0], placed[1] - raw_low[1], placed[2] - raw_low[2]]
            }
            None => back(chosen.at),
        };
        let seen = |other: &Other, lowest: Option<[f32; 3]>| {
            let at = lowest.unwrap_or_else(|| back(other.at));
            let mut moved = Other {
                at: [at[0] - corner[0], at[1] - corner[1], at[2] - corner[2]],
                turn: if chosen.over { chosen.turn - other.turn } else { other.turn - chosen.turn },
                over: other.over != chosen.over,
                stay: [0; 3],
                hole: 0,
                ..other.clone()
            };
            if turned {
                // (A slide or hinge would have to be turned along: let go.)
                (moved.slide, moved.hinge, moved.swing, moved.pose, moved.rides) = ([0.0; 3], 0, 0.0, 0.0, 0);
            } else {
                for k in 0..3 {
                    moved.pivot[k] -= corner[k];
                }
            }
            moved
        };
        let mut with = Vec::with_capacity(self.with.len());
        for (i, other) in self.with.iter().enumerate() {
            if i == which {
                // This object takes the chosen one's place in the list.
                let own: Vec<Triangle> = (0..own.triangles.len()).map(|t| own.corners(t)).collect();
                let here = Other::new(format!("{OBJECT}{}", self.own_name()), [0.0; 3]);
                with.push(seen(&here, (!own.is_empty()).then(|| low(&own))));
            } else {
                let lowest = solid(&other.file).map(|mesh| low(&fit::placed(&mesh, &still(other))));
                with.push(seen(other, lowest));
            }
        }
        let mut next = *self.objects.remove(index).bp;
        let mut objects = std::mem::take(&mut self.objects);
        self.with.clear();
        self.name = self.own_name();
        objects.insert(index, Object { name: self.name.clone(), bp: Box::new(std::mem::take(self)) });
        (next.with, next.objects, next.name) = (with, objects, name);
        *self = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(w: f32, d: f32, h: f32) -> Blueprint {
        Blueprint { width: w, depth: d, height: h, ..Blueprint::default() }
    }

    fn solid_of(bp: &Blueprint) -> impl Fn(&str) -> Option<Mesh> + '_ {
        move |file| bp.object_of(file).map(|o| crate::build(o, 1.0))
    }

    /// Where every object is, seen from the first one drawn: its lowest corner and its size.
    fn scene(bp: &Blueprint) -> Vec<(String, [f32; 3], [f32; 3])> {
        let mut all = vec![(bp.own_name(), [0.0; 3], [bp.width, bp.depth, bp.height])];
        for other in &bp.with {
            let mesh = crate::build(bp.object_of(&other.file).unwrap(), 1.0);
            let placed = fit::placed(&mesh, other);
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in placed.iter().flatten() {
                for k in 0..3 {
                    (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
                }
            }
            all.push((other.file[OBJECT.len()..].to_string(), lo, [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]));
        }
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    #[test]
    fn switching_objects_and_back_leaves_everything_where_it_was() {
        let mut bp = block(40.0, 30.0, 10.0);
        bp.add_object("Lid", block(40.0, 30.0, 3.0), [0.0, 0.0, 10.0]);
        bp.add_object("Peg", block(5.0, 5.0, 20.0), [50.0, 2.0, 0.0]);
        assert_eq!(bp.object_names(), ["Object 1", "Lid", "Peg"]);
        let before = scene(&bp);
        let own = crate::build(&bp, 1.0);
        let all = bp.clone();
        assert!(bp.switch_object(0, &own, &solid_of(&all)));
        assert_eq!((bp.own_name().as_str(), bp.height), ("Lid", 3.0));
        assert_eq!(bp.objects_in_order(), ["Object 1", "Lid", "Peg"]);
        // All of them in one print: beside each other, on the bed, a
        // new row when the bed is not wide enough.
        let (lo, hi) = bp.plate(1.0, 200.0, 5.0).bounds().unwrap();
        assert!(lo[2].abs() < 1e-3 && (hi[0] - lo[0] - (40.0 + 5.0 + 40.0 + 5.0 + 6.0)).abs() < 1.5, "{lo:?} {hi:?}");
        let (lo, hi) = bp.plate(1.0, 60.0, 5.0).bounds().unwrap();
        assert!((hi[0] - lo[0]) < 60.0 && (hi[1] - lo[1]) > 60.0, "{lo:?} {hi:?}");
        bp.print_one = true;
        let (lo, hi) = bp.plate(1.0, 200.0, 5.0).bounds().unwrap();
        assert!((hi[0] - lo[0] - 40.0).abs() < 1.5);
        // Seen from the lid, the first object lies 10 mm under it and the peg beside.
        let from_lid = scene(&bp);
        let first = from_lid.iter().find(|o| o.0 == "Object 1").unwrap();
        assert!((first.1[2] + 10.0).abs() < 0.3, "{first:?}");
        let peg = from_lid.iter().find(|o| o.0 == "Peg").unwrap();
        assert!((peg.1[0] - 50.0).abs() < 0.3 && (peg.1[2] + 10.0).abs() < 0.3, "{peg:?}");
        // And back again.
        let own = crate::build(&bp, 1.0);
        let all = bp.clone();
        let back = bp.with.iter().position(|o| o.file == "object:Object 1").unwrap();
        assert!(bp.switch_object(back, &own, &solid_of(&all)));
        for (was, now) in before.iter().zip(scene(&bp)) {
            assert_eq!(was.0, now.0);
            for k in 0..3 {
                assert!((was.1[k] - now.1[k]).abs() < 0.3 && (was.2[k] - now.2[k]).abs() < 0.3, "{was:?} {now:?}");
            }
        }
    }

    #[test]
    fn an_object_that_lies_upside_down_and_turned_keeps_its_place_among_the_others() {
        let mut bp = block(40.0, 30.0, 10.0);
        let lid = bp.add_object("Lid", block(40.0, 30.0, 3.0), [0.0, 0.0, 10.0]);
        (bp.with[lid].over, bp.with[lid].turn) = (true, 90.0);
        bp.add_object("Peg", block(5.0, 5.0, 20.0), [50.0, 2.0, 0.0]);
        let before = scene(&bp);
        let (own, all) = (crate::build(&bp, 1.0), bp.clone());
        assert!(bp.switch_object(lid, &own, &solid_of(&all)));
        // Seen from the lid as it is drawn, the others are turned about it...
        assert!(bp.with.iter().any(|o| o.over));
        // ...and going back puts all of it where it was.
        let (own, all) = (crate::build(&bp, 1.0), bp.clone());
        let back = bp.with.iter().position(|o| o.file == "object:Object 1").unwrap();
        assert!(bp.switch_object(back, &own, &solid_of(&all)));
        for (was, now) in before.iter().zip(scene(&bp)) {
            assert_eq!(was.0, now.0);
            for k in 0..3 {
                assert!((was.1[k] - now.1[k]).abs() < 0.3 && (was.2[k] - now.2[k]).abs() < 0.3, "{was:?} {now:?}");
            }
        }
    }

    #[test]
    fn objects_can_be_renamed_and_removed_and_are_kept_in_the_file() {
        let mut bp = block(40.0, 30.0, 10.0);
        bp.add_object("Lid", block(40.0, 30.0, 3.0), [0.0, 0.0, 10.0]);
        bp.add_object("", block(5.0, 5.0, 20.0), [50.0, 2.0, 0.0]);
        assert_eq!(bp.object_names(), ["Object 1", "Lid", "Object 2"]);
        assert!(bp.rename_object("Lid", "Cover") && !bp.rename_object("Cover", "Object 2"));
        assert!(bp.object_of("object:Cover").is_some() && bp.with[0].file == "object:Cover");
        let kept = crate::extract(crate::embed(&bp).as_bytes()).unwrap();
        assert_eq!(kept, bp);
        bp.remove_object("Cover");
        assert_eq!(bp.object_names(), ["Object 1", "Object 2"]);
        assert_eq!(bp.with.len(), 1);
    }
}
