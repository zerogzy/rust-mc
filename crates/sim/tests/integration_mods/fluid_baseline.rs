//! 水和岩浆的对照（openspec 变更 mod-fluids 任务 1.3，规格 mod-fluids / 模组流体在世界里流 / 水和岩浆照旧）。
//!
//! 基准 `tests/data/fluid_baseline.txt` 是流体改成查表之前的代码（main 的 c51f060）算出来的：一片有坑、台阶、栅栏、
//! 矮草的地形上水和岩浆逐段的变化，和玩家在水里、岩浆里走、跳、潜、游的轨迹。对不上时把这次算出来的写到
//! `target/tmp/fluid_baseline.txt`，方便比较。基准只在水和岩浆的行为有意改变时才换。
//!
//! 换过一次（parcool-mod）：以前底层里总开着 ParCool 的土狼时间（离地 3 刻内还能踩地跳），「浅水」最后 8 刻跟着变；
//! 旧的「浅水」轨迹在 `mods/parcool/tests/data/shallow_water.txt`，装上模组要和它一样。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, block};
use sim::level::View;
use sim::place::Edits;
use sim::player::{Keys, Options};
use std::collections::BTreeMap;
use std::fmt::Write;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

const LO: IVec3 = IVec3::new(-14, 58, -14);
const HI: IVec3 = IVec3::new(14, 72, 14);

fn game() -> Game {
    let rules = RulesDir::new();
    Game::new(&[], rules.path()).expect("建一局")
}

/// 经 `Edits::set` 放一格（会排流体的计划刻）。
fn put(g: &mut Game, p: IVec3, id: BlockId) {
    let l = {
        let mut e = Edits::new(&g.world, &mut g.lv);
        e.set(p, id);
        e.flush();
        e.finish()
    };
    for (p, id) in l {
        g.world.set(IVec3::from(p), id);
    }
}

fn describe(id: BlockId) -> String {
    let r = reg();
    let b = r.block(id);
    let props: Vec<String> = b.props.iter().map(|p| format!("{}={}", p.name, r.get(id, p.name).unwrap_or("?"))).collect();
    if props.is_empty() { b.name.to_string() } else { format!("{}[{}]", b.name, props.join(",")) }
}

fn snapshot(g: &Game) -> BTreeMap<(i32, i32, i32), BlockId> {
    let mut m = BTreeMap::new();
    for y in LO.y..=HI.y {
        for z in LO.z..=HI.z {
            for x in LO.x..=HI.x {
                m.insert((x, y, z), g.world.block(IVec3::new(x, y, z)));
            }
        }
    }
    m
}

/// 地形：一条两格深的坑、一段台阶、一排栅栏、几株矮草、一个悬空的平台。
fn terrain(g: &Game) {
    let set = |x, y, z, b| g.world.set(IVec3::new(x, y, z), b);
    for z in -1..=1 {
        set(4, 63, z, AIR);
        set(4, 62, z, AIR);
    }
    for x in -6..=-3 {
        for z in -3..=3 {
            set(x, 64, z, STONE);
        }
    }
    for x in -2..=1 {
        set(x, 64, 4, block("oak_fence"));
        set(x, 64, -3, block("short_grass"));
    }
    for x in 7..=9 {
        for z in 7..=9 {
            set(x, 67, z, STONE);
        }
    }
}

fn flow(out: &mut String, title: &str, sources: &[(IVec3, &str)], removed: &[IVec3]) {
    let mut g = game();
    terrain(&g);
    let mut last = snapshot(&g);
    for &(p, n) in sources {
        put(&mut g, p, block(n));
    }
    writeln!(out, "== {title}").unwrap();
    for step in 1..=30 {
        g.tick(10);
        if step == 20 {
            for &p in removed {
                put(&mut g, p, AIR);
            }
        }
        let now = snapshot(&g);
        for (p, id) in &now {
            if last[p] != *id {
                writeln!(out, "{} {},{},{} {}", step * 10, p.0, p.1, p.2, describe(*id)).unwrap();
            }
        }
        last = now;
    }
}

fn walk(out: &mut String, title: &str, fill: &str, depth: i32) {
    let mut g = game();
    let b = block(fill);
    for y in 0..depth {
        for z in -12..=12 {
            for x in -12..=12 {
                g.world.set(IVec3::new(x, 64 + y, z), b);
            }
        }
    }
    // 一截往东流的斜坡，看推力
    if depth == 1 {
        for (k, level) in ["1", "2", "3", "4", "5"].iter().enumerate() {
            for z in -12..=12 {
                g.world.set(IVec3::new(k as i32, 64, z), reg().with(b, "level", level));
            }
        }
    }
    writeln!(out, "== {title}").unwrap();
    let opts = Options::default();
    let none = Keys::default();
    let plan = [
        (none, 15),
        (Keys { forward: true, ..none }, 15),
        (Keys { forward: true, jump: true, ..none }, 15),
        (Keys { shift: true, ..none }, 10),
        (Keys { forward: true, sprint: true, ..none }, 25),
        (Keys { left: true, jump: true, ..none }, 10),
    ];
    g.player.pos = DVec3::new(0.5, 64.0, -6.5);
    for (keys, n) in plan {
        for _ in 0..n {
            g.player.tick(&g.world, keys, &opts);
            let p = &g.player;
            writeln!(out, "{:?} {:?} {:?} {:?} {} {} {}", p.pos.to_array(), p.delta.to_array(), p.water, p.lava, p.swimming, p.eye_water, p.eye_lava).unwrap();
        }
    }
}

/// 场景：mod-fluids / 模组流体在世界里流 / 水和岩浆照旧
#[test]
fn water_and_lava_as_before() {
    let mut out = String::new();
    let at = IVec3::new;
    flow(&mut out, "水", &[(at(0, 64, 0), "water"), (at(-4, 65, 0), "water"), (at(8, 68, 8), "water")], &[at(0, 64, 0)]);
    flow(&mut out, "岩浆", &[(at(0, 64, 0), "lava"), (at(-4, 65, 0), "lava"), (at(8, 68, 8), "lava")], &[at(0, 64, 0)]);
    flow(&mut out, "水和岩浆", &[(at(0, 64, 0), "lava"), (at(3, 64, 0), "water"), (at(8, 68, 8), "lava"), (at(10, 64, 10), "water")], &[]);
    flow(&mut out, "两格水源", &[(at(0, 64, 0), "water"), (at(2, 64, 0), "water"), (at(-8, 64, 8), "lava"), (at(-6, 64, 8), "lava")], &[]);
    walk(&mut out, "浅水", "water", 1);
    walk(&mut out, "深水", "water", 4);
    walk(&mut out, "浅岩浆", "lava", 1);
    walk(&mut out, "深岩浆", "lava", 4);

    let want = include_str!("../data/fluid_baseline.txt").replace("\r\n", "\n");
    if out != want {
        let to = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("fluid_baseline.txt");
        std::fs::write(&to, &out).expect("写这次的结果");
        let line = out.lines().zip(want.lines()).position(|(a, b)| a != b).unwrap_or(out.lines().count().min(want.lines().count()));
        panic!("第 {} 行起和基准不同：这次 {:?}，基准 {:?}（全部在 {}）", line + 1, out.lines().nth(line), want.lines().nth(line), to.display());
    }
}
