use super::claim_borders_map::{Cell, Preferences, Snapshot, View};
use std::collections::{BTreeMap, BTreeSet};

pub const HIGHLIGHT: u32 = 0xffd24a;
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub owner: String,
    pub own: bool,
    pub dimension: String,
    pub chunks: usize,
    pub min: [i32; 2],
    pub max: [i32; 2],
}
impl Area {
    pub fn center(&self) -> [f64; 2] {
        [0, 1].map(|k| (f64::from(self.min[k]) + f64::from(self.max[k])) * 0.5)
    }
    pub fn view(&self) -> View {
        View::fit(self.min.map(f64::from), self.max.map(f64::from))
    }
}
type Land<'a> = (&'a Cell, BTreeSet<[i32; 2]>);
fn rank(name: &str, query: &str) -> Option<u8> {
    let name = name.to_lowercase();
    if name == query {
        Some(0)
    } else if name.starts_with(query) {
        Some(1)
    } else {
        name.contains(query).then_some(2)
    }
}
pub fn find(
    cells: &[Cell],
    query: &str,
    own_names: &[&str],
    dimension: &str,
    player: [f64; 3],
) -> Vec<Area> {
    let query = query.trim().to_lowercase();
    let mut lands: BTreeMap<(bool, String, &str), Land> = BTreeMap::new();
    for cell in cells.iter().filter(|c| c.own || !c.owner.is_empty()) {
        let name = if cell.own {
            String::new()
        } else {
            cell.owner.to_lowercase()
        };
        lands
            .entry((cell.own, name, &cell.dimension))
            .or_insert_with(|| (cell, BTreeSet::new()))
            .1
            .insert([cell.x.div_euclid(16), cell.z.div_euclid(16)]);
    }
    let mut found = Vec::new();
    for (cell, mut land) in lands.into_values() {
        let rank = if cell.own {
            own_names.iter().filter_map(|n| rank(n, &query)).min()
        } else {
            rank(&cell.owner, &query)
        };
        let Some(rank) = rank else {
            continue;
        };
        while let Some(first) = land.pop_first() {
            let (mut min, mut max, mut chunks) = (first, first, 0);
            let mut open = vec![first];
            while let Some([x, z]) = open.pop() {
                chunks += 1;
                min = [min[0].min(x), min[1].min(z)];
                max = [max[0].max(x), max[1].max(z)];
                for dx in -1..=1 {
                    for dz in -1..=1 {
                        let next = [x.saturating_add(dx), z.saturating_add(dz)];
                        if land.remove(&next) {
                            open.push(next);
                        }
                    }
                }
            }
            found.push((
                rank,
                Area {
                    owner: cell.owner.clone(),
                    own: cell.own,
                    dimension: cell.dimension.clone(),
                    chunks,
                    min: min.map(|c| c.saturating_mul(16)),
                    max: max.map(|c| c.saturating_add(1).saturating_mul(16)),
                },
            ));
        }
    }
    let distance = |a: &Area| {
        let [x, z] = a.center();
        (x - player[0]).hypot(z - player[2])
    };
    found.sort_by(|(rank, a), (other, b)| {
        rank.cmp(other)
            .then((a.dimension != dimension).cmp(&(b.dimension != dimension)))
            .then(distance(a).total_cmp(&distance(b)))
            .then(a.owner.cmp(&b.owner))
            .then(a.min.cmp(&b.min))
    });
    found.into_iter().map(|(_, area)| area).collect()
}
pub fn highlight(source: &Snapshot, owner: &str, own: bool) -> (Snapshot, Preferences) {
    let cells = source
        .cells
        .iter()
        .filter(|c| c.own == own && (own || c.owner.eq_ignore_ascii_case(owner)))
        .map(|c| Cell {
            own: false,
            foreign: false,
            ..c.clone()
        })
        .collect();
    (
        Snapshot {
            cells,
            friend_color: HIGHLIGHT,
            ..Snapshot::default()
        },
        Preferences {
            friends: true,
            grid: false,
            fill: 0.35,
            outline: 2,
            ..Preferences::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const OVERWORLD: &str = "minecraft:overworld";
    const NETHER: &str = "minecraft:the_nether";
    fn cell(owner: &str, dimension: &str, x: i32, z: i32) -> Cell {
        Cell {
            foreign: true,
            dimension: dimension.into(),
            x: x * 16,
            z: z * 16,
            owner: owner.into(),
            reporter: None,
            own: false,
        }
    }
    fn search(cells: &[Cell], query: &str) -> Vec<Area> {
        find(
            cells,
            query,
            &["You", "Azael_Nya"],
            OVERWORLD,
            [0.0, 64.0, 0.0],
        )
    }
    #[test]
    fn a_players_land_is_grouped_into_areas_with_the_nearest_first() {
        let cells = [
            cell("Alex", OVERWORLD, 100, 100),
            cell("Alex", OVERWORLD, 5, 5),
            cell("alex", OVERWORLD, 6, 6),
            cell("Alex", OVERWORLD, 5, 5),
            cell("Alex", NETHER, 0, 0),
            cell("Steve", OVERWORLD, 7, 7),
        ];
        let areas = search(&cells, " ALEX ");
        let shape: Vec<_> = areas
            .iter()
            .map(|a| (a.dimension.as_str(), a.chunks, a.min, a.max))
            .collect();
        assert_eq!(
            shape,
            [
                (OVERWORLD, 2, [80, 80], [112, 112]),
                (OVERWORLD, 1, [1600, 1600], [1616, 1616]),
                (NETHER, 1, [0, 0], [16, 16]),
            ]
        );
        assert_eq!(areas[0].center(), [96.0, 96.0]);
    }
    #[test]
    fn exact_names_win_over_nearer_partial_ones_and_an_empty_search_lists_everyone() {
        let cells = [
            cell("NotAlex", OVERWORLD, 0, 0),
            cell("Alexandra", OVERWORLD, 2, 2),
            cell("Alex", OVERWORLD, 900, -900),
            cell("", OVERWORLD, 1, 9),
        ];
        let names =
            |q: &str| -> Vec<String> { search(&cells, q).into_iter().map(|a| a.owner).collect() };
        assert_eq!(names("alex"), ["Alex", "Alexandra", "NotAlex"]);
        assert_eq!(names(""), ["NotAlex", "Alexandra", "Alex"]);
        assert!(names("nobody").is_empty());
    }
    #[test]
    fn own_land_is_found_by_the_label_and_the_real_name() {
        let own = Cell {
            own: true,
            foreign: false,
            ..cell("Вы", OVERWORLD, -3, -3)
        };
        let cells = [own, cell("Steve", OVERWORLD, 0, 0)];
        for query in ["you", "azael"] {
            let areas = search(&cells, query);
            assert_eq!(areas.len(), 1);
            assert!(areas[0].own);
            assert_eq!((areas[0].min, areas[0].max), ([-48, -48], [-32, -32]));
        }
    }
    #[test]
    fn only_the_chosen_players_land_is_highlighted_even_with_others_hidden() {
        let source = Snapshot {
            cells: vec![
                cell("Alex", OVERWORLD, 0, 0),
                cell("Steve", OVERWORLD, 1, 1),
                Cell {
                    own: true,
                    ..cell("Alex", OVERWORLD, 2, 2)
                },
            ],
            ..Snapshot::default()
        };
        let (shown, p) = highlight(&source, "ALEX", false);
        assert_eq!(shown.cells.len(), 1);
        let view = search(&source.cells, "alex")[0].view();
        let rects = super::super::claim_borders_map::overlay_rects(
            view,
            OVERWORLD,
            &shown,
            p,
            [0.0, 0.0, 400.0, 200.0],
        );
        assert!(!rects.is_empty());
        assert!(rects.iter().all(|r| r.color & 0xffffff == HIGHLIGHT));
        assert_eq!(highlight(&source, "", true).0.cells[0].x, 32);
    }
}
