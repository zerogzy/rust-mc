//! 整格拿走、连里面的东西摆回去，把生物拿出世界、放回来（`Cmd::RemoveBlock`、`SetBlockEntity`、`PlaceBlock`、`RemoveMob`、
//! `AddMob`），还有骑在别的生物身上的跟着走。

use crate::behavior::Hit;
use crate::hooks::{Actor, Cmd};
use crate::level::{BlockEntity, Kind, kind};
use crate::mob::{Mob, Mobs, Tie, bee::Hive};
use crate::place::{Edits, Use};
use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::reg;

/// 动物记着在哪的两种方块：蜂箱（里面的蜜蜂）、喂食器。
fn is_home(k: Kind) -> bool {
    matches!(k, Kind::Beehive | Kind::Feeder)
}

impl Edits<'_> {
    /// `Cmd::RemoveBlock`（mod-interaction-events D9）：整格拿走，照 `removeBlockEntity` 加 `removeBlock(pos, false)`，
    /// 先拿掉方块实体（解开连线、通知比较器），再换成流体留下的方块。不掉东西、不触发破坏和掉落事件，蜂箱里的蜜蜂跟着没了、不惹。
    pub(crate) fn remove_block(&mut self, p: IVec3) {
        let id = self.get(p);
        if let Some(BlockEntity { home: Some(mut h), .. }) = self.lv.entities.remove(&p) {
            for l in std::mem::take(&mut h.links) {
                self.lv.unlink(p, IVec3::from(l));
            }
        }
        self.analog_changed(p);
        let left = self.leftover(id);
        self.set(p, left);
        if is_home(kind(id)) {
            self.lv.mob_cmds.push(Cmd::Homes { pos: p, state: world::AIR, hive: None });
        }
    }

    /// `Cmd::SetBlockEntity`（D9）：照 `setBlockAndUpdate` 加 `BlockEntity.loadStatic` 摆一格。给了内容就装回（开着的人数
    /// 归零）；没给内容而这个状态带方块实体，建一个新的空的（照 setBlock 时 `newBlockEntity`）；状态不带方块实体而给了内容，
    /// 方块照摆、内容丢掉、写一条含位置的警告。
    pub(crate) fn set_block_entity(&mut self, p: IVec3, state: BlockId, inside: Option<&BlockEntity>) {
        let has = crate::level::has_entity_at(state);
        let hive = inside.and_then(|b| b.hive.clone());
        if self.get(p) != state {
            self.set(p, state);
        }
        match inside {
            // 蜂箱的蜜蜂记在 Mobs 里，没有方块实体不算丢
            Some(_) if !has && hive.is_none() => {
                world::log::warn(format!("SetBlockEntity：({},{},{}) 的方块 {} 不带方块实体，给的内容丢掉", p.x, p.y, p.z, reg().block(state).name));
            }
            Some(b) if has => {
                let mut b = BlockEntity { viewers: 0, hive: None, ..b.clone() };
                crate::block_entity::fit(state, &mut b);
                self.lv.restore(p, kind(state), b);
                self.analog_changed(p);
            }
            _ if has => _ = self.entity(p),
            _ => {}
        }
        if crate::furniture::ticks(kind(state)) || matches!(kind(state), Kind::Cage) {
            self.lv.schedule(p, 100, 0, false);
        }
        if is_home(kind(state)) {
            self.lv.mob_cmds.push(Cmd::Homes { pos: p, state, hive });
        }
    }

    /// `Cmd::PlaceBlock`（carryon-logic D3）：`who` 点在 `hit`，把 `state` 放在 `p`，触发放置事件；放上了再装回里面的东西。
    /// 返回放上了没有（事件取消了就没有）。
    pub fn place_with(&mut self, p: IVec3, state: BlockId, inside: Option<&BlockEntity>, hit: &Hit, sneaking: bool, who: &Actor) -> bool {
        let u = Use { pos: hit.pos, face: hit.face, point: hit.point, inside: hit.inside, yaw: who.player.y_rot, pitch: who.player.x_rot, shift: sneaking };
        let Some((q, now)) = self.place_state_as(p, state, u, who) else { return false };
        // 处理器把它换成了别的方块就不动
        if reg().same_block(now, state) {
            self.set_block_entity(q, state, inside);
        }
        true
    }
}

impl Mobs {
    /// 从世界里拿走第 i 只：骑在它身上的下来，拴在它身上的绳子掉地上。它自己身上的绳子留给调用方掉。
    fn take_out(&mut self, i: usize) -> Mob {
        let m = self.list.remove(i);
        for o in self.list.iter_mut() {
            if o.on == m.id {
                o.on = 0;
            }
            if o.leash == Some(Tie::Mob(m.id)) {
                o.leash = None;
                self.out.drop(m.pos, "lead", 1);
            }
        }
        m
    }

    /// 执行处理器交出的生物命令（`lv.mob_cmds`，mod-interaction-events design.md D11）：
    /// 持有 `Mobs` 的一方每刻在生物更新之前调（client 在 `take_census` 旁边，`modtest::Game::tick` 里）。没有命令时什么也不做。
    pub fn run_level_cmds(&mut self, lv: &mut crate::level::Level) {
        if lv.mob_cmds.is_empty() {
            return;
        }
        for c in std::mem::take(&mut lv.mob_cmds) {
            match c {
                // Entity.remove（不是死亡）：不掉战利品、不触发死亡和掉落事件；绳子掉出来（design.md D11）
                Cmd::RemoveMob(id) => {
                    if let Some(i) = self.find(id) {
                        let m = self.take_out(i);
                        if m.leash.is_some() {
                            self.out.drop(m.pos, "lead", 1);
                        }
                    }
                }
                // ServerLevel.addFreshEntity：数据照给的，编号是新的，不触发生物生成事件
                Cmd::AddMob { mob, pos } => {
                    let mut m = (*mob.0).clone();
                    (m.pos, m.old) = (pos, pos);
                    self.add_fresh(m);
                }
                Cmd::Homes { pos, state, hive } => self.home_changed(pos, state, hive),
                // 要用到世界的留给 Mobs::run_effect_cmds（mod-effects-particles design.md D5）
                c => lv.mob_cmds.push(c),
            }
        }
    }

    /// 蜂箱、喂食器被整格拿走或摆上（`Cmd::Homes`）。
    fn home_changed(&mut self, p: IVec3, state: BlockId, hive: Option<Box<Hive>>) {
        self.hives.remove(&p);
        self.feeders.remove(&p);
        match (kind(state), hive) {
            (Kind::Beehive, Some(h)) => _ = self.hives.insert(p, *h),
            (Kind::Beehive, None) => self.add_hive(p),
            (Kind::Feeder, _) => _ = self.feeders.insert(p),
            _ => {}
        }
    }

    /// 骑在别的生物身上的（[`Mob::on`]）跟着最底下那只走。没有的时候什么也不做。
    pub(crate) fn follow(&mut self) {
        for i in 0..self.list.len() {
            let mut at = self.list[i].on;
            if at == 0 {
                continue;
            }
            let (mut high, mut base) = (0.0, None);
            // 最多爬遍全部生物（防着存档里互相骑成一圈）
            for _ in 0..self.list.len() {
                let Some(k) = self.find(at).filter(|&k| self.list[k].alive()) else { break };
                high += self.list[k].height();
                (base, at) = (Some((self.list[k].pos, self.list[k].yaw)), self.list[k].on);
                if at == 0 {
                    break;
                }
            }
            let m = &mut self.list[i];
            match base {
                Some((p, yaw)) => {
                    (m.pos, m.vel, m.fall, m.on_ground) = (p + DVec3::Y * high, DVec3::ZERO, 0.0, true);
                    let turn = (yaw - m.yaw + 180.0).rem_euclid(360.0) - 180.0;
                    m.yaw += turn * 0.3;
                    m.head = m.yaw;
                    (m.stride, m.stride_o) = (0.0, 0.0);
                }
                None => m.on = 0,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::MobSnap;
    use crate::level::Level;
    use crate::mob::{Kind as Beast, bee::Guest};
    use std::collections::HashMap;
    use std::sync::Arc;

    /// 只有这几格方块，别处是空气。
    struct Few(HashMap<IVec3, world::BlockId>);

    impl crate::level::View for Few {
        fn block(&self, p: IVec3) -> world::BlockId {
            self.0.get(&p).copied().unwrap_or(world::AIR)
        }
        fn roof(&self, _: i32, _: i32) -> i32 {
            64
        }
    }

    /// 骑在牛身上的鸡跟着牛走；牛拿走了鸡就下来。
    #[test]
    fn riders_follow() {
        let (mut m, mut lv) = (Mobs::new(3), Level::new(1));
        let p = DVec3::new(0.5, 64.0, 0.5);
        let cow = m.spawn(Beast::Cow, p, false, false);
        let hen = m.spawn(Beast::Chicken, p + DVec3::X, false, false);
        let mut snap = m.list[m.find(hen).unwrap()].clone();
        snap.on = cow;
        lv.mob_cmds.extend([Cmd::RemoveMob(hen), Cmd::AddMob { mob: MobSnap(Arc::new(snap)), pos: p }]);
        m.run_level_cmds(&mut lv);
        m.follow();
        assert_eq!(m.list.len(), 2);
        assert!(m.list[1].on == cow && m.list[1].pos.y > 65.0, "鸡应在牛背上：{}", m.list[1].pos);
        lv.mob_cmds.push(Cmd::RemoveMob(cow));
        m.run_level_cmds(&mut lv);
        assert_eq!(m.list[0].on, 0);
    }

    /// 整格拿走蜂箱：蜜蜂的记录一起没了，不会当成被拆了去惹它们；摆回来蜜蜂还在里面。
    #[test]
    fn hive_moves_with_its_bees() {
        let (mut m, mut lv) = (Mobs::new(3), Level::new(1));
        let (p, q) = (IVec3::new(0, 64, 0), IVec3::new(3, 64, 0));
        let mut hive = Hive::default();
        hive.bees = vec![Guest::default(); 2];
        m.hives.insert(p, hive.clone());
        let id = world::id_of("beehive").unwrap();
        let w = Few(HashMap::from([(p, id)]));
        let inside = BlockEntity { hive: Some(Box::new(hive.clone())), ..Default::default() };
        let mut e = Edits::new(&w, &mut lv);
        e.remove_block(p);
        e.set_block_entity(q, id, Some(&inside));
        assert_eq!((e.get(p), e.get(q)), (world::AIR, id));
        m.run_level_cmds(&mut lv);
        assert_eq!((m.hives.get(&p), m.hives.get(&q)), (None, Some(&hive)));
    }
}
