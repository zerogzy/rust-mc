//! 夜里闻着味来的狼群和狐狸，清早打鸣，老鼠在人家附近冒出来。

use super::*;

impl Farm {
    /// 夜里隔 80 刻，每个玩家看一次。
    pub(super) fn night(&mut self, h: &mut Herd) {
        if !h.players().first().is_some_and(|e| e.night()) {
            return self.raided.clear();
        }
        if h.tick_count() % 80 != 0 || !h.spawning() {
            return;
        }
        for env in h.players().to_vec().iter().filter(|e| e.seen) {
            for (prey, hunter, odds) in [(Kind::Sheep, Kind::Wolf, 0.22), (Kind::Chicken, Kind::Fox, 0.25)] {
                self.raid(h, env, prey, hunter, odds);
            }
        }
    }

    fn raid(&mut self, h: &mut Herd, env: &Env, prey: Kind, hunter: Kind, odds: f32) {
        let near = |m: &&Mob| {
            let d = (m.pos - env.pos).abs();
            m.kind == prey && m.alive() && d.x < 32.5 && d.y < 13.0 && d.z < 32.5 && trusted(m)
        };
        let flock: Vec<DVec3> = h.list().iter().filter(near).map(|m| m.pos).collect();
        if flock.len() < 4 {
            return;
        }
        let center = flock.iter().sum::<DVec3>() / flock.len() as f64;
        let cell = ((center.x.floor() as i32) >> 5, (center.z.floor() as i32) >> 5, hunter);
        if !self.raided.insert(cell) || h.float() >= odds {
            return;
        }
        let about = |m: &Mob| m.kind == hunter && m.alive() && !m.has(flag::TAME) && (m.pos - center).abs().cmplt(DVec3::new(48.0, 12.0, 48.0)).all();
        if h.list().iter().any(about) {
            return;
        }
        let n = if hunter == Kind::Wolf { 2 + h.int(3) } else { 1 };
        let mut howl = None;
        for k in 0..n {
            let Some(p) = lair(h, center, k as f32 * 3.0) else { continue };
            let cold = h.view().climate(p.x, p.z).cold(p.y);
            let id = h.spawn(hunter, foot(p), false, cold);
            if let Some(i) = h.find(id) {
                let m = &mut h.list_mut()[i];
                (m.full, m.order) = (0, Some((center, 1.0)));
            }
            howl.get_or_insert(foot(p));
        }
        if let Some(p) = howl.filter(|_| hunter == Kind::Wolf) {
            let pitch = 0.95 + h.float() * 0.1;
            h.cry(p, "entity.wolf.howl", 2.6, pitch);
        }
    }

    /// 天刚亮：最近的一两只鸡打鸣，笼子里的也算。
    pub(super) fn crow(&mut self, h: &mut Herd) {
        let now = h.tick_count();
        for (_, p) in self.crows.extract_if(.., |c| c.0 <= now).collect::<Vec<_>>() {
            let pitch = 0.95 + h.float() * 0.1;
            h.cry(p, "entity.chicken.crow", 1.5, pitch);
        }
        if h.players().first().is_none_or(|e| e.day > 1000.0) {
            self.crowed = false;
            return;
        }
        if self.crowed || now % 20 != 0 {
            return;
        }
        let hens = h.list().iter().filter(|m| m.kind == Kind::Chicken && m.alive() && !m.baby()).map(|m| m.pos);
        let mut all: Vec<DVec3> = hens.chain(self.cages.iter().map(|p| p.as_dvec3() + 0.5)).filter(|p| h.reach2(*p) <= 2304.0).collect();
        all.sort_by(|a, b| h.reach2(*a).total_cmp(&h.reach2(*b)));
        let Some(&first) = all.first() else { return };
        self.crowed = true;
        self.crows.push((now, first));
        if h.int(2) == 1
            && let Some(p) = all.get(1)
        {
            let late = h.between(30, 60) as u64;
            self.crows.push((now + late, *p));
        }
    }

    /// 老鼠只出在人家附近：箱子、木桶旁边的草地上。
    pub(super) fn infest(&mut self, h: &mut Herd) {
        if !h.spawning() || h.tick_count() % 1200 != 600 || self.homes.is_empty() || h.int(2) == 0 {
            return;
        }
        if h.list().iter().filter(|m| m.kind == rat() && m.alive()).count() >= 4 {
            return;
        }
        let home = self.homes[h.int(self.homes.len() as u32) as usize];
        for _ in 0..1 + h.int(2) {
            let p = home + IVec3::new(h.int(17) as i32 - 8, 0, h.int(17) as i32 - 8);
            if !h.view().loaded(p.x >> 4, p.z >> 4) {
                continue;
            }
            let grass = |q: &IVec3| is(h.block(*q - IVec3::Y), "grass_block") && open(h.block(*q));
            let spot = (-3..=3).map(|k| p + IVec3::Y * k).find(grass);
            if let Some(q) = spot.filter(|q| h.reach2(foot(*q)) > 256.0) {
                h.spawn(rat(), foot(q), false, false);
            }
        }
    }
}

/// 没有碰撞，也没有水。
fn open(id: BlockId) -> bool {
    reg().collision(id).is_empty() && reg().state(id).fluid == 0
}

/// 离羊群 20～32 格、没人看着的一块地。
fn lair(h: &mut Herd, center: DVec3, turn: f32) -> Option<IVec3> {
    for _ in 0..12 {
        let a = (h.float() * std::f32::consts::TAU + turn) as f64;
        let d = 20.0 + h.float() as f64 * 12.0;
        let (x, z) = ((center.x + a.cos() * d).floor() as i32, (center.z + a.sin() * d).floor() as i32);
        if !h.view().loaded(x >> 4, z >> 4) {
            continue;
        }
        let p = IVec3::new(x, h.view().roof(x, z), z);
        let soil = matches!(reg().block(h.block(p - IVec3::Y)).name, "grass_block" | "snow_block" | "coarse_dirt" | "podzol");
        if soil && open(h.block(p)) && open(h.block(p + IVec3::Y)) && h.reach2(foot(p)) >= 256.0 {
            return Some(p);
        }
    }
    None
}
