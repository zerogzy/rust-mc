//! 地物试玩（`--ui-test worldgen:<ore|pillar>`，openspec 变更 mod-worldgen，design.md D8），要用 `testmods` 特性编的 client、
//! 环境变量 `RMC_TEST_JARS` 指着 `worldgen_pack` 拼的 jar，配 `--earth`。
//! - `ore`：在脚下的地底找一条测试矿脉，旁边挖一间小室（有灯）让矿隔着一格石头，走真实左键挖开这格石头，矿露出来后截图；
//! - `pillar`：找最近的一根测试柱子，站到旁边看着它截图。
//!
//! 出过错（没装测试模组、找不到、挖开后不是矿）时配 `--out` 截完图以退出码 1 退出。

use crate::interact::EditWorld;
use crate::{Act, App, GameMode};
use glam::{DVec3, IVec3};
use world::{AIR, BlockId};

/// 多久找不到就算失败（刻）。
const LIMIT: u64 = 1200;

pub(crate) struct WorldgenPlay {
    ore: bool,
    /// 要看的方块。
    want: Option<BlockId>,
    /// 找到的那一格。
    at: Option<IVec3>,
    /// 按下左键的刻。
    dug: Option<u64>,
    /// 可以截图的刻。
    ready: Option<u64>,
    shot: bool,
    start: Option<u64>,
    pub(crate) errors: u32,
}

impl App {
    pub(crate) fn worldgen_play_start(&mut self, what: &str) {
        let mut errors = 0;
        if !matches!(what, "ore" | "pillar") {
            eprintln!("地物试玩：不认得 {what}（只有 ore、pillar）");
            errors += 1;
        }
        let want = world::blocks::reg().default_of(&format!("rmc_test_g:{what}"));
        if want.is_none() {
            eprintln!("地物试玩：没有测试模组 rmc_test_g（要用 testmods 特性编，RMC_TEST_JARS 指着 jar 的目录）");
            errors += 1;
        }
        self.camera.game.player.set_mode(GameMode::Creative);
        self.camera.game.player.flying = true;
        self.camera.game.inv.items = [const { None }; 36];
        self.worldgen_play = Some(WorldgenPlay { ore: what == "ore", want, at: None, dug: None, ready: None, shot: false, start: None, errors });
    }

    /// 每刻走一步。
    pub(crate) fn worldgen_play(&mut self) {
        let Some(mut p) = self.worldgen_play.take() else { return };
        self.worldgen_tick(&mut p);
        self.worldgen_play = Some(p);
    }

    fn worldgen_tick(&mut self, p: &mut WorldgenPlay) {
        if p.shot || self.load_done.is_none() {
            return;
        }
        let t = self.camera.game.ticks;
        let start = *p.start.get_or_insert(t);
        let fail = |p: &mut WorldgenPlay, why: &str| {
            eprintln!("地物试玩：{why}");
            p.errors += 1;
            p.ready = Some(t);
        };
        if let Some(r) = p.ready {
            if t >= r + 60 || p.errors > 0 {
                p.shot = true;
                println!("地物试玩 做完，出错 {} 处", p.errors);
                self.renderer.as_mut().unwrap().want_shot();
            }
            return;
        }
        let Some(want) = p.want.filter(|_| p.errors == 0) else {
            p.ready = Some(t);
            return;
        };
        let Some(at) = p.at else {
            p.at = if p.ore { self.find_vein(want) } else { self.find_pillar(want) };
            match p.at {
                Some(q) if p.ore => self.carve(q),
                Some(q) => {
                    println!("地物试玩 柱子在 {q}");
                    let ground = |x: i32, z: i32| self.streamer.terrain().grounds(x, z, 1, 1).map_or(q.y, |g| g[0].top + 1);
                    let stand = q + IVec3::new(5, 0, 6);
                    let y = ground(stand.x, stand.z).max(q.y) as f64 + 0.5;
                    self.worldgen_aim(DVec3::new(stand.x as f64 + 0.5, y, stand.z as f64 + 0.5), q.as_dvec3() + DVec3::new(-0.5, 2.0, 0.5));
                    p.ready = Some(t);
                }
                None if t > start + LIMIT => fail(p, "找不到"),
                None => {}
            }
            return;
        };
        // 矿：真的按左键挖掉挡着的那格石头
        let cover = at + IVec3::Z;
        match p.dug {
            None if t > start + 40 => {
                self.camera.act(Act::Attack, true);
                self.camera.act(Act::Attack, false);
                p.dug = Some(t);
            }
            None => {}
            Some(d) => {
                let see = |q: IVec3| self.streamer.block(q.x, q.y, q.z);
                if see(cover) == Some(AIR) {
                    println!("地物试玩 挖开 {cover}，后面是 {}", see(at).map_or("没加载", |b| world::blocks::reg().block(b).name));
                    if see(at) == Some(want) { p.ready = Some(t) } else { fail(p, "挖开后不是测试矿石") }
                } else if t > d + 40 {
                    fail(p, "挡着的石头没挖掉");
                }
            }
        }
    }

    /// 脚下这个区块的地底里找一格矿：南边（+z）一格是石头，正面 3×3 里矿最多的那格。
    fn find_vein(&self, want: BlockId) -> Option<IVec3> {
        let c = self.camera.game.player.pos.floor().as_ivec3();
        // 加载好的这一列，把还没放矿的地底也放上
        let mut col = (*self.streamer.column(c.x >> 4, c.z >> 4)?).clone();
        self.streamer.terrain().unearth(&mut col, c.x >> 4, c.z >> 4, u128::MAX);
        let top = col.tops?[4] as i32;
        let (x0, z0) = (c.x & !15, c.z & !15);
        let mut best = None;
        for y in (top - 60).max(6)..top - 12 {
            for (x, z) in (2..14).flat_map(|x| (1..8).map(move |z| (x, z))) {
                if col.get(x, y, z) != want || col.get(x, y, z + 1) != world::STONE {
                    continue;
                }
                let n = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))).filter(|&(dx, dy)| col.get((x as i32 + dx) as usize, y + dy, z) == want).count();
                if best.is_none_or(|(m, _)| n > m) {
                    best = Some((n, IVec3::new(x0 + x as i32, y, z0 + z as i32)));
                }
            }
        }
        if best.is_none() && self.camera.game.ticks % 200 == 0 {
            let n = (0..top).flat_map(|y| (0..256).map(move |i| (i & 15, y, i >> 4))).filter(|&(x, y, z)| col.get(x, y, z) == want).count();
            eprintln!("地物试玩：区块 ({}, {}) 地面 {top}，矿 {n} 格，没有合适的", c.x >> 4, c.z >> 4);
        }
        best.map(|b| b.1)
    }

    /// 矿的南边隔一格石头挖一间 5×4×5 的小室，放灯，人站进去看着矿。
    fn carve(&mut self, at: IVec3) {
        println!("地物试玩 矿脉在 {at}");
        let lamp = world::blocks::reg().default_of("torch").expect("有火把");
        let mut list = Vec::new();
        for (dx, dy, dz) in (-2..=2).flat_map(|x| (-1..=2).flat_map(move |y| (2..=6).map(move |z| (x, y, z)))) {
            let corner = (dx == -2 || dx == 2) && dy == -1;
            list.push(((at + IVec3::new(dx, dy, dz)).to_array(), if corner { lamp } else { AIR }));
        }
        crate::WorldEdit(&mut self.streamer, &self.lod).apply(&list);
        let q = at.as_dvec3();
        self.worldgen_aim(q + DVec3::new(0.5, -1.0, 4.5), q + DVec3::new(0.5, 0.5, 2.0));
    }

    /// 加载好的列里离人最近的一根柱子的底。
    fn find_pillar(&self, want: BlockId) -> Option<IVec3> {
        let c = self.camera.game.player.pos.floor().as_ivec3();
        let mut found: Vec<IVec3> = Vec::new();
        for (cx, cz) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| ((c.x >> 4) + x, (c.z >> 4) + z))) {
            let col = self.streamer.column(cx, cz)?;
            let g = self.streamer.terrain().grounds(cx * 16, cz * 16, 1, 16)?;
            for (i, g) in g.iter().enumerate() {
                let (x, z) = (i & 15, i >> 4);
                // 水底的看不清，不要
                if g.water <= g.top && (0..4).all(|k| col.get(x, g.top + 1 + k, z) == want) {
                    found.push(IVec3::new(cx * 16 + x as i32, g.top + 1, cz * 16 + z as i32));
                }
            }
        }
        found.into_iter().min_by_key(|q| (q.with_y(0) - c.with_y(0)).length_squared())
    }

    fn worldgen_aim(&mut self, stand: DVec3, target: DVec3) {
        let d = target - (stand + DVec3::Y * self.camera.game.player.eye_height_target() as f64);
        self.camera.game.place(stand, (-d.x).atan2(d.z).to_degrees() as f32, (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32);
    }
}
