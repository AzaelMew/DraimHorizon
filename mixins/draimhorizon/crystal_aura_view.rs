use crate::game::{
    Game,
    claim_borders_crystal_aura::*,
    claim_borders_komitools::{Level, Switch, Trigger},
    claim_borders_komitools_view as komi,
};
use claim_borders_relay_client::translation::Language;
use horizon_client::first_person::{Hand, SwingAnimation};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Placed,
    Charged,
}
#[derive(Clone, Copy, Debug)]
struct AnchorStep {
    pos: [i32; 3],
    stage: Stage,
    since: u64,
}
#[derive(Default)]
struct Aura {
    tick: u64,
    cooldown: u32,
    anchor: Option<AnchorStep>,
    restore: Option<usize>,
    idle: u32,
    mine: Vec<([i32; 3], u64)>,
    hit: Vec<(u32, u64)>,
    scope: Option<String>,
    crystals_seen: HashSet<u32>,
    anchors_known: HashMap<[i32; 3], bool>,
    last_pos: Option<[f64; 3]>,
    threat: Option<String>,
}
thread_local! {
    static AURA: RefCell<Aura> = RefCell::new(Aura::default());
}
fn state<R>(f: impl FnOnce(&mut Aura) -> R) -> R {
    AURA.with(|a| f(&mut a.borrow_mut()))
}

pub(super) fn reset() {
    state(|s| *s = Aura::default());
}
pub(super) fn stop() {
    state(|s| {
        s.anchor = None;
        s.cooldown = 0;
    });
}
pub(super) fn take_threat() -> Option<String> {
    state(|s| s.threat.take())
}
fn block_name(game: &Game<'_>, x: i32, y: i32, z: i32) -> std::sync::Arc<str> {
    game.res.facts().get(game.world.block(x, y, z)).name.clone()
}
fn solid(game: &Game<'_>, x: i32, y: i32, z: i32) -> bool {
    game.res
        .facts()
        .get(game.world.block(x, y, z))
        .full_collision
}
fn hotbar(game: &Game<'_>, item: &str) -> Option<usize> {
    let holds = |slot: usize| {
        game.inventory
            .get(slot)
            .and_then(Option::as_ref)
            .is_some_and(|s| &*s.item == item)
    };
    if holds(game.selected) && game.selected < 9 {
        return Some(game.selected);
    }
    (0..9).find(|&slot| holds(slot))
}
fn select(game: &mut Game<'_>, slot: usize) {
    if game.selected == slot {
        return;
    }
    let previous = game.selected;
    if game.select_hotbar_slot(slot as u8).is_ok() {
        state(|s| {
            if s.restore.is_none() {
                s.restore = Some(previous);
            }
        });
    }
}
fn use_on(game: &mut Game<'_>, pos: [i32; 3], face: [i32; 3]) -> bool {
    let point = [0, 1, 2].map(|k| f64::from(pos[k]) + 0.5 + f64::from(face[k]) * 0.5);
    game.draimhorizons_use_block(crate::game::Hit {
        pos,
        face,
        point,
        inside: false,
    })
}
fn mine_near(s: &Aura, pos: [i32; 3]) -> bool {
    s.mine
        .iter()
        .any(|(m, _)| (0..3).all(|k| (m[k] - pos[k]).abs() <= 1))
}

fn stack_guard<'a>(
    stacks: impl Iterator<Item = Option<&'a horizon_client::items::ItemStack>>,
) -> Guard {
    let pieces: Vec<(&str, u32, u32)> = stacks
        .flatten()
        .map(|s| {
            (
                &*s.item,
                s.enchantment_level("minecraft:protection"),
                s.enchantment_level("minecraft:blast_protection"),
            )
        })
        .collect();
    guard(&pieces)
}
fn own_guard(game: &Game<'_>) -> Guard {
    stack_guard(game.armor.iter().map(Option::as_ref))
}
#[derive(Clone, Copy)]
struct Body {
    feet: [f64; 3],
    target: bool,
    guard: Guard,
}
fn players(game: &Game<'_>) -> Vec<Body> {
    let Some(remote) = game.remote.as_ref() else {
        return Vec::new();
    };
    let own = remote.player_entity(remote.profile());
    let friends: Vec<u32> = crate::game::claim_borders_client::friend_ids()
        .into_iter()
        .filter_map(|(uuid, _)| remote.player_entity(uuid))
        .collect();
    game.mobs
        .iter()
        .filter(|m| !m.removed && &*m.kind.id == "minecraft:player" && Some(m.id) != own)
        .map(|m| {
            use horizon_items::equipment::{CHEST, FEET, HEAD, LEGS};
            Body {
                feet: [m.position.x, m.position.y, m.position.z],
                target: !friends.contains(&m.id),
                guard: stack_guard(
                    [HEAD, CHEST, LEGS, FEET]
                        .into_iter()
                        .map(|slot| m.extra.slot_stack(slot)),
                ),
            }
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Me {
    feet: [f64; 3],
    eye: [f64; 3],
    health: f64,
    guard: Guard,
    totem: bool,
}
fn judge(
    game: &Game<'_>,
    power: f64,
    center: [f64; 3],
    me: &Me,
    targets: &[Body],
    p: &Params,
) -> Option<f64> {
    let blocked = |x, y, z| solid(game, x, y, z);
    let reach = power * 2.0;
    let near: Vec<&Body> = targets
        .iter()
        .filter(|t| distance(t.feet, center) < reach)
        .collect();
    let open = near
        .iter()
        .map(|t| protect(explosion_damage(power, center, t.feet, 1.0), t.guard))
        .fold(0.0, f64::max);
    if open < p.min_damage {
        return None;
    }
    let open_to_me = to_player(explosion_damage(power, center, me.feet, 1.0), me.guard);
    let to_me = if safe(open_to_me, me.health, p.max_self, me.totem) {
        open_to_me
    } else {
        to_player(
            explosion_damage(power, center, me.feet, exposure(center, me.feet, &blocked)),
            me.guard,
        )
    };
    if !safe(to_me, me.health, p.max_self, me.totem) {
        return None;
    }
    let best = near
        .iter()
        .map(|t| {
            protect(
                explosion_damage(power, center, t.feet, exposure(center, t.feet, &blocked)),
                t.guard,
            )
        })
        .fold(0.0, f64::max);
    (best >= p.min_damage).then_some(best - to_me * 0.5)
}

pub(super) fn tick(game: &mut Game<'_>) {
    let now = state(|s| {
        s.tick += 1;
        let now = s.tick;
        s.mine.retain(|(_, at)| now - *at < 100);
        s.hit.retain(|(_, at)| now - *at < 4);
        now
    });
    watch(game, now);
    act(game, now);
}

fn watch(game: &Game<'_>, now: u64) {
    let me = game
        .player
        .as_ref()
        .map(|p| [p.position.x, p.position.y, p.position.z]);
    let (Some(me), Some(remote)) = (me, game.remote.as_ref()) else {
        state(|s| s.scope = None);
        return;
    };
    if !komi::trigger(game, Trigger::Explosive) {
        state(|s| s.scope = None);
        return;
    }
    let radius = f64::from(komi::level(game, Level::Trigger(Trigger::Explosive)));
    let scope = format!("{}|{}", remote.session.address, game.dim.id());
    let others = players(game);
    let crowd = others.iter().any(|o| distance(o.feet, me) <= radius + 8.0);
    let crystals: Vec<(u32, [f64; 3])> = game
        .crystals
        .iter()
        .map(|c| (c.id, [c.position.x, c.position.y, c.position.z]))
        .collect();
    let r = radius.ceil() as i32;
    let center = me.map(|c| c.floor() as i32);
    let scan = now % 4 == 0;
    let mut anchors = Vec::new();
    if scan {
        for x in center[0] - r..=center[0] + r {
            for y in center[1] - r..=center[1] + r {
                for z in center[2] - r..=center[2] + r {
                    let is = &*block_name(game, x, y, z) == "minecraft:respawn_anchor";
                    anchors.push(([x, y, z], is));
                }
            }
        }
    }
    state(|s| {
        let moved = s.last_pos.is_some_and(|l| distance(l, me) > 8.0);
        s.last_pos = Some(me);
        let fresh = s.scope.as_deref() != Some(&scope) || moved;
        if fresh {
            s.scope = Some(scope);
            s.crystals_seen = crystals.iter().map(|(id, _)| *id).collect();
            s.anchors_known.clear();
            return;
        }
        let ids: HashSet<u32> = crystals.iter().map(|(id, _)| *id).collect();
        for (id, at) in &crystals {
            if !s.crystals_seen.insert(*id) {
                continue;
            }
            let block = at.map(|c| c.floor() as i32);
            let away = distance(*at, me);
            if crowd && away <= radius && !mine_near(s, block) && s.threat.is_none() {
                s.threat = Some(placed(["кристалл Края", "end crystal"], away, block));
            }
        }
        s.crystals_seen.retain(|id| ids.contains(id));
        if scan {
            for (pos, is) in &anchors {
                let before = s.anchors_known.insert(*pos, *is);
                if *is && before == Some(false) && !mine_near(s, *pos) && s.threat.is_none() {
                    let at = pos.map(|c| f64::from(c) + 0.5);
                    let away = distance(at, me);
                    if crowd && away <= radius + 0.5 {
                        s.threat =
                            Some(placed(["якорь возрождения", "respawn anchor"], away, *pos));
                    }
                }
            }
            s.anchors_known
                .retain(|p, _| (0..3).all(|k| (p[k] - center[k]).abs() <= r));
        }
    });
}

fn placed([russian, english]: [&str; 2], away: f64, [x, y, z]: [i32; 3]) -> String {
    match crate::game::claim_borders_chat_view::current_language() {
        Language::Russian => format!("{russian} поставлен в {away:.0} бл. на {x} {y} {z}"),
        Language::English => format!("{english} placed {away:.0} blocks away at {x} {y} {z}"),
    }
}
fn give_back(game: &mut Game<'_>) {
    if let Some(slot) = state(|s| s.restore.take())
        && slot < 9
        && game.selected != slot
    {
        let _ = game.select_hotbar_slot(slot as u8);
    }
}

fn act(game: &mut Game<'_>, now: u64) {
    if !komi::on(game, Switch::Aura) {
        state(|s| s.anchor = None);
        give_back(game);
        return;
    }
    if !game.native_playing() || game.remote.is_none() || game.spectator() || game.using.is_some() {
        return;
    }
    let (Some(eye), Some((feet, health))) = (
        game.eye_position(),
        game.player.as_ref().map(|p| {
            (
                [p.position.x, p.position.y, p.position.z],
                f64::from(p.health.health()),
            )
        }),
    ) else {
        return;
    };
    const TOTEM: &str = "minecraft:totem_of_undying";
    let totem = game.offhand.as_ref().is_some_and(|s| &*s.item == TOTEM)
        || game
            .inventory
            .get(game.selected)
            .and_then(Option::as_ref)
            .is_some_and(|s| &*s.item == TOTEM);
    let me = Me {
        feet,
        eye,
        health,
        guard: own_guard(game),
        totem,
    };
    if state(|s| {
        if s.cooldown > 0 {
            s.cooldown -= 1;
            true
        } else {
            false
        }
    }) {
        return;
    }
    let p = params(
        komi::level(game, Level::AuraSpeed),
        komi::level(game, Level::AuraAggression),
    );
    let everyone = players(game);
    let targets: Vec<Body> = everyone
        .iter()
        .filter(|b| b.target && distance(b.feet, me.feet) <= p.target_range)
        .copied()
        .collect();
    if targets.is_empty() {
        let idle = state(|s| {
            s.anchor = None;
            s.idle += 1;
            s.idle
        });
        if idle >= 10 {
            give_back(game);
        }
        return;
    }
    state(|s| s.idle = 0);
    let acted = if state(|s| s.anchor).is_some() {
        anchor_step(game, now, &me, &targets, &p)
    } else {
        let broke = break_crystal(game, now, &me, &targets, &p);
        let placed = (!broke || p.both) && place(game, now, &me, &targets, &everyone, &p);
        broke || placed
    };
    if acted {
        state(|s| s.cooldown = p.delay);
    }
}

fn break_crystal(game: &mut Game<'_>, now: u64, me: &Me, targets: &[Body], p: &Params) -> bool {
    let eye = me.eye;
    let hit: Vec<u32> = state(|s| s.hit.iter().map(|(id, _)| *id).collect());
    let candidates: Vec<(u32, [f64; 3], f64)> = game
        .crystals
        .iter()
        .map(|c| (c.id, [c.position.x, c.position.y, c.position.z]))
        .filter(|(id, _)| *id != 0 && !hit.contains(id))
        .map(|(id, at)| (id, at, box_distance(eye, crystal_box(at))))
        .filter(|(_, _, d)| *d <= BREAK_REACH)
        .collect();
    let mut best: Option<(u32, f64, f64)> = None;
    for (id, at, d) in candidates {
        let ours = state(|s| mine_near(s, at.map(|c| c.floor() as i32)));
        let relaxed = Params {
            min_damage: if ours {
                p.min_damage * 0.5
            } else {
                p.min_damage
            },
            ..*p
        };
        if let Some(score) = judge(game, CRYSTAL_POWER, at, me, targets, &relaxed)
            && best.is_none_or(|b| score > b.1)
        {
            best = Some((id, score, d));
        }
    }
    let Some((id, _, d)) = best else {
        return false;
    };
    game.draimhorizons_send_carried();
    if game.remote_attack_entity(id as i32, d) {
        game.swing_hand(Hand::Main, SwingAnimation::DEFAULT);
        state(|s| s.hit.push((id, now)));
        true
    } else {
        false
    }
}

fn place(
    game: &mut Game<'_>,
    now: u64,
    me: &Me,
    targets: &[Body],
    everyone: &[Body],
    p: &Params,
) -> bool {
    let eye = me.eye;
    let crystal_slot = hotbar(game, "minecraft:end_crystal");
    let anchor_slots = (komi::on(game, Switch::Anchors) && game.dim != crate::game::Dim::Nether)
        .then(|| hotbar(game, "minecraft:respawn_anchor").zip(hotbar(game, "minecraft:glowstone")))
        .flatten();
    if crystal_slot.is_none() && anchor_slots.is_none() {
        return false;
    }
    let mut bodies: Vec<([f64; 3], [f64; 3])> = everyone.iter().map(|b| body_box(b.feet)).collect();
    bodies.push(body_box(me.feet));
    bodies.extend(
        game.crystals
            .iter()
            .map(|c| crystal_box([c.position.x, c.position.y, c.position.z])),
    );
    let mobs: Vec<([f64; 3], [f64; 3])> = game
        .mobs
        .iter()
        .filter(|m| !m.removed)
        .map(|m| body_box([m.position.x, m.position.y, m.position.z]))
        .collect();
    bodies.extend(mobs);
    let free = |b: ([f64; 3], [f64; 3])| !bodies.iter().any(|o| overlaps(*o, b));
    let near_target =
        |c: [f64; 3], within: f64| targets.iter().any(|t| distance(t.feet, c) <= within);

    let r = PLACE_REACH.ceil() as i32 + 1;
    let base = eye.map(|c| c.floor() as i32);
    let mut crystal: Option<([i32; 3], f64)> = None;
    let mut anchor: Option<([i32; 3], [i32; 3], f64)> = None;
    for x in base[0] - r..=base[0] + r {
        for y in base[1] - r..=base[1] + r {
            for z in base[2] - r..=base[2] + r {
                let pos = [x, y, z];
                let middle = pos.map(|c| f64::from(c) + 0.5);
                if distance(eye, middle) > PLACE_REACH + 1.0 {
                    continue;
                }
                if crystal_slot.is_some() {
                    let top = [middle[0], f64::from(y) + 1.0, middle[2]];
                    let center = top;
                    if distance(eye, top) <= PLACE_REACH
                        && near_target(center, 8.0)
                        && matches!(
                            &*block_name(game, x, y, z),
                            "minecraft:obsidian" | "minecraft:bedrock"
                        )
                        && air(&block_name(game, x, y + 1, z))
                        && free(crystal_space(pos))
                        && let Some(score) = judge(game, CRYSTAL_POWER, center, me, targets, p)
                        && crystal.is_none_or(|c| score > c.1)
                    {
                        crystal = Some((pos, score));
                    }
                }
                if anchor_slots.is_some()
                    && near_target([middle[0], middle[1] - 0.5, middle[2]], 2.5)
                    && air(&block_name(game, x, y, z))
                    && free((pos.map(f64::from), pos.map(|c| f64::from(c) + 1.0)))
                {
                    let support = [
                        [0, -1, 0],
                        [1, 0, 0],
                        [-1, 0, 0],
                        [0, 0, 1],
                        [0, 0, -1],
                        [0, 1, 0],
                    ]
                    .into_iter()
                    .map(|d| [x + d[0], y + d[1], z + d[2]])
                    .find(|n| {
                        solid(game, n[0], n[1], n[2]) && {
                            let face = [0, 1, 2].map(|k| pos[k] - n[k]);
                            let point =
                                [0, 1, 2].map(|k| f64::from(n[k]) + 0.5 + f64::from(face[k]) * 0.5);
                            distance(eye, point) <= PLACE_REACH
                        }
                    });
                    if let Some(support) = support
                        && let Some(score) = judge(game, ANCHOR_POWER, middle, me, targets, p)
                        && anchor.is_none_or(|a| score > a.2)
                    {
                        anchor = Some((pos, support, score));
                    }
                }
            }
        }
    }
    let use_anchor = match (crystal, anchor) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(c), Some(a)) => a.2 > c.1 + 2.0,
    };
    if use_anchor && let (Some((pos, support, _)), Some((anchor_slot, _))) = (anchor, anchor_slots)
    {
        select(game, anchor_slot);
        let face = [0, 1, 2].map(|k| pos[k] - support[k]);
        let placed = use_on(game, support, face);
        state(|s| {
            s.mine.push((pos, now));
            s.anchor = Some(AnchorStep {
                pos,
                stage: Stage::Placed,
                since: now,
            });
        });
        return placed;
    }
    if let (Some((pos, _)), Some(slot)) = (crystal, crystal_slot) {
        select(game, slot);
        state(|s| s.mine.push(([pos[0], pos[1] + 1, pos[2]], now)));
        return use_on(game, pos, [0, 1, 0]);
    }
    false
}

fn anchor_step(game: &mut Game<'_>, now: u64, me: &Me, targets: &[Body], p: &Params) -> bool {
    let Some(step) = state(|s| s.anchor) else {
        return false;
    };
    let there =
        &*block_name(game, step.pos[0], step.pos[1], step.pos[2]) == "minecraft:respawn_anchor";
    let late = now.saturating_sub(step.since) > 40;
    if !there {
        if step.stage == Stage::Charged || now.saturating_sub(step.since) > 10 {
            state(|s| s.anchor = None);
        }
        return false;
    }
    let glowstone = hotbar(game, "minecraft:glowstone");
    match step.stage {
        Stage::Placed => {
            let Some(slot) = glowstone else {
                state(|s| s.anchor = None);
                return false;
            };
            select(game, slot);
            let done = use_on(game, step.pos, [0, 1, 0]);
            state(|s| {
                s.anchor = Some(AnchorStep {
                    stage: Stage::Charged,
                    since: now,
                    ..step
                });
                s.mine.push((step.pos, now));
            });
            done
        }
        Stage::Charged => {
            let center = step.pos.map(|c| f64::from(c) + 0.5);
            let relaxed = Params {
                min_damage: p.min_damage * 0.5,
                ..*p
            };
            if judge(game, ANCHOR_POWER, center, me, targets, &relaxed).is_none() {
                if late {
                    state(|s| s.anchor = None);
                }
                return false;
            }
            let slot = hotbar(game, "minecraft:respawn_anchor").or_else(|| {
                (0..9).find(|&i| {
                    game.inventory
                        .get(i)
                        .and_then(Option::as_ref)
                        .is_none_or(|s| &*s.item != "minecraft:glowstone")
                })
            });
            let Some(slot) = slot else {
                state(|s| s.anchor = None);
                return false;
            };
            select(game, slot);
            let done = use_on(game, step.pos, [0, 1, 0]);
            state(|s| {
                s.anchor = None;
                s.mine.push((step.pos, now));
            });
            done
        }
    }
}
