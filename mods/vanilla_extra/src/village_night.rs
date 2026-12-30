//! 夜里的村子：僵尸穿过村子，和围攻。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/ai/goal/MoveThroughVillageGoal.java、world/entity/ai/village/VillageSiege.java
//! 改动：僵尸不会破门，路上碰着关着的门当走不过去（变更的 debt.md）。

use crate::villager::core::bottom_center;
use modapi::brain::NavPath;
use modapi::combat::Edits;
use modapi::trees::View;
use modapi::{AttachKey, AttachmentType, DVec3, EntitySpawnReason, Flags, GameMode, GoalBehaviour, GoalCtx, IVec3, Kind, LevelTick, Occupancy, Registrar};
use std::sync::{Arc, Mutex, PoisonError};

/// `MoveThroughVillageGoal`
pub struct MoveThroughVillageGoal {
    speed: f32,
    only_at_night: bool,
    distance_to_poi: i32,
    path: Option<NavPath>,
    poi: IVec3,
    visited: Vec<IVec3>,
}

/// `Vec3i.closerToCenterThan`
fn closer_to_center(p: IVec3, to: DVec3, distance: f64) -> bool {
    (p.as_dvec3() + 0.5).distance_squared(to) < distance * distance
}

impl MoveThroughVillageGoal {
    pub fn new(speed: f32, only_at_night: bool, distance_to_poi: i32) -> Self {
        Self { speed, only_at_night, distance_to_poi, path: None, poi: IVec3::ZERO, visited: Vec::new() }
    }

    /// `p` 附近 10 格里有人占着、没去过的那个。
    fn unvisited(&self, c: &GoalCtx, p: IVec3) -> Option<IVec3> {
        let keys = c.poi().village_types();
        c.poi().find(|k| keys.contains(&k), |q| !self.visited.contains(&q), p, 10, Occupancy::IsOccupied)
    }
}

impl GoalBehaviour for MoveThroughVillageGoal {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }

    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        // updateVisited
        if self.visited.len() > 15 {
            self.visited.remove(0);
        }
        if self.only_at_night && c.is_bright_outside() {
            return false;
        }
        let here = c.position().floor().as_ivec3();
        if !c.poi().is_close_to_village(here, 6) {
            return false;
        }
        let land = c.land_random_pos_by(15, 7, |c, p| {
            if !c.poi().is_village(p) {
                return f32::NEG_INFINITY;
            }
            self.unvisited(c, p).map_or(f32::NEG_INFINITY, |q| -q.distance_squared(here) as f32)
        });
        let Some(poi) = land.and_then(|l| self.unvisited(c, l.floor().as_ivec3())) else { return false };
        // 这一刻找路的份额用完了，下次再来
        if !c.can_path() {
            return false;
        }
        self.poi = poi;
        self.path = match c.create_path(poi, 0) {
            Some(p) => Some(p),
            None => c.random_pos_towards(10, 7, bottom_center(poi)).and_then(|p| c.create_path(p.floor().as_ivec3(), 0)),
        };
        let door = self.path.as_ref().and_then(|p| p.nodes().iter().copied().find(|n| c.is_wooden_door(*n + IVec3::Y)));
        if let Some(n) = door {
            self.path = c.create_path(n, 0);
        }
        self.path.is_some()
    }

    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done() && !closer_to_center(self.poi, c.position(), c.mob().width() + self.distance_to_poi as f64)
    }

    fn start(&mut self, c: &mut GoalCtx) {
        if let Some(p) = &self.path {
            c.move_along(p, self.speed);
        }
    }

    fn stop(&mut self, c: &mut GoalCtx) {
        if c.navigation_done() || closer_to_center(self.poi, c.position(), self.distance_to_poi as f64) {
            self.visited.push(self.poi);
        }
    }
}

// ---------------- 围攻 ----------------

/// `VillageSiege`：抽中了的那一夜，往村边放 20 只僵尸。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Siege {
    set_up: bool,
    /// `SIEGE_TONIGHT`
    tonight: bool,
    zombies: i32,
    next: i32,
    spawn: IVec3,
}

/// 一个世界的围攻，不存盘（原版也不存）。
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Sieges {
    #[serde(skip)]
    state: Arc<Mutex<Siege>>,
}

impl Siege {
    fn tick(&mut self, ev: &mut LevelTick) {
        // 规则 `spawn_mobs` 关着时原版根本不走这一段（`ServerChunkCache.tickChunks`），抽中的留着
        if !ev.mobs.world.spawn {
            return;
        }
        if ev.mobs.is_bright_outside() || !ev.mobs.world.spawns_monsters() {
            (self.tonight, self.set_up) = (false, false);
            return;
        }
        // ClockTimeMarkers.ROLL_VILLAGE_SIEGE
        if ev.edits.lv.clock.rem_euclid(24_000) == 18_000 {
            self.tonight = random_int(ev.edits, 10) == 0;
        }
        if !self.tonight {
            return;
        }
        if !self.set_up {
            if !self.try_to_set_up(ev) {
                return;
            }
            self.set_up = true;
        }
        if self.next > 0 {
            self.next -= 1;
            return;
        }
        self.next = 2;
        if self.zombies > 0 {
            self.try_spawn(ev);
            self.zombies -= 1;
        } else {
            self.tonight = false;
        }
    }

    /// `tryToSetupSiege`：第一个在村里的玩家，周围 32 格挑个地方。
    fn try_to_set_up(&mut self, ev: &mut LevelTick) -> bool {
        let mut center = None;
        let (mobs, edits) = (&*ev.mobs, &*ev.edits);
        ev.players.each(&mut |_, p| {
            let at = p.pos.floor().as_ivec3();
            if center.is_none() && p.mode != GameMode::Spectator && mobs.poi.is_village(at) && edits.is_biome(at, "#minecraft:without_zombie_sieges") != Some(true) {
                center = Some(at);
            }
        });
        let Some(center) = center else { return false };
        for _ in 0..10 {
            let angle = random_float(ev.edits) * std::f32::consts::TAU;
            self.spawn = center + IVec3::new((angle.cos() * 32.0).floor() as i32, 0, (angle.sin() * 32.0).floor() as i32);
            if self.find_random_spawn_pos(ev).is_some() {
                (self.next, self.zombies) = (0, 20);
                break;
            }
        }
        true
    }

    fn try_spawn(&self, ev: &mut LevelTick) {
        let (Some(pos), Some(zombie)) = (self.find_random_spawn_pos(ev), zombie()) else { return };
        // 照原版：`finalizeSpawn` 的时候还在原点，区域难度按那里算
        let id = ev.mobs.spawn(zombie, DVec3::ZERO, false, false);
        ev.mobs.finalize_spawn(id, EntitySpawnReason::Event, &mut None);
        let yaw = random_float(ev.edits) * 360.0;
        if let Some(m) = ev.mobs.get_mut(id) {
            (m.pos, m.old) = (pos, pos);
            (m.yaw, m.yaw_o, m.head, m.head_o) = (yaw, yaw, yaw, yaw);
        }
    }

    fn find_random_spawn_pos(&self, ev: &mut LevelTick) -> Option<DVec3> {
        let zombie = zombie()?;
        for _ in 0..10 {
            let x = self.spawn.x + random_int(ev.edits, 16) - 8;
            let z = self.spawn.z + random_int(ev.edits, 16) - 8;
            if !ev.edits.loaded(x >> 4, z >> 4) {
                continue;
            }
            let p = IVec3::new(x, world_surface(ev.edits, x, z), z);
            if ev.mobs.poi.is_village(p) && ev.mobs.check_spawn_rules(&*ev.edits, zombie, p) {
                return Some(bottom_center(p));
            }
        }
        None
    }
}

fn zombie() -> Option<Kind> {
    Kind::named("minecraft:zombie")
}

/// `Heightmap.Types.WORLD_SURFACE`：最高的不是空气的一格上面。
fn world_surface(e: &Edits, x: i32, z: i32) -> i32 {
    let h = e.height();
    (h.min_y()..=h.max_y()).rev().find(|&y| e.get(IVec3::new(x, y, z)) != modapi::AIR).map_or(h.min_y(), |y| y + 1)
}

fn random_float(e: &mut Edits) -> f32 {
    (e.lv.random() >> 8) as f32 / (1 << 24) as f32
}

fn random_int(e: &mut Edits, n: u32) -> i32 {
    (random_float(e) * n as f32) as i32
}

pub fn register(r: &mut Registrar) {
    let sieges: AttachKey<Sieges> = r.attachment("village_siege", AttachmentType::builder(Sieges::default).build());
    r.on_level_tick(move |ev| {
        let s = ev.edits.lv.attachments.get_data(sieges).clone();
        s.state.lock().unwrap_or_else(PoisonError::into_inner).tick(ev);
    });
}
