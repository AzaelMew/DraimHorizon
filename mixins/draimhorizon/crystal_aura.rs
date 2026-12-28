const LEVEL: (u8, u8) = (1, 10);
pub const CRYSTAL_POWER: f64 = 6.0;
pub const ANCHOR_POWER: f64 = 5.0;
pub const PLACE_REACH: f64 = 4.5;
pub const BREAK_REACH: f64 = 3.0;
pub const BODY: (f64, f64) = (0.6, 1.8);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub delay: u32,
    pub both: bool,
    pub target_range: f64,
    pub min_damage: f64,
    pub max_self: f64,
}
pub fn params(speed: u8, aggression: u8) -> Params {
    let (min, max) = LEVEL;
    let s = u32::from(speed.clamp(min, max));
    let a = f64::from(aggression.clamp(min, max));
    Params {
        delay: 10 - s,
        both: s >= 7,
        target_range: 5.0 + a * 0.7,
        min_damage: 10.0 - (a - 1.0) * 0.8,
        max_self: 4.0 + (a - 1.0) * 1.8,
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guard {
    pub armor: f64,
    pub toughness: f64,
    pub epf: f64,
}
pub fn armor_piece(item: &str) -> (f64, f64) {
    let Some(short) = item.strip_prefix("minecraft:") else {
        return (0.0, 0.0);
    };
    if short == "turtle_helmet" {
        return (2.0, 0.0);
    }
    let Some((material, piece)) = short.rsplit_once('_') else {
        return (0.0, 0.0);
    };
    let index = match piece {
        "helmet" => 0,
        "chestplate" => 1,
        "leggings" => 2,
        "boots" => 3,
        _ => return (0.0, 0.0),
    };
    let (points, toughness): ([f64; 4], f64) = match material {
        "leather" => ([1.0, 3.0, 2.0, 1.0], 0.0),
        "golden" => ([2.0, 5.0, 3.0, 1.0], 0.0),
        "chainmail" => ([2.0, 5.0, 4.0, 1.0], 0.0),
        "copper" => ([2.0, 4.0, 3.0, 1.0], 0.0),
        "iron" => ([2.0, 6.0, 5.0, 2.0], 0.0),
        "diamond" => ([3.0, 8.0, 6.0, 3.0], 2.0),
        "netherite" => ([3.0, 8.0, 6.0, 3.0], 3.0),
        _ => return (0.0, 0.0),
    };
    (points[index], toughness)
}
pub fn guard(pieces: &[(&str, u32, u32)]) -> Guard {
    let mut g = Guard::default();
    for (item, protection, blast) in pieces {
        let (points, toughness) = armor_piece(item);
        g.armor += points;
        g.toughness += toughness;
        g.epf += f64::from(*protection) + 2.0 * f64::from(*blast);
    }
    g
}
pub fn protect(damage: f64, g: Guard) -> f64 {
    let toughness = 2.0 + g.toughness / 4.0;
    let effective = (g.armor - damage / toughness).clamp(g.armor * 0.2, 20.0);
    let after_armor = damage * (1.0 - effective / 25.0);
    after_armor * (1.0 - g.epf.min(20.0) / 25.0)
}
pub fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
pub fn explosion_damage(power: f64, center: [f64; 3], feet: [f64; 3], exposure: f64) -> f64 {
    let radius = power * 2.0;
    let d = distance(feet, center) / radius;
    if d > 1.0 {
        return 0.0;
    }
    let impact = (1.0 - d) * exposure;
    (impact * impact + impact) / 2.0 * 7.0 * radius + 1.0
}
pub fn exposure(center: [f64; 3], feet: [f64; 3], blocked: &impl Fn(i32, i32, i32) -> bool) -> f64 {
    let (w, h) = BODY;
    let mut seen = 0;
    let mut total = 0;
    let goal = center.map(|c| c.floor() as i32);
    for fy in [0.1, 0.5, 0.9] {
        for (fx, fz) in [(-0.25, -0.25), (-0.25, 0.25), (0.25, -0.25), (0.25, 0.25)] {
            total += 1;
            let from = [feet[0] + fx * w, feet[1] + fy * h, feet[2] + fz * w];
            let length = distance(from, center);
            let steps = (length / 0.4).ceil().max(1.0) as i32;
            let mut last = [i32::MIN; 3];
            let mut clear = true;
            for i in 1..steps {
                let t = f64::from(i) / f64::from(steps);
                let q = [0, 1, 2].map(|k| (from[k] + (center[k] - from[k]) * t).floor() as i32);
                if q == last || q == goal {
                    continue;
                }
                last = q;
                if blocked(q[0], q[1], q[2]) {
                    clear = false;
                    break;
                }
            }
            if clear {
                seen += 1;
            }
        }
    }
    f64::from(seen) / f64::from(total)
}
pub fn to_player(raw: f64, g: Guard) -> f64 {
    if raw <= 0.0 {
        0.0
    } else {
        protect(raw * 1.5, g)
    }
}
pub const LOW_HEALTH: f64 = 10.0;
pub fn safe(self_damage: f64, health: f64, max_self: f64, totem: bool) -> bool {
    if !totem && health <= LOW_HEALTH {
        return self_damage <= 0.0;
    }
    self_damage <= max_self && self_damage < health - 2.0
}
pub fn overlaps(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> bool {
    (0..3).all(|k| a.0[k] < b.1[k] && b.0[k] < a.1[k])
}
pub fn body_box(feet: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let (w, h) = BODY;
    (
        [feet[0] - w / 2.0, feet[1], feet[2] - w / 2.0],
        [feet[0] + w / 2.0, feet[1] + h, feet[2] + w / 2.0],
    )
}
pub fn crystal_box(at: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        [at[0] - 1.0, at[1], at[2] - 1.0],
        [at[0] + 1.0, at[1] + 2.0, at[2] + 1.0],
    )
}
pub fn crystal_space(base: [i32; 3]) -> ([f64; 3], [f64; 3]) {
    let [x, y, z] = base.map(f64::from);
    ([x, y + 1.0, z], [x + 1.0, y + 3.0, z + 1.0])
}
pub fn box_distance(eye: [f64; 3], b: ([f64; 3], [f64; 3])) -> f64 {
    let near = [0, 1, 2].map(|k| eye[k].clamp(b.0[k], b.1[k]));
    distance(eye, near)
}
pub fn air(name: &str) -> bool {
    matches!(
        name,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crystal_damage_next_to_a_target() {
        assert_eq!(
            explosion_damage(6.0, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 1.0),
            85.0
        );
        let g = guard(&[("minecraft:netherite_helmet", 0, 4); 4]);
        assert!(protect(85.0, g) < 30.0);
        assert_eq!(
            explosion_damage(6.0, [0.0, 0.0, 0.0], [12.5, 0.0, 0.0], 1.0),
            0.0
        );
    }
    #[test]
    fn blasts_that_could_kill_the_player_are_never_safe() {
        assert!(safe(5.0, 20.0, 12.0, false));
        assert!(!safe(13.0, 20.0, 12.0, true));
        assert!(!safe(11.0, 12.0, 12.0, true));
        assert!(!safe(1.0, LOW_HEALTH, 12.0, false));
        assert!(safe(1.0, LOW_HEALTH, 12.0, true));
        assert!(safe(0.0, 2.0, 12.0, false));
    }
    #[test]
    fn walls_shield_and_levels_stay_in_range() {
        let feet = [3.0, 64.0, 0.5];
        let center = [0.5, 64.5, 0.5];
        assert_eq!(exposure(center, feet, &|_, _, _| false), 1.0);
        assert_eq!(exposure(center, feet, &|x, _, _| x == 1), 0.0);
        assert_eq!(params(0, 0), params(1, 1));
        assert_eq!(params(99, 99), params(10, 10));
        assert_eq!(params(10, 1).delay, 0);
        assert!(params(5, 10).max_self > params(5, 1).max_self);
    }
}
