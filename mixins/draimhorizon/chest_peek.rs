#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chest,
    Trapped,
    Ender,
    Shulker(u32),
}
pub fn kind(name: &str) -> Option<Kind> {
    let short = name.strip_prefix("minecraft:")?;
    match short {
        "chest" => Some(Kind::Chest),
        "trapped_chest" => Some(Kind::Trapped),
        "ender_chest" => Some(Kind::Ender),
        _ if short.ends_with("copper_chest") => Some(Kind::Chest),
        _ if short == "shulker_box" || short.ends_with("_shulker_box") => {
            Some(Kind::Shulker(super::claim_borders_shulker_peek::dye(name)))
        }
        _ => None,
    }
}
pub fn color(kind: Kind) -> u32 {
    match kind {
        Kind::Chest => 0xffa53a,
        Kind::Trapped => 0xff4b4b,
        Kind::Ender => 0xb05cff,
        Kind::Shulker(dye) => dye,
    }
}
pub fn remembered(name: &str) -> bool {
    kind(name).is_some() || name == "minecraft:barrel"
}
pub fn holds_frame(block: [i32; 3], frame: [i32; 3], step: [i32; 3]) -> bool {
    (0..3).all(|k| block[k].checked_add(step[k]) == Some(frame[k]))
}
pub fn box_edges(lo: [f64; 3], hi: [f64; 3]) -> Vec<([f64; 3], [f64; 3])> {
    let mut lines = Vec::with_capacity(12);
    for axis in 0..3 {
        for a in 0..2 {
            for b in 0..2 {
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let mut start = lo;
                start[u] = if a == 0 { lo[u] } else { hi[u] };
                start[v] = if b == 0 { lo[v] } else { hi[v] };
                let mut end = start;
                end[axis] = hi[axis];
                lines.push((start, end));
            }
        }
    }
    lines
}
pub fn outline(pos: [i32; 3], kind: Kind) -> ([f64; 3], [f64; 3]) {
    let base = pos.map(f64::from);
    let (inset, top) = match kind {
        Kind::Shulker(_) => (0.0, 1.0),
        _ => (1.0 / 16.0, 14.0 / 16.0),
    };
    (
        [base[0] + inset, base[1], base[2] + inset],
        [base[0] + 1.0 - inset, base[1] + top, base[2] + 1.0 - inset],
    )
}
pub fn chunks_near(x: f64, z: f64, radius: f64) -> Vec<(i32, i32)> {
    let c = |v: f64| (v.floor() as i32).div_euclid(16);
    let mut out = Vec::new();
    for cx in c(x - radius)..=c(x + radius) {
        for cz in c(z - radius)..=c(z + radius) {
            out.push((cx, cz));
        }
    }
    out
}
pub fn age(seconds: u64, english: bool) -> String {
    match (seconds, english) {
        (0..=4, true) => "just now".into(),
        (0..=4, false) => "только что".into(),
        (5..=59, true) => format!("{seconds} s ago"),
        (5..=59, false) => format!("{seconds} с назад"),
        (60..=3599, true) => format!("{} min ago", seconds / 60),
        (60..=3599, false) => format!("{} мин назад", seconds / 60),
        (_, true) => format!("{} h ago", seconds / 3600),
        (_, false) => format!("{} ч назад", seconds / 3600),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_block_behind_a_frame_holds_it() {
        let chest = [10, 64, -3];
        for step in [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ] {
            let frame = [0, 1, 2].map(|k| chest[k] + step[k]);
            assert!(holds_frame(chest, frame, step));
            assert!(!holds_frame(chest, frame, step.map(|c| -c)));
            assert!(!holds_frame(frame, frame, step));
        }
    }
    #[test]
    fn kinds_and_outlines() {
        assert_eq!(kind("minecraft:chest"), Some(Kind::Chest));
        assert_eq!(kind("minecraft:trapped_chest"), Some(Kind::Trapped));
        assert_eq!(kind("minecraft:ender_chest"), Some(Kind::Ender));
        assert_eq!(kind("minecraft:weathered_copper_chest"), Some(Kind::Chest));
        assert!(matches!(
            kind("minecraft:red_shulker_box"),
            Some(Kind::Shulker(_))
        ));
        assert!(matches!(
            kind("minecraft:shulker_box"),
            Some(Kind::Shulker(_))
        ));
        assert_eq!(kind("minecraft:barrel"), None);
        assert!(remembered("minecraft:barrel"));
        assert_eq!(box_edges([0.0; 3], [1.0; 3]).len(), 12);
        let (lo, hi) = outline([2, 64, -3], Kind::Chest);
        assert!((lo[0] - 2.0625).abs() < 1e-9 && (hi[1] - 64.875).abs() < 1e-9);
        assert_eq!(chunks_near(8.0, 8.0, 16.0).len(), 9);
        assert_eq!(chunks_near(-1.0, -1.0, 0.0), vec![(-1, -1)]);
        assert_eq!(age(130, true), "2 min ago");
    }
}
