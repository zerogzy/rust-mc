//! 天气：什么时候下雨打雷、积雪、结冰、接雨水、闪电（原版 ServerLevel.advanceWeatherCycle / tickPrecipitation / tickThunder、LightningBolt）。

use crate::gamerules::Rule;
use crate::level::{Event, Kind, Level, View, kind, roll, roll_int};
use crate::place::{DOWN, Edits, HORIZONTAL, UP, base, facing_of, named, num, vec, withb, with};
use crate::rules::rules;
use glam::{DVec3, IVec3};
use world::blocks::reg;
use world::{AIR, BlockId};

/// 避雷针能管多远。
const ROD_RANGE: f64 = 128.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub raining: bool,
    pub thundering: bool,
    /// 还有几刻换（0 = 还没抽）。
    pub rain_time: i32,
    pub thunder_time: i32,
    /// 渐变到哪了 0..1，以及上一刻。
    pub rain: f32,
    pub thunder: f32,
    pub old: [f32; 2],
    /// 闪电照亮天空还剩几刻。
    pub flash: i32,
    /// 地上湿了多少 0..1（光影用；下雨几秒湿透，停了慢慢干）。
    pub wet: f32,
}

impl Default for Weather {
    fn default() -> Self {
        Self { raining: false, thundering: false, rain_time: 0, thunder_time: 0, rain: 0.0, thunder: 0.0, old: [0.0; 2], flash: 0, wet: 0.0 }
    }
}

impl Weather {
    /// Level.isRaining / isThundering。
    pub fn is_raining(&self) -> bool {
        self.rain > 0.2
    }
    pub fn is_thundering(&self) -> bool {
        self.rain * self.thunder > 0.9
    }
    /// (雨, 雷) 的强度，帧内插值。雷已经乘过雨。
    pub fn levels(&self, pt: f32) -> [f32; 2] {
        let r = self.old[0] + (self.rain - self.old[0]) * pt;
        [r, r * (self.old[1] + (self.thunder - self.old[1]) * pt)]
    }
    /// 直接定成晴 / 雨 / 雷雨（0 / 1 / 2），时长照抽。
    pub fn set(&mut self, what: u8, lasts: i32) {
        (self.raining, self.thundering) = (what > 0, what > 1);
        (self.rain_time, self.thunder_time) = (lasts, lasts);
    }
    /// 地面这一刻湿一点或者干一点。
    pub fn soak(&mut self) {
        self.wet = (self.wet + if self.is_raining() { 0.01 * self.rain } else { -0.002 }).clamp(0.0, 1.0);
    }
    /// 换几个世界共用的那几个：在不在下、还剩多久（`WeatherData`）。强弱、闪电、地面湿度每个世界自己的。
    pub(crate) fn pass_shared(&mut self, to: &mut Weather) {
        use std::mem::swap;
        swap(&mut self.raining, &mut to.raining);
        swap(&mut self.thundering, &mut to.thundering);
        swap(&mut self.rain_time, &mut to.rain_time);
        swap(&mut self.thunder_time, &mut to.thunder_time);
    }

    /// 睡着时天气也跟着快进（WeatherSleepEffect）。
    pub fn pass(&mut self, ticks: i32) {
        for t in [&mut self.rain_time, &mut self.thunder_time] {
            if *t > 0 {
                *t = (*t - ticks).max(1);
            }
        }
    }
    /// 一觉睡到天亮：雨停。
    pub fn reset(&mut self) {
        self.set(0, 0);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bolt {
    /// 劈中的那格底面中心。
    pub pos: DVec3,
    pub seed: u64,
    life: i32,
    flashes: i32,
    /// setVisualOnly：不点火、不劈东西。
    pub visual: bool,
}

impl Bolt {
    /// 联机的副本：只用来画，不走。
    pub fn replica(pos: DVec3, seed: u64) -> Bolt {
        Bolt { pos, seed, life: 0, flashes: 0, visual: true }
    }
}

impl Level {
    fn between(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.int(hi - lo + 1)
    }

    /// 这个世界有没有天气（`Level.canHaveWeather`）：有天空、没有顶盖、不是末地。
    pub fn can_have_weather(&self) -> bool {
        self.kind.has_skylight && !self.kind.has_ceiling && self.dimension.as_str() != "minecraft:the_end"
    }

    /// 开世界时按共用的天气设本地强度（`ServerLevel.prepareWeather`）。
    pub fn prepare_weather(&mut self, raining: bool, thundering: bool) {
        let rain = self.can_have_weather() && raining;
        let w = &mut self.weather;
        w.rain = rain as u8 as f32;
        w.thunder = (rain && thundering) as u8 as f32;
        w.wet = w.rain;
        w.old = [w.rain, w.thunder];
    }

    /// ServerLevel.advanceWeatherCycle。没有天气的世界什么都不动；倒计时是共用的，每个有天气的世界各走一次。
    pub(crate) fn advance_weather(&mut self) {
        if !self.can_have_weather() {
            return;
        }
        let mut w = self.weather.clone();
        // 规则 `advance_weather` 关着时倒计时不走，雨和雷的强弱照样往现在的天气靠
        let advance = self.game_rules.on(Rule::ADVANCE_WEATHER);
        if !advance {
        } else if w.thunder_time > 0 {
            w.thunder_time -= 1;
            if w.thunder_time == 0 {
                w.thundering = !w.thundering;
            }
        } else {
            w.thunder_time = if w.thundering { self.between(3600, 15600) } else { self.between(12000, 180000) };
        }
        if !advance {
        } else if w.rain_time > 0 {
            w.rain_time -= 1;
            if w.rain_time == 0 {
                w.raining = !w.raining;
            }
        } else {
            w.rain_time = if w.raining { self.between(12000, 24000) } else { self.between(12000, 180000) };
        }
        w.old = [w.rain, w.thunder];
        let go = |v: f32, on: bool| (v + if on { 0.01 } else { -0.01 }).clamp(0.0, 1.0);
        w.thunder = go(w.thunder, w.thundering);
        w.rain = go(w.rain, w.raining);
        w.flash = (w.flash - 1).max(0);
        w.soak();
        self.weather = w;
    }

    /// 天黑（含天气）之前的天空光等级 → 下雨打雷以后（WeatherAttributes 的 SKY_LIGHT_LEVEL）。
    pub(crate) fn dim(&self, level: f32) -> f32 {
        let [rain, thunder] = self.weather.levels(1.0);
        let k = (rain - thunder).max(0.0) * 0.3125 + thunder * 0.52734375;
        level + (4.0 - level) * k
    }
}

/// 这一格在淋雨（Level.isRainingAt）。`open` = 这一列露天的最低 y。
pub fn rained(weather: &Weather, climate: world::climate::Climate, roof: i32, y: i32) -> bool {
    weather.is_raining() && roof <= y && climate.rain && !climate.cold(y)
}

/// 降水只读世界就能说准的那些（[`Edits::sweep`] 看的那一步用）。
struct Sky<'a> {
    world: &'a dyn View,
    height: world::LevelHeight,
    raining: bool,
    /// 雪最多几层。
    max: u32,
}

impl Sky<'_> {
    /// [`Edits::precipitate`] 在这里肯定什么也不做，也不用随机数。水、炼药锅、能积雪的一律说不准，交给它。
    fn still(&self, at: IVec3) -> bool {
        let top = at.with_y(self.world.roof(at.x, at.z));
        if top.y <= self.height.min_y() || top.y >= self.height.end() {
            return true;
        }
        let below = top + vec(DOWN);
        let c = self.world.climate(at.x, at.z);
        let falls = self.raining && c.rain;
        if !c.cold(below.y) && !falls {
            return true;
        }
        let k = kind(self.world.block(below));
        if c.cold(below.y) && k == Kind::Liquid || falls && k == Kind::Cauldron {
            return false;
        }
        if !falls || self.max == 0 || !c.cold(top.y) {
            return true;
        }
        let now = self.world.block(top);
        now != AIR && !(named(now, "snow") && num(now, "layers") < self.max)
    }
}

impl Edits<'_> {
    pub(crate) fn raining_at(&self, p: IVec3) -> bool {
        self.lv.weather.is_raining() && rained(&self.lv.weather, self.world.climate(p.x, p.z), self.world.roof(p.x, p.z), p.y)
    }

    /// FireBlock.isNearRain。
    pub(crate) fn near_rain(&self, p: IVec3) -> bool {
        self.lv.weather.is_raining() && (self.raining_at(p) || HORIZONTAL.iter().any(|&d| self.raining_at(p + vec(d))))
    }

    /// 每个区块：积雪、结冰、接雨水，打雷时偶尔劈一下。
    pub(crate) fn precipitation(&mut self, centers: &[IVec3], radius: i32) {
        let thunder = self.lv.weather.is_thundering() && self.lv.weather.is_raining();
        let speed = self.lv.game_rules.get(Rule::RANDOM_TICK_SPEED);
        // 这一列挑哪一格、结冰积雪几次
        let pick = move |(x, z): (i32, i32), dice: &mut u64| {
            let r = roll(dice);
            let at = IVec3::new(x * 16 + (r & 15) as i32, 0, z * 16 + (r >> 4 & 15) as i32);
            // 原版一刻 `random_tick_speed` 次、每次 1/48；默认的 3 次合成一次 1/16
            let hits = if speed == 3 { (r >> 8 & 15 == 0) as usize } else { (0..speed).filter(|_| roll_int(dice, 48) == 0).count() };
            (at, hits)
        };
        let sky = Sky { world: self.world, height: self.height, raining: self.lv.weather.is_raining(), max: self.snow_limit() };
        let idle = |k, _: (), mut dice: u64, deep: bool| {
            let (at, hits) = pick(k, &mut dice);
            (hits == 0 || deep && sky.still(at)) && !(thunder && roll_int(&mut dice, 100_000) == 0)
        };
        self.sweep(&self.route(centers, radius), |_| Some(()), idle, |e, k, _| {
            let (at, hits) = pick(k, e.lv.dice());
            let loaded = e.world.loaded(k.0, k.1);
            if loaded {
                (0..hits).for_each(|_| e.precipitate(at));
            }
            if thunder && e.int(100_000) == 0 && loaded {
                let p = e.lightning_target(at);
                if e.raining_at(p) {
                    e.lv.strike(p);
                }
            }
        });
    }

    /// 规则 `max_snow_accumulation_height`：0 不积雪，大于 1 时雪一层层加到这么高。
    fn snow_limit(&self) -> u32 {
        self.lv.game_rules.get(Rule::MAX_SNOW_ACCUMULATION_HEIGHT).min(8) as u32
    }

    fn precipitate(&mut self, at: IVec3) {
        let top = at.with_y(self.world.roof(at.x, at.z));
        if top.y <= self.height.min_y() || top.y >= self.height.end() {
            return;
        }
        let below = top + vec(DOWN);
        let c = self.world.climate(at.x, at.z);
        // 不冷又没下雨，下面哪一样都做不成，不用去读方块
        if !c.cold(below.y) && !(self.lv.weather.is_raining() && c.rain) {
            return;
        }
        let id = self.get(below);
        // Biome.shouldFreeze：水边先冻
        if c.cold(below.y) && kind(id) == Kind::Liquid && reg().state(id).fluid_amount() == 8 && self.water_at(below) && num(id, "level") == 0 {
            let edge = HORIZONTAL.iter().any(|&d| !self.water_at(below + vec(d)));
            if edge && self.world.light(below)[1] < 10 {
                self.set(below, base("ice"));
            }
        }
        if !self.lv.weather.is_raining() || !c.rain {
            return;
        }
        let snow = base("snow");
        let max = self.snow_limit();
        let now = self.get(top);
        if max > 0 && c.cold(top.y) && self.world.light(top)[1] < 10 {
            if named(now, "snow") {
                let layers = num(now, "layers");
                if layers < max {
                    self.set(top, with(now, "layers", &(layers + 1).to_string()));
                }
            } else if now == AIR && self.survives(snow, top) {
                self.set(top, snow);
            }
        }
        // CauldronBlock / LayeredCauldronBlock.handlePrecipitation
        let id = self.get(below);
        if kind(id) == Kind::Cauldron {
            let (full, odds) = if c.cold(below.y) { ("powder_snow_cauldron", 0.1) } else { ("water_cauldron", 0.05) };
            if self.float() < odds {
                if named(id, "cauldron") {
                    self.set(below, base(full));
                } else if named(id, full) && num(id, "level") < 3 {
                    let n = num(id, "level") + 1;
                    self.set(below, with(id, "level", if n == 2 { "2" } else { "3" }));
                }
            }
        }
    }

    /// ServerLevel.findLightningTargetAround：128 格内的避雷针优先，然后是附近露天的活物。
    fn lightning_target(&mut self, at: IVec3) -> IVec3 {
        let top = at.with_y(self.world.roof(at.x, at.z));
        let rods: Vec<IVec3> = self.lv.rods.iter().copied().filter(|r| (*r - top).as_dvec3().length() <= ROD_RANGE && self.loaded_at(*r)).collect();
        let mut best: Option<IVec3> = None;
        for r in rods {
            if kind(self.get(r)) != Kind::Rod {
                self.lv.rods.remove(&r);
            } else if self.world.roof(r.x, r.z) == r.y + 1 && best.is_none_or(|b| (r - top).length_squared() < (b - top).length_squared()) {
                best = Some(r);
            }
        }
        if let Some(r) = best {
            return r + vec(UP);
        }
        let near = |b: &crate::level::Body| {
            let c = (b.bbox.min + b.bbox.max) / 2.0;
            let d = (c - top.as_dvec3() - 0.5).abs();
            b.living && d.x < 3.8 && d.z < 3.8 && b.bbox.max.y > top.y as f64 - 3.0 && self.world.roof(c.x.floor() as i32, c.z.floor() as i32) <= b.bbox.min.y.ceil() as i32
        };
        match self.lv.bodies.iter().find(|b| near(b)) {
            Some(b) => {
                let c = (b.bbox.min + b.bbox.max) / 2.0;
                c.with_y(b.bbox.min.y).floor().as_ivec3()
            }
            None => top,
        }
    }

    /// LightningBolt.tick。
    pub(crate) fn tick_bolts(&mut self) {
        let mut bolts = std::mem::take(&mut self.lv.bolts);
        bolts.retain_mut(|b| {
            if b.life == 2 {
                let (p, q) = (0.8 + self.float() * 0.2, 0.5 + self.float() * 0.2);
                for (name, volume, pitch) in [("thunder", 10000.0, p), ("impact", 2.0, q)] {
                    self.lv.events.push(Event::Sound { pos: b.pos, name: format!("entity.lightning_bolt.{name}"), volume, pitch });
                }
                if !b.visual {
                    self.bolt_fire(b.pos, 4);
                }
                self.bolt_hit((b.pos - DVec3::Y * 1.0e-6).floor().as_ivec3());
            }
            b.life -= 1;
            if b.life < 0 {
                if b.flashes == 0 {
                    return false;
                }
                if b.life < -self.int(10) {
                    b.flashes -= 1;
                    b.life = 1;
                    b.seed = self.lv.random() as u64;
                    if !b.visual {
                        self.bolt_fire(b.pos, 0);
                    }
                }
            }
            if b.life >= 0 {
                self.lv.weather.flash = 2;
            }
            if b.life >= 0 && !b.visual {
                let near = |p: DVec3, h: f64| (p.x - b.pos.x).abs() < 3.3 && (p.z - b.pos.z).abs() < 3.3 && p.y + h > b.pos.y - 3.0 && p.y < b.pos.y + 9.0;
                for l in &mut self.lv.loose {
                    if near(l.pos, 0.25) {
                        l.stack = None;
                    }
                }
                for o in self.lv.orbs.iter_mut().filter(|o| near(o.pos, crate::orb::SIZE)) {
                    let p = o.pos.floor().as_ivec3();
                    if !self.world.loaded(p.x >> 4, p.z >> 4) {
                        continue;
                    }
                    o.hurt(5.0);
                }
                self.lv.orbs.retain(crate::orb::Orb::here);
                for i in 0..self.lv.bodies.len() {
                    let c = self.lv.bodies[i].bbox;
                    if near((c.min + c.max).with_y(0.0) / 2.0 + DVec3::Y * c.min.y, c.max.y - c.min.y) {
                        self.lv.events.push(Event::Zap { body: i });
                    }
                }
            }
            true
        });
        bolts.append(&mut self.lv.bolts);
        self.lv.bolts = bolts;
        self.flush();
    }

    fn bolt_fire(&mut self, at: DVec3, extra: i32) {
        let p = at.floor().as_ivec3();
        let light = |e: &mut Self, q: IVec3| {
            if e.get(q) == AIR && e.fire_ok(q) {
                let s = e.fire_state(q, 0);
                e.set(q, s);
            }
        };
        light(self, p);
        for _ in 0..extra {
            let q = p + IVec3::new(self.int(3) - 1, self.int(3) - 1, self.int(3) - 1);
            light(self, q);
        }
    }

    /// 劈中的那格：避雷针通电，铜擦干净。
    fn bolt_hit(&mut self, p: IVec3) {
        let id = self.get(p);
        let mut struck = p;
        if kind(id) == Kind::Rod {
            self.set(p, withb(id, "powered", true));
            self.lv.schedule(p, 8, 0, false);
            self.lv.puff("spark", p.as_dvec3() + 0.5, DVec3::splat(0.5), 12);
            struck = p - vec(facing_of(id));
        }
        let before = |e: &Self, q: IVec3| -> Option<BlockId> {
            let n = reg().block(e.get(q)).name;
            rules().axe.get(n).filter(|a| !n.starts_with("waxed_") && a.1 == "item.axe.scrape").map(|a| base(&a.0))
        };
        let id = self.get(struck);
        if !reg().block(id).name.contains("copper") && kind(id) != Kind::Rod {
            return;
        }
        while let Some(to) = before(self, struck) {
            let id = self.get(struck);
            self.swap_block(struck, id, to);
        }
        for _ in 0..self.int(3) + 3 {
            let mut at = struck;
            for _ in 0..self.int(8) + 1 {
                let next = (0..10).find_map(|_| {
                    let q = at + IVec3::new(self.int(3) - 1, self.int(3) - 1, self.int(3) - 1);
                    reg().block(self.get(q)).class.starts_with("Weathering").then_some(q)
                });
                let Some(q) = next else { break };
                if let Some(to) = before(self, q) {
                    let id = self.get(q);
                    self.swap_block(q, id, to);
                }
                self.lv.puff("spark", q.as_dvec3() + 0.5, DVec3::splat(0.6), 8);
                at = q;
            }
        }
    }
}

impl Level {
    /// 往这一格劈一道闪电。
    pub fn strike(&mut self, p: IVec3) {
        self.strike_as(p, false);
    }

    pub fn strike_as(&mut self, p: IVec3, visual: bool) {
        let (seed, flashes) = (self.random() as u64, self.int(3) + 1);
        self.bolts.push(Bolt { pos: p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), seed, life: 2, flashes, visual });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::{Level, View};
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use world::climate::Climate;

    /// 平地，数查过几次方块。
    struct Counted(Climate, AtomicUsize);

    impl View for Counted {
        fn block(&self, p: IVec3) -> BlockId {
            self.1.fetch_add(1, Relaxed);
            if p.y < 64 { world::STONE } else { AIR }
        }
        fn roof(&self, _x: i32, _z: i32) -> i32 {
            64
        }
        fn climate(&self, _x: i32, _z: i32) -> Climate {
            self.0
        }
    }

    // crowd-tick：晴天又不冷的地方积不了雪、结不了冰，一格都不用读；冷的地方照旧要看是不是水
    #[test]
    fn dry_warm_columns_read_nothing() {
        let reads = |c: Climate| {
            let w = Counted(c, AtomicUsize::new(0));
            let mut lv = Level::new(3);
            (0..20).for_each(|_| {
                let mut e = Edits::new(&w, &mut lv);
                e.precipitation(&[IVec3::ZERO], 8);
                assert!(e.finish().is_empty());
            });
            w.1.load(Relaxed)
        };
        assert_eq!(reads(Climate::PLAINS), 0);
        assert!(reads(Climate { temp: 0.0, ..Climate::PLAINS }) > 0);
    }

    /// 一片一片冷热不同的地：地上有水、炼药锅、雪、石头，还有几列没加载。
    struct Patches;

    impl View for Patches {
        fn block(&self, p: IVec3) -> BlockId {
            let on_top = p.x.rem_euclid(5);
            match p.y {
                63 if on_top == 0 => base("water"),
                63 if on_top == 1 => base("cauldron"),
                64 if on_top == 2 => with(base("snow"), "layers", if p.z & 1 == 0 { "1" } else { "8" }),
                ..=63 => world::STONE,
                _ => AIR,
            }
        }
        fn roof(&self, _x: i32, _z: i32) -> i32 {
            64
        }
        fn climate(&self, x: i32, z: i32) -> Climate {
            Climate { temp: if (x >> 4) & 1 == 0 { 0.0 } else { 0.8 }, rain: (z >> 4) & 1 == 0, ..Climate::PLAINS }
        }
        fn loaded(&self, cx: i32, cz: i32) -> bool {
            (cx, cz) != (3, 3)
        }
    }

    // parallel-tick / 结果和线程数无关：几条线程时跳过的列更多，结冰、积雪、接水、劈下来的闪电都一样
    #[test]
    fn any_number_of_threads_gives_the_same_weather() {
        for (raining, thunder) in [(false, false), (true, false), (true, true)] {
            for speed in [3, 40] {
                let run = |threads: Option<usize>| {
                    let mut lv = Level::new(3);
                    assert!(lv.game_rules.set(Rule::RANDOM_TICK_SPEED, speed) && lv.game_rules.set(Rule::MAX_SNOW_ACCUMULATION_HEIGHT, 4));
                    (lv.weather.rain, lv.weather.thunder) = (raining as u8 as f32, thunder as u8 as f32);
                    lv.threads = threads.map(|n| crate::sweep::Threads { pools: std::sync::Arc::new(jobs::pools_of(n)), alone: 0, batch: 7, crowd: 0 });
                    let mut log: Vec<_> = Vec::new();
                    // 一列一刻劈一次的机会是十万分之一
                    for _ in 0..if thunder { 4000 } else { 300 } {
                        let mut e = Edits::new(&Patches, &mut lv);
                        e.precipitation(&[IVec3::ZERO], 8);
                        log.push(e.finish());
                    }
                    let bolts: Vec<_> = lv.bolts.iter().map(|b| (b.pos, b.seed)).collect();
                    (log, bolts, lv.random())
                };
                let want = run(None);
                assert_eq!(!want.1.is_empty(), thunder, "前提：打雷时劈下来过，不打雷时没有");
                let names: std::collections::BTreeSet<_> = want.0.iter().flatten().map(|c| reg().block(c.1).name).collect();
                assert!(names.contains("ice") && names.contains("snow") == raining && names.contains("water_cauldron") == raining, "前提：该有的都有：{names:?}");
                for n in [1, 4, 15] {
                    assert!(run(Some(n)) == want, "下雨 {raining}、打雷 {thunder}、速度 {speed}、{n} 条线程");
                }
            }
        }
    }
}
