//! 玩家的身体：放到哪、睡觉、坐骑和椅子、重生、抱着的东西。

use glam::{DVec3, IVec3};
use sim::collide::Blocks;
use sim::player::{GameMode, Keys, Player};

use crate::{Game, Out};
use crate::access::EditWorld;

/// 坐着的地方：哪件家具、屁股在哪、脸朝哪（None = 随便转）。
#[derive(Clone, Copy, Debug)]
pub struct Seat {
    pub pos: IVec3,
    pub at: DVec3,
    pub yaw: Option<f32>,
    /// 坐的是模组自己管的实体（`Did::Ride`）时它的编号。
    pub entity: Option<i32>,
}

impl Game {
    /// 直接放到指定位置（不落地）。
    pub fn place(&mut self, pos: DVec3, y_rot: f32, x_rot: f32) {
        self.player.pos = pos;
        self.player.old_pos = pos;
        self.player.y_rot = y_rot;
        self.player.x_rot = x_rot;
        self.player.y_body_rot = y_rot;
        self.player.y_body_rot_o = y_rot;
        self.spawned = true;
        self.settle = true;
        if self.player.may_fly() {
            self.player.flying = true;
        }
    }

    /// 传送。y = None：等那里的地形下载好，落在地面上（下面是水就找最近的陆地）。
    pub fn teleport(&mut self, x: f64, y: Option<f64>, z: f64) {
        let p = &mut self.player;
        (p.pos, p.delta, p.fall_distance) = (DVec3::new(x, y.unwrap_or(150.0), z), DVec3::ZERO, 0.0);
        p.old_pos = p.pos;
        (self.ride, self.seat, self.search, self.seek) = (None, None, None, None);
        (self.spawned, self.settle) = (y.is_some(), y.is_some());
    }

    /// 被命令传送了，位置已经改好：下来、起床，不再找落脚的地方。
    pub fn moved(&mut self) {
        (self.ride, self.seat, self.sleep, self.search, self.seek) = (None, None, None, None, None);
        (self.spawned, self.settle) = (true, false);
        if let Some(walk) = &mut self.walks {
            walk.moved();
        }
    }

    /// 等重生点、落脚点、脚下的列加载好。返回 false = 还不能跑刻。
    pub fn ready(&mut self, w: &impl Blocks) -> bool {
        if self.respawning && !self.find_bed(w) {
            return false;
        }
        if !self.spawned && let Some(s) = &mut self.seek {
            let Some(at) = s.run(w) else { return false };
            (self.player.pos, self.player.old_pos) = (at, at);
            // 朝向用世界出生点的（`setworldspawn` 给的，默认 0、0）
            let [yaw, pitch] = self.world_spawn_angle;
            let p = &mut self.player;
            (p.y_rot, p.x_rot, p.y_body_rot, p.y_body_rot_o) = (yaw, pitch, yaw, yaw);
            (self.spawned, self.seek) = (true, None);
        }
        if !self.spawned {
            let (x, z) = (self.player.pos.x.floor() as i32, self.player.pos.z.floor() as i32);
            let top = |x, z| w.height().ys().rev().find(|&y| w.solid(x, y, z)).unwrap_or(64);
            // 脚下是水就一圈圈往外找最近的陆地；300 格内都没有就落在水里
            let mut at = None;
            'find: for r in 0..38i32 {
                for k in 0..(8 * r).max(1) {
                    let (side, o) = (k / (2 * r).max(1), k % (2 * r).max(1) - r);
                    let (dx, dz) = match side {
                        0 => (o, -r),
                        1 => (r, o),
                        2 => (-o, r),
                        _ => (-r, -o),
                    };
                    let (x, z) = (x + dx * 8, z + dz * 8);
                    if !w.column_loaded(x, z) {
                        // 视距小的话外圈永远不会加载，等几秒就不等了
                        if r < 12 || self.search.get_or_insert_with(std::time::Instant::now).elapsed().as_secs() < 8 {
                            return false;
                        }
                        break 'find;
                    }
                    let y = top(x, z);
                    if world::reg().state(w.block(x, y + 1, z)).fluid == 0 {
                        at = Some((x, y, z));
                        break 'find;
                    }
                }
            }
            self.search = None;
            let (x, y, z) = at.unwrap_or_else(|| {
                // 落在水面上，不要沉到海底
                let wet = |y: &i32| world::reg().state(w.block(x, *y, z)).fluid != 0;
                (x, w.height().ys().rev().find(wet).unwrap_or(64) - 1, z)
            });
            self.player.pos = DVec3::new(x as f64 + 0.5, y as f64 + 1.0, z as f64 + 0.5);
            self.player.old_pos = self.player.pos;
            self.spawned = true;
        }

        // 脚下的列还没加载时不跑物理（读档开始那几帧），不然会掉下去。
        if !w.open(self.player.pos) && self.player.mode != GameMode::Spectator {
            return false;
        }
        if self.settle && w.column_loaded(self.player.pos.x.floor() as i32, self.player.pos.z.floor() as i32) {
            self.settle = false;
            let p = self.player.pos.floor().as_ivec3();
            if w.solid(p.x, p.y, p.z) && w.solid(p.x, p.y + 1, p.z) {
                let top = w.height().ys().rev().find(|&y| w.solid(p.x, y, p.z)).unwrap_or(p.y);
                self.player.pos.y = top as f64 + 1.0;
                self.player.old_pos = self.player.pos;
            }
        }
        true
    }

    /// 指南针指的地方：世界出生点，没有就是原点。
    pub fn home(&self) -> DVec3 {
        crate::spawn::inside(self.world_spawn.unwrap_or(IVec3::ZERO), &self.lv.border).as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
    }

    /// 去世界出生点，那里加载好了 [`Self::ready`] 再在周围找落脚的地方。没有世界出生点的去原点，照老规则往外找干地。
    pub fn go_to_spawn(&mut self) {
        let at = if self.world_spawn.is_some() { self.home() } else { DVec3::new(0.5, 150.0, 0.5) };
        let radius = self.lv.game_rules.get(sim::gamerules::Rule::RESPAWN_RADIUS);
        self.seek = self.world_spawn.map(|p| {
            let random = self.lv.int(i32::MAX);
            crate::spawn::Search::inside(p, random, radius, &self.lv.border)
        });
        (self.player.pos, self.player.old_pos, self.spawned) = (at, at, false);
    }

    /// 床边站得下就去床边；床没了就回出生点。返回 false = 还没加载好。
    pub fn find_bed(&mut self, w: &impl Blocks) -> bool {
        if let Some((head, yaw)) = self.spawn {
            if !w.column_loaded(head.x, head.z) {
                return false;
            }
            let bed = sim::level::kind(w.block(head.x, head.y, head.z)) == sim::level::Kind::Bed;
            // ServerPlayer.findRespawnAndUseSpawnBlock：先当床试；`spawnpoint` 定的不用是床，那一格和上面一格站得进人就行
            let free = |y: i32| {
                let s = world::blocks::reg().state(w.block(head.x, y, head.z));
                !s.flag(world::blocks::flag::BLOCKS_MOTION) && s.fluid == 0
            };
            let forced = self.spawn_forced.filter(|_| free(head.y) && free(head.y + 1));
            match (bed.then(|| bed_side(w, head, yaw)).flatten(), forced) {
                (Some(out), _) => {
                    self.stand_by(head, out);
                    self.spawned = true;
                }
                (None, Some(pitch)) => {
                    let at = head.as_dvec3() + DVec3::new(0.5, 0.1, 0.5);
                    let p = &mut self.player;
                    (p.pos, p.old_pos, p.y_rot, p.x_rot) = (at, at, yaw, pitch);
                    self.spawned = true;
                }
                (None, None) => {
                    self.spawn = None;
                    self.spawn_forced = None;
                    self.out.push(Out::Say("block.minecraft.spawn.not_valid", Vec::new()));
                    self.go_to_spawn();
                }
            }
        }
        self.respawning = false;
        true
    }

    /// 点了床（ServerPlayer.startSleepInBed）。
    pub fn lie_down(&mut self, head: IVec3, w: &impl Blocks) {
        // 别人躺着（原版看床的 occupied，BedBlock.useWithoutItem）
        if self.others.iter().any(|o| o.present && o.sleep.is_some_and(|s| s.0 == head)) {
            self.out.push(Out::Say("block.minecraft.bed.occupied", Vec::new()));
            return;
        }
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        let id = get(head);
        let r = world::blocks::reg();
        let foot = head - sim::place::vec(sim::place::facing_of(id));
        let p = self.player.pos;
        let near = |b: IVec3| (p.x - b.x as f64 - 0.5).abs() <= 3.0 && (p.y - b.y as f64).abs() <= 2.0 && (p.z - b.z as f64 - 0.5).abs() <= 3.0;
        if !near(head) && !near(foot) {
            self.out.push(Out::Say("block.minecraft.bed.too_far_away", Vec::new()));
            return;
        }
        if sim::uses::bed_blocked(&get, head) {
            self.out.push(Out::Say("block.minecraft.bed.obstructed", Vec::new()));
            return;
        }
        let sets = r.block(id).name != "straw_bed";
        let set = sets && self.spawn.map(|s| s.0) != Some(head);
        if sets {
            // 位置没变也换成新的、不强制的，只是不提示（`ServerPlayer.setRespawnPosition`）
            self.spawn = Some((head, self.player.y_rot));
            self.spawn_forced = None;
        }
        if set {
            self.out.push(Out::Say("block.minecraft.set_spawn", Vec::new()));
        }
        if !self.lv.is_night() {
            if !set {
                self.out.push(Out::Say("block.minecraft.bed.no_sleep", Vec::new()));
            }
            return;
        }
        self.sleep = Some((head, 0));
        self.sleep_timer = 0;
        self.player.flying = false;
        self.player.sprinting = false;
        self.player.pos = head.as_dvec3() + DVec3::new(0.5, 0.6875, 0.5);
        self.player.old_pos = self.player.pos;
        self.player.fall_distance = 0.0;
    }

    pub fn sleep_tick(&mut self, w: &mut impl EditWorld) {
        match &mut self.sleep {
            Some((head, n)) => {
                *n += 1;
                self.sleep_timer = (*n).min(100);
                let (head, n) = (*head, *n);
                let gone = sim::level::kind(w.block(head.x, head.y, head.z)) != sim::level::Kind::Bed;
                let rules = &self.lv.game_rules;
                let (weather, time) = (rules.on(sim::gamerules::Rule::ADVANCE_WEATHER), rules.on(sim::gamerules::Rule::ADVANCE_TIME));
                // 几个人一起睡的，天气只算一次：到早上最后一个醒的清，快进由编号最大的那个做
                let waking = self.others.iter().any(|o| o.morning && o.sleep.is_some());
                let first = self.others.iter().all(|o| !o.present || o.sleep.is_none() || o.id < self.id);
                let cx = self.time_ctx();
                let service = self.lv.hooks.time_service();
                if std::mem::take(&mut self.morning) {
                    // 规则 `advance_weather` 关着时天气不清，本来没下雨也不清（`ServerLevel.tick`）
                    let clear = weather && !waking && (service.always_clears_weather() || self.lv.weather.is_raining());
                    if let Some(s) = service.wake_message() {
                        self.out.push(Out::Say(s, Vec::new()));
                    }
                    if clear {
                        self.lv.weather.reset();
                    }
                    self.wake(w);
                } else if gone {
                    self.wake(w);
                } else if n > 1 && first && weather && time && cx.sleeping {
                    let more = service.weather_ticks(&cx);
                    if more > 0 {
                        self.lv.weather.pass(more);
                    }
                }
            }
            None if self.sleep_timer > 0 => {
                self.sleep_timer = self.sleep_timer.max(100) + 1;
                if self.sleep_timer >= 110 {
                    self.sleep_timer = 0;
                }
            }
            None => {}
        }
    }

    /// 起床：站到床边，面朝床。
    pub fn wake(&mut self, w: &mut impl EditWorld) {
        let Some((head, _)) = self.sleep.take() else { return };
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        let id = get(head);
        if sim::level::kind(id) != sim::level::Kind::Bed {
            return;
        }
        let out = bed_side(w, head, self.player.y_rot).unwrap_or(head.as_dvec3() + DVec3::new(0.5, 1.1, 0.5));
        self.stand_by(head, out);
        // 草床只能睡一次
        if world::blocks::reg().block(id).name == "straw_bed" {
            crate::access::edit(w, &mut self.lv, |e| e.destroy(head, id, None, false));
        }
    }

    /// 站到 out，面朝床。
    fn stand_by(&mut self, head: IVec3, out: DVec3) {
        let d = head.as_dvec3() + 0.5 - out;
        let p = &mut self.player;
        (p.pos, p.old_pos) = (out, out);
        (p.y_rot, p.x_rot) = ((d.z.atan2(d.x).to_degrees() - 90.0) as f32, 0.0);
    }

    /// 死亡界面点了重生：换一副新身体，等重生点加载好再站过去（PlayerList.respawn）。
    pub fn respawn(&mut self) {
        let at = self.spawn.map_or(DVec3::new(0.5, 150.0, 0.5), |(p, _)| p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5));
        // 延后给旧身体的命令不给新身体（mod-effects-particles D6）
        self.lv.forget_player_cmds();
        // 附件只留标了 copyOnDeath 的（design.md D7）
        let mut keep = std::mem::take(&mut self.player.attachments);
        // 重生事件（mod-interaction-events D6）：筛之前留一份旧位置和旧附件，下一刻 life_tick 触发 PlayerClone
        if self.lv.hooks.has::<sim::hooks::PlayerClone>() {
            self.life.respawned(self.player.pos, keep.clone());
        }
        keep.on_death();
        let spectator = self.player.mode == sim::player::GameMode::Spectator;
        let previous_mode = self.player.previous_mode;
        let attrs = self.player.vitals.attrs.after_death();
        let xp = std::mem::take(&mut self.player.xp);
        self.player = Player::new(at, self.player.mode);
        self.player.previous_mode = previous_mode;
        self.player.attachments = keep;
        self.player.vitals.attrs = attrs;
        self.player.vitals.health = self.player.vitals.max_health();
        // 不保留物品栏：新玩家是新的物品栏，全空、选中第 0 格，死着期间进去的东西也没了；
        // 旁观者和规则 `keep_inventory` 开着时整份留着（26.3 `ServerPlayer.restoreFrom`，vanilla-parity design.md D3）
        let keep_inventory = self.lv.game_rules.on(sim::gamerules::Rule::KEEP_INVENTORY);
        if spectator || keep_inventory {
            self.player.xp = xp.for_new_body();
        }
        let inv = &mut self.inv;
        if !spectator && !keep_inventory {
            for s in inv.items.iter_mut().chain(&mut inv.armor).chain([&mut inv.offhand, &mut inv.carried]).chain(&mut inv.craft).chain(&mut inv.curios.slots) {
                *s = None;
            }
            inv.selected = 0;
        }
        inv.death_dropped = false;
        (self.sleep, self.sleep_timer, self.ride, self.seat) = (None, 0, None, None);
        (self.spawned, self.respawning) = (false, true);
        if self.spawn.is_none() {
            self.go_to_spawn();
        }
    }

    /// 骑着：移动键给坐骑，`jump` = 这一刻松开空格跳多高，潜行下来。
    pub fn steer(&mut self, k: Keys, jump: f32) {
        let Some(id) = self.ride else { return };
        let rod = self.holds_rod();
        let axis = |a: bool, b: bool| a as i32 as f32 - b as i32 as f32;
        if k.shift || !self.player.alive() || !self.mobs.steer(id, self.player.y_rot, axis(k.left, k.right), axis(k.forward, k.backward), jump, rod) {
            self.get_off(id);
        }
    }

    /// 下来站在旁边，别卡在坐骑身体里。
    pub(crate) fn get_off(&mut self, id: u32) {
        self.ride = None;
        if let Some(m) = self.mobs.get(id) {
            let a = (self.player.y_rot as f64).to_radians();
            let side = DVec3::new(a.cos(), 0.0, a.sin()) * (m.width() / 2.0 + 0.4);
            self.player.pos = m.pos + side + DVec3::Y * 0.1;
            self.player.old_pos = self.player.pos;
        }
    }

    /// 坐着：潜行、椅子没了就起来，站到前面或者旁边。
    pub fn sit_tick(&mut self, w: &impl EditWorld, shift: bool) {
        let Some(s) = self.seat else { return };
        if s.entity.is_some() {
            return self.vehicle_sit(s, shift);
        }
        use sim::level::{Kind, kind};
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        let there = matches!(kind(get(s.pos)), Kind::Chair | Kind::Stool | Kind::Sofa | Kind::Toilet | Kind::KcStool | Kind::KcBench | Kind::KcChair | Kind::KcTrash);
        if there && !shift && self.player.alive() && self.sleep.is_none() && self.ride.is_none() {
            return;
        }
        self.seat = None;
        if self.sleep.is_some() || self.ride.is_some() {
            return;
        }
        let front = sim::place::from_yaw(s.yaw.unwrap_or(self.player.y_rot));
        let fits = |p: DVec3| sim::collide::no_collision(w, &sim::Aabb::at_feet(p, 0.6, 1.8), Default::default());
        let out = sim::furniture::stand_up(&get, s.pos, front, &fits);
        self.player.pos = out.unwrap_or(s.pos.as_dvec3() + DVec3::new(0.5, 1.01, 0.5));
        self.player.old_pos = self.player.pos;
    }

    /// 每刻：死了，或者执行过 `/carryon place`，就把抱着的东西放下。
    pub fn carry_tick(&mut self, w: &mut impl EditWorld) {
        if std::mem::take(&mut self.inv.carry_place) || !self.player.alive() {
            self.drop_carry(w);
        }
    }

    /// 抱着的东西放在最近的空地上（Carry On 的 `PlacementHandler.placeCarried`，死亡和指令都走这里）。
    /// 没有空地就掉成物品（`dropAsItem`）：方块一个，里面的东西各自掉出来。
    fn drop_carry(&mut self, w: &mut impl EditWorld) {
        use sim::haul::Load;
        let Some(load) = self.inv.carry.take() else { return };
        match *load {
            Load::Beast(m) => _ = self.mobs.set_beast(*m, self.player.pos),
            Load::Block { id, inside, hive } => {
                let c = self.player.pos.floor().as_ivec3();
                let free = |q: IVec3| {
                    let id = w.block(q.x, q.y, q.z);
                    let s = world::blocks::reg().state(id);
                    (id == world::AIR || s.flag(world::blocks::flag::REPLACEABLE)) && s.fluid == 0
                };
                let mut near: Vec<IVec3> = (-3..=3).flat_map(|x| (-3..=3).flat_map(move |y| (-3..=3).map(move |z| IVec3::new(x, y, z)))).collect();
                near.sort_by_key(|d| d.length_squared());
                // getDeathPlacementPos：放上去站得住，也不和玩家、生物重叠（isUnobstructed）
                let bodies: Vec<sim::Aabb> = self.mobs.list.iter().filter(|m| m.alive()).map(|m| m.bbox()).chain([self.player.bbox()]).collect();
                let clear = |q: IVec3| {
                    sim::collide::solid_boxes(id).iter().all(|b| {
                        let at = |i: usize| q.as_dvec3() + DVec3::new(b[i] as f64, b[i + 1] as f64, b[i + 2] as f64);
                        let part = sim::Aabb { min: at(0), max: at(3) };
                        !bodies.iter().any(|a| a.intersects(&part))
                    })
                };
                let spots: Vec<IVec3> = near.into_iter().map(|d| c + d).filter(|&q| free(q) && clear(q)).collect();
                let Some(q) = crate::access::edit(w, &mut self.lv, |e| spots.into_iter().find(|&q| e.survives(id, q))) else {
                    let block = world::blocks::reg().item_id(id).map(|i| sim::item::Stack::new(i, 1));
                    let inside = inside.into_iter().flat_map(|b| b.items).flatten();
                    self.lv.events.extend(block.into_iter().chain(inside).map(|stack| sim::level::Event::Pop { pos: c, stack }));
                    return;
                };
                crate::access::edit(w, &mut self.lv, |e| e.set_load(q, id, &inside));
                match hive {
                    Some(h) => _ = self.mobs.hives.insert(q, h),
                    None if sim::level::kind(id) == sim::level::Kind::Beehive => self.mobs.add_hive(q),
                    None => {}
                }
                if sim::level::kind(id) == sim::level::Kind::Feeder {
                    self.mobs.feeders.insert(q);
                }
            }
        }
    }
}

/// 床边能站的地方。
fn bed_side(w: &impl Blocks, head: IVec3, yaw: f32) -> Option<DVec3> {
    let get = |p: IVec3| w.block(p.x, p.y, p.z);
    let fits = |p: DVec3| sim::collide::no_collision(w, &sim::Aabb::at_feet(p, 0.6, 1.8), Default::default());
    sim::uses::bed_exit(&get, head, yaw, &fits)
}
