//! 地形命令的截图视图（`--ui-test commands:terrain`，openspec 变更 commands-terrain）：不读写存档，预设 `minecraft:normal`，
//! 种子默认 12345，装仓库里的结构测试包（要用它的模板 `ws:hut`）。
//!
//! 找一片平原，周围加载好以后跑命令：把 32×32 格改成恶地（草变成黄褐色），放一棵橡树，放一个小屋和它沿 x 翻过来的样子，
//! 再问最近的沙漠和蜂箱。每条命令要成功；截图时查群系、树和两个小屋。不对时写到标准错误，退出码 1。

use crate::App;
use glam::{DVec3, IVec3};
use sim::hooks::command::PermissionLevel;
use world::blocks::reg;

const VIEW: &str = "commands:terrain";
/// 跑完命令过多少刻截图：颜色图在后台重算，等它换上。
const WAIT: u64 = 100;
/// 改群系的那一片，一边多少格（正好是颜色图的一个点）。
const PATCH: i32 = 32;

/// 跑完命令以后记下的。
pub(crate) struct Shown {
    /// 改了群系的那一片的角（地面高度）。
    patch: IVec3,
    tree: IVec3,
    /// 小屋和翻过来的小屋放在哪。
    huts: [IVec3; 2],
    /// 跑完命令是第几刻；没跑是 None。
    done: Option<u64>,
    errors: u32,
}

fn on(a: &crate::Args) -> bool {
    a.ui_test.as_deref() == Some(VIEW)
}

/// 解析完参数以后：定预设，没给包时用仓库里的测试包。
pub(crate) fn prepare(a: &mut crate::Args) {
    if !on(a) {
        return;
    }
    if a.world_preset.is_none() {
        a.world_preset = Some(crate::terrain_view::PRESET.into());
    }
    if a.datapacks.is_empty() {
        a.datapacks.push(crate::structure_view::test_pack());
    }
}

impl App {
    pub(crate) fn commands_terrain_start(&mut self) -> Result<(), String> {
        if !on(&self.args) {
            return Ok(());
        }
        let patch = flat_plains(self.streamer.terrain())?;
        let at = |x: i32, z: i32| patch + IVec3::new(x, 1, z);
        self.commands_terrain = Some(Shown { patch, tree: at(16, 16), huts: [at(4, 26), at(28, 26)], done: None, errors: 0 });
        // 站在北边往南看（偏航 0 朝南）
        let eye = patch.as_dvec3() + DVec3::new(16.5, 14.0, -14.5);
        println!("地形命令：种子 {}，一片在 {patch}，站在 {eye:.0}", self.seed);
        self.camera.game.place(eye, 0.0, 28.0);
        Ok(())
    }

    /// 每帧：周围加载好了就跑命令，只跑一次。
    pub(crate) fn commands_terrain_play(&mut self) {
        let Some(shown) = &self.commands_terrain else { return };
        let p = shown.patch;
        // 放地物要周围 3×3 个区块；这一片往外两个区块都要加载好
        let loaded = (-2..=3).all(|dz| (-2..=3).all(|dx| self.streamer.column((p.x >> 4) + dx, (p.z >> 4) + dz).is_some()));
        if shown.done.is_some() || self.load_done.is_none() || !loaded {
            return;
        }
        let (tree, [hut, flipped]) = (shown.tree, shown.huts);
        let far = p + IVec3::new(PATCH - 1, 16, PATCH - 1);
        let hive = p + IVec3::new(24, 1, 6);
        let pos = |p: IVec3| format!("{} {} {}", p.x, p.y, p.z);
        let lines = [
            format!("fillbiome {} {} minecraft:badlands", pos(p - IVec3::Y * 12), pos(far)),
            format!("place feature minecraft:oak {}", pos(tree)),
            format!("place template ws:hut {}", pos(hut)),
            format!("place template ws:hut {} none front_back", pos(flipped)),
            format!("setblock {} minecraft:beehive", pos(hive)),
            "locate poi #minecraft:bee_home".to_owned(),
            "locate biome minecraft:desert".to_owned(),
        ];
        let mut errors = 0;
        for line in lines {
            let mut w = crate::WorldEdit(&mut self.streamer, &self.lod);
            let t = std::time::Instant::now();
            let o = crate::vanilla_commands::execute(&line, PermissionLevel::Gamemasters, &mut self.camera, &mut w);
            println!("地形命令：/{line} → {:?}，{:.1} ms", o.results, t.elapsed().as_secs_f64() * 1000.0);
            if let Some(e) = &o.error {
                eprintln!("地形命令：/{line} 报错 {:?} {:?}", e.key(), e.args());
                errors += 1;
            } else if !o.results.iter().all(|r| r.0) || o.results.is_empty() {
                eprintln!("地形命令：/{line} 没有成功：{:?}", o.results);
                errors += 1;
            }
        }
        // 最慢的情形：查完半径 6400 格也没有。只量时间，找没找到都行
        let line = "locate biome minecraft:mushroom_fields";
        let t = std::time::Instant::now();
        let o = crate::vanilla_commands::execute(line, PermissionLevel::Gamemasters, &mut self.camera, &mut crate::WorldEdit(&mut self.streamer, &self.lod));
        println!("地形命令：/{line} → {:?}，{:.1} ms", o.results, t.elapsed().as_secs_f64() * 1000.0);
        let ticks = self.camera.game.ticks;
        if let Some(shown) = &mut self.commands_terrain {
            (shown.done, shown.errors) = (Some(ticks), errors);
        }
    }

    /// 第几刻截图；不是这个视图时是 None，命令没跑完时等着。
    pub(crate) fn commands_terrain_shot(&self) -> Option<u64> {
        self.commands_terrain.as_ref().map(|s| s.done.map_or(u64::MAX, |t| t + WAIT))
    }

    /// 截图时改的东西在不在；不在的写到标准错误，返回 false。
    pub(crate) fn commands_terrain_ok(&self) -> bool {
        let Some(shown) = &self.commands_terrain else { return true };
        let t = self.streamer.terrain();
        let mut ok = shown.errors == 0;
        let mut need = |what: &str, good: bool| {
            if !good {
                eprintln!("地形命令：{what}");
                ok = false;
            }
        };
        let biome = |p: IVec3| t.biome(p.x, p.y, p.z).map(|b| b.name());
        let middle = shown.patch + IVec3::new(PATCH / 2, 0, PATCH / 2);
        need("那一片的中间要是恶地", biome(middle) == Some("minecraft:badlands"));
        need("旁边 20 格外要还是平原", biome(middle + IVec3::new(PATCH / 2 + 20, 0, 0)) != Some("minecraft:badlands"));
        let name = |p: IVec3| {
            let col = self.streamer.column(p.x >> 4, p.z >> 4);
            col.map_or("", |c| reg().block(c.get((p.x & 15) as usize, p.y, (p.z & 15) as usize)).name)
        };
        need("种树的地方要有橡木原木", name(shown.tree).ends_with("oak_log"));
        // 两个小屋沿 x 对称：木板在哪些格子上
        let planks = |at: IVec3, sign: i32| {
            let mut out = Vec::new();
            for y in 0..8 {
                for z in 0..8 {
                    out.extend((0..8).filter(|&x| name(at + IVec3::new(x * sign, y, z)).ends_with("oak_planks")).map(|x| (x, y, z)));
                }
            }
            out
        };
        let (a, b) = (planks(shown.huts[0], 1), planks(shown.huts[1], -1));
        println!("地形命令：小屋的木板 {} 格，翻过来的 {} 格", a.len(), b.len());
        need("小屋要有木板", !a.is_empty());
        need("翻过来的小屋要和小屋对称", a == b);
        ok
    }
}

/// 离原点近、平的一片平原，给出角上的地面（x、z 对齐到颜色图的点）。
fn flat_plains(t: &world::terrain_gen::Terrain) -> Result<IVec3, String> {
    const REACH: i32 = 40;
    let mut best: Option<(i32, IVec3)> = None;
    for j in -REACH..REACH {
        for i in -REACH..REACH {
            let (x, z) = (i * PATCH, j * PATCH);
            let n = PATCH as usize / 4;
            let Some(biomes) = t.surface_biomes(x, z, 4, n, n) else { return Err("这个世界没有群系".into()) };
            if !biomes.iter().all(|b| b.name() == "minecraft:plains") {
                continue;
            }
            let Some(ground) = t.grounds(x, z, 4, n) else { continue };
            if ground.iter().any(|g| g.water >= g.top) {
                continue;
            }
            let (low, high) = ground.iter().fold((i32::MAX, i32::MIN), |(a, b), g| (a.min(g.top), b.max(g.top)));
            let score = (high - low) * 64 + i.abs().max(j.abs());
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, IVec3::new(x, high, z)));
            }
        }
    }
    best.map(|b| b.1).ok_or_else(|| format!("原点周围 {} 格里没有一片平原", REACH * PATCH))
}
