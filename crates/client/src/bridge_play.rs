//! 兼容桥的测试视图（openspec 变更 compat-bridge，要 `run/mods/` 里有 Macaw 的活板门和小径 jar）：
//!
//! - `--ui-test bridge:show`：活板门关着、开着各一排，小径一排，刻过、拍平过的各几个，截图看贴图对不对；
//! - `--ui-test bridge-play:<trapdoor|path>`：照 `windows-play` 走玩家真实的放置、右键、挖掘，每一步以后核对那一格的状态；
//! - `--ui-test bridge-play:eat`（openspec 变更 compat-bridge-2，要 Spooky Foods 的 jar，`--mods` 里不写 `ls_spooky_foods`）：
//!   生存模式按住使用键吃掉灰烬苹果和岩浆曲奇，核对饥饿值、数量和延后 80 刻加上的抗火，截图看饥饿条、效果图标和手里的贴图。
//! - `--ui-test bridge-play:<furniture|seat|chest-screen>`（openspec 变更 compat-bridge-3）在 `bridge_furniture.rs`。
//!
//! 做完打印每一格、截一张图；配 `--out` 时截完退出，出过错（缺方块、状态不对、挖不掉）退出码是 1。

use crate::App;
use crate::bridge_furniture::{self, Furniture};
use crate::camera::Controller;
use crate::options::Act;
use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::player::GameMode;

/// 一步操作。`aim` 是瞄准的点在那一格里的位置。
enum Do {
    /// 拿快捷栏第几格的方块，点下面那格的顶面放到这一格；放完应该是这个方块。
    Place { slot: usize, at: IVec3, want: &'static str },
    /// 拿快捷栏第几格的东西右键；之后这一格的属性应该是这个值，手里的东西应该磨损了这么多。
    Use { slot: usize, at: IVec3, aim: DVec3, prop: &'static str, value: &'static str, worn: u16 },
    /// 按住左键挖到没有。
    Dig { slot: usize, at: IVec3, aim: DVec3 },
    Survival,
    /// 按住使用键吃掉快捷栏第几格的一个，饥饿值应该涨这么多。
    Eat { slot: usize, food: i32 },
    /// 上一步以后第 `after` 刻，身上的抗火应该还剩不少于 `left` 刻。
    FireResistance { after: u64, left: i32 },
    /// 等身上的火灭（着火时屏幕被火挡着）。
    FireOut,
}

/// 走到哪一步。
pub struct BridgePlay {
    script: Vec<Do>,
    at: usize,
    /// 上一次走是第几刻（一刻只走一步）。
    last: u64,
    /// 这一步的输入是第几刻按下的，等着核对。
    since: Option<u64>,
    /// 做完是第几刻。
    done: Option<u64>,
    /// 做完以后站在哪、看哪；没有就原样截图（要看生存模式的界面）。
    view: Option<(DVec3, DVec3)>,
    /// 开始吃的时候的饥饿值和手里的数量。
    before: (i32, u8),
    shot: bool,
    pub errors: u32,
    /// 家具的几个步骤（`bridge_furniture.rs`）；有的话上面的都不用，只有 `errors` 照抄它的。
    furniture: Option<Furniture>,
}

/// 按下以后过几刻核对。
const SETTLE: u64 = 4;
/// 一个方块最多挖多少刻。
const DIG_LIMIT: u64 = 300;
/// 一个食物最多吃多少刻。
const EAT_LIMIT: u64 = 200;
/// 最多等多少刻火灭。
const FIRE_LIMIT: u64 = 600;

/// 玩家站到 `stand`，看向 `target`。
pub(crate) fn aim(c: &mut Controller, stand: DVec3, target: DVec3) {
    c.game.player.pos = stand;
    let d = target - (stand + DVec3::Y * c.game.player.eye_height_target() as f64);
    c.game.player.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
    c.game.player.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
}

/// 命名空间 `ns` 里头几个有属性 `prop` 的方块。
fn with_prop(ns: &str, prop: &str, n: usize) -> Vec<&'static str> {
    world::blocks::reg().blocks.iter().filter(|b| b.ident.namespace() == ns && b.props.iter().any(|p| p.name == prop)).take(n).map(|b| b.ident.as_str()).collect()
}

impl App {
    /// 清空物品栏和地上的东西，切到创造模式，快捷栏放上 `items`。返回缺了几样。
    pub(crate) fn bridge_ready(&mut self, items: &[&str]) -> u32 {
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        c.game.inv.items = [const { None }; 36];
        c.game.inv.offhand = None;
        c.game.drops.list.clear();
        let mut errors = 0;
        for (i, n) in items.iter().enumerate() {
            c.game.inv.items[i] = Stack::named(n, 1);
            if c.game.inv.items[i].is_none() {
                eprintln!("兼容桥试玩：没有物品 {n}（jar 没放进 run/mods/，或者桥没装上？）");
                errors += 1;
            }
        }
        errors
    }

    pub(crate) fn bridge_show(&mut self) {
        let mut errors = self.bridge_ready(&[]);
        let r = world::blocks::reg();
        let mut list = Vec::new();
        let mut put = |x: i32, z: i32, name: &str, props: &[(&str, &str)]| match r.default_of(name) {
            Some(id) => list.push(([x, 64, z], props.iter().fold(id, |id, (k, v)| r.with(id, k, v)))),
            None => {
                eprintln!("兼容桥测试视图：没有方块 {name}");
                errors += 1;
            }
        };
        let traps = ["oak_barn", "birch_glass", "acacia_bark", "cherry_paper", "crimson_mystic", "jungle_barrel", "dark_oak_ranch", "bamboo_blossom", "metal"];
        for (i, t) in traps.iter().enumerate() {
            let (x, n) = (i as i32 * 2 - 8, format!("mcwtrpdoors:{t}_trapdoor"));
            put(x, 4, &n, &[]);
            put(x, 0, &n, &[("open", "true"), ("facing", "south")]);
        }
        let paths = ["andesite_flagstone", "andesite_flagstone_path", "andesite_flagstone_slab", "andesite_flagstone_stairs", "brick_basket_weave_paving", "blackstone_crystal_floor", "acacia_planks_path", "brick_strewn_rocky_path", "cobbled_deepslate_windmill_weave"];
        for (i, p) in paths.iter().enumerate() {
            put(i as i32 * 2 - 8, 2, &format!("mcwpaths:{p}"), &[]);
        }
        // 刻过、拍平过的：左边原样，右边改过的
        for (k, prop) in ["engraved", "flattened"].into_iter().enumerate() {
            for (i, n) in with_prop("mcwpaths", prop, 2).into_iter().enumerate() {
                let x = (k * 2 + i) as i32 * 4 - 8;
                put(x, 6, n, &[]);
                put(x + 1, 6, n, &[(prop, "true")]);
            }
        }
        self.streamer.set_blocks(&list);
        self.bridge_play = Some(BridgePlay::new(Vec::new(), Some((DVec3::new(0.5, 68.0, 12.5), DVec3::new(0.5, 64.0, 3.0))), errors));
    }

    pub(crate) fn bridge_play_start(&mut self, step: &str) {
        // 企鹅的几步用 `entities-play` 那一套走（compat-bridge-4，`bridge_penguin.rs`）
        if crate::bridge_penguin::mine(step) {
            return self.bridge_penguin_start(step);
        }
        if bridge_furniture::mine(step) {
            let f = self.furniture_start(step);
            let mut p = BridgePlay::new(Vec::new(), None, f.errors);
            p.furniture = Some(f);
            self.bridge_play = Some(p);
            return;
        }
        let v = |x: i32| IVec3::new(x, 64, 0);
        // 关着的活板门贴着地，开着的立在北边
        let (flat, open) = (DVec3::new(0.5, 0.1, 0.5), DVec3::new(0.5, 0.4, 0.05));
        let top = DVec3::new(0.5, 0.95, 0.5);
        let (script, errors) = match step {
            "trapdoor" => {
                let (oak, metal) = ("mcwtrpdoors:oak_barn_trapdoor", "mcwtrpdoors:metal_trapdoor");
                let e = self.bridge_ready(&[oak, metal, "iron_axe", "iron_pickaxe"]);
                let s = vec![
                    Do::Place { slot: 0, at: v(0), want: oak },
                    Do::Place { slot: 1, at: v(3), want: metal },
                    Do::Place { slot: 0, at: v(6), want: oak },
                    Do::Use { slot: 8, at: v(0), aim: flat, prop: "open", value: "true", worn: 0 },
                    // 铁活板门那一类，手打不开
                    Do::Use { slot: 8, at: v(3), aim: flat, prop: "open", value: "false", worn: 0 },
                    Do::Use { slot: 8, at: v(6), aim: flat, prop: "open", value: "true", worn: 0 },
                    Do::Survival,
                    Do::Dig { slot: 2, at: v(6), aim: open },
                ];
                (s, e)
            }
            "path" => {
                let first = |prop| with_prop("mcwpaths", prop, 1).first().copied().unwrap_or("mcwpaths:没有这种方块");
                let (path, engraved, flattened) = ("mcwpaths:andesite_flagstone_path", first("engraved"), first("flattened"));
                let e = self.bridge_ready(&[path, engraved, flattened, "iron_pickaxe", "iron_shovel"]);
                let s = vec![
                    Do::Place { slot: 0, at: v(0), want: path },
                    Do::Place { slot: 1, at: v(3), want: engraved },
                    Do::Place { slot: 2, at: v(6), want: flattened },
                    Do::Place { slot: 0, at: v(9), want: path },
                    Do::Survival,
                    Do::Use { slot: 3, at: v(3), aim: top, prop: "engraved", value: "true", worn: 1 },
                    Do::Use { slot: 4, at: v(6), aim: top, prop: "flattened", value: "true", worn: 1 },
                    // 这种小径只有不到 1/16 格高，要贴着地瞄
                    Do::Dig { slot: 3, at: v(9), aim: DVec3::new(0.5, 0.03, 0.5) },
                ];
                (s, e)
            }
            "eat" => {
                let mut e = self.bridge_ready(&["ls_spooky_foods:ashen_apple", "ls_spooky_foods:magma_cookie"]);
                if !jvmbridge::started() {
                    eprintln!("兼容桥试玩：JVM 没启动，吃的不是走桥的物品（--mods 里不要写 ls_spooky_foods）");
                    e += 1;
                }
                let c = &mut self.camera;
                for s in c.game.inv.items.iter_mut().flatten() {
                    s.count = 3;
                }
                // 抬头看天：右键打不到方块，只会吃
                c.game.player.x_rot = -60.0;
                c.game.player.vitals.food = 6;
                c.game.player.vitals.saturation = 0.0;
                c.game.player.vitals.effects.clear();
                // 苹果给抗火 400 刻；曲奇 80 刻以后给 540 刻，剩得比 400 多才是曲奇给的
                let s = vec![Do::Survival, Do::Eat { slot: 0, food: 4 }, Do::Eat { slot: 1, food: 3 }, Do::FireResistance { after: 100, left: 401 }, Do::FireOut];
                (s, e)
            }
            _ => {
                eprintln!("兼容桥试玩：不认得步骤 {step}（只有 trapdoor、path、eat、furniture、seat、chest-screen）");
                (Vec::new(), 1)
            }
        };
        self.bridge_play = Some(BridgePlay::new(script, (step != "eat").then_some((DVec3::new(4.0, 66.0, 6.5), DVec3::new(4.0, 64.0, 0.5))), errors));
    }

    /// 每帧调一次；一刻只走一步。
    pub(crate) fn bridge_play(&mut self) {
        let Some(mut p) = self.bridge_play.take() else { return };
        if let Some(f) = &mut p.furniture {
            self.furniture_play(f);
            p.errors = f.errors;
            self.bridge_play = Some(p);
            return;
        }
        let t = self.camera.game.ticks;
        // 等地面加载好再开始
        if t != p.last && t >= 20 && self.load_done.is_some() {
            p.last = t;
            self.bridge_play_tick(&mut p, t);
        }
        self.bridge_play = Some(p);
    }

    fn bridge_block(&self, p: IVec3) -> world::BlockId {
        self.streamer.block(p.x, p.y, p.z).unwrap_or(world::AIR)
    }

    fn bridge_play_tick(&mut self, p: &mut BridgePlay, t: u64) {
        let r = world::blocks::reg();
        let Some(step) = p.script.get(p.at) else { return self.bridge_play_end(p, t) };
        let c = &mut self.camera;
        // 从南边两格半站着看；右键在同一次里按下松开，一帧追好几刻时也不会点两次
        let stand = |at: IVec3| DVec3::new(at.x as f64 + 0.5, 64.0, at.z as f64 + 2.5);
        let click = |c: &mut Controller, slot: usize, stand: DVec3, target: DVec3| {
            c.game.inv.selected = slot;
            aim(c, stand, target);
            c.act(Act::Use, true);
            c.act(Act::Use, false);
        };
        let Some(since) = p.since else {
            p.since = Some(t);
            match *step {
                Do::Survival => {
                    c.game.player.set_mode(GameMode::Survival);
                    c.game.player.flying = false;
                }
                Do::Place { slot, at, .. } => click(c, slot, stand(at), at.as_dvec3() + DVec3::new(0.5, -0.01, 0.5)),
                Do::Use { slot, at, aim, .. } => click(c, slot, stand(at), at.as_dvec3() + aim),
                Do::Dig { slot, at, aim: a } => {
                    c.game.inv.selected = slot;
                    aim(c, stand(at), at.as_dvec3() + a);
                    c.act(Act::Attack, true);
                }
                Do::Eat { slot, .. } => {
                    c.game.inv.selected = slot;
                    p.before = (c.game.player.vitals.food, c.game.inv.items[slot].clone().map_or(0, |s| s.count));
                    c.act(Act::Use, true);
                }
                Do::FireResistance { .. } | Do::FireOut => {}
            }
            return;
        };
        let problem = match *step {
            Do::Dig { at, .. } => {
                let gone = self.bridge_block(at) == world::AIR;
                if !gone && t <= since + DIG_LIMIT {
                    return;
                }
                self.camera.act(Act::Attack, false);
                (!gone).then(|| format!("{at} 挖了 {DIG_LIMIT} 刻没挖掉"))
            }
            Do::Eat { slot, food } => {
                let (food_before, count) = p.before;
                let eaten = c.game.inv.items[slot].clone().map_or(0, |s| s.count) != count;
                if !eaten && t <= since + EAT_LIMIT {
                    return;
                }
                c.act(Act::Use, false);
                let (got, left) = (c.game.player.vitals.food - food_before, c.game.inv.items[slot].clone().map_or(0, |s| s.count));
                (!eaten || got != food || left + 1 != count).then(|| format!("吃第 {slot} 格应涨饥饿值 {food}、少 1 个，涨了 {got}、从 {count} 个到 {left} 个"))
            }
            Do::FireResistance { after, left } => {
                if t < since + after {
                    return;
                }
                let got = c.game.player.vitals.effects.iter().find(|e| e.0 == sim::vitals::Effect::FireResistance).map_or(0, |e| e.1);
                (got < left).then(|| format!("抗火应还剩不少于 {left} 刻，剩 {got} 刻"))
            }
            Do::FireOut => {
                let burning = c.game.player.vitals.fire > 0;
                if burning && t <= since + FIRE_LIMIT {
                    return;
                }
                burning.then(|| format!("过了 {FIRE_LIMIT} 刻火还没灭"))
            }
            _ if t < since + SETTLE => return,
            Do::Survival => None,
            Do::Place { at, want, .. } => {
                let id = self.bridge_block(at);
                (r.block_ident(id).as_str() != want).then(|| format!("{at} 应放下 {want}，是 {}", r.full_id(id)))
            }
            Do::Use { slot, at, prop, value, worn, .. } => {
                let id = self.bridge_block(at);
                let got = self.camera.game.inv.items[slot].clone().map_or(0, |s| s.damage);
                (!r.is(id, prop, value) || got != worn).then(|| format!("右键 {at} 后应是 {prop}={value}、工具磨损 {worn}，是 {}、磨损 {got}", r.full_id(id)))
            }
        };
        if let Some(e) = problem {
            eprintln!("兼容桥试玩：第 {} 步，{e}", p.at + 1);
            p.errors += 1;
        }
        p.since = None;
        p.at += 1;
    }

    /// 做完：退到能看全的地方，等掉落物落地，打印、截图。
    fn bridge_play_end(&mut self, p: &mut BridgePlay, t: u64) {
        let view = p.view;
        let done = *p.done.get_or_insert_with(|| {
            if let Some((stand, target)) = view {
                let c = &mut self.camera;
                c.game.player.set_mode(GameMode::Creative);
                c.game.player.flying = true;
                aim(c, stand, target);
            }
            t
        });
        if t < done + 40 || p.shot {
            return;
        }
        p.shot = true;
        let r = world::blocks::reg();
        for x in -10..=12 {
            for z in 0..=6 {
                let id = self.bridge_block(IVec3::new(x, 64, z));
                if r.block_ident(id).namespace() != "minecraft" {
                    println!("兼容桥试玩 方块 ({x},64,{z}) {}", r.full_id(id));
                }
            }
        }
        for it in &self.camera.game.drops.list {
            println!("兼容桥试玩 掉落 {} ×{}", r.full_id(it.stack.id), it.stack.count);
        }
        if view.is_none() {
            let (v, inv) = (&self.camera.game.player.vitals, &self.camera.game.inv);
            println!("兼容桥试玩 饥饿值 {}，饱和 {:.1}，手里 {}", v.food, v.saturation, inv.selected_stack().map_or("空".to_string(), |s| format!("{} ×{}", s.name(), s.count)));
            for (e, ticks, amp) in &v.effects {
                println!("兼容桥试玩 效果 {e:?} 剩 {ticks} 刻 amplifier {amp}");
            }
        }
        println!("兼容桥试玩 做完 {} 步（共 {} 步），出错 {} 处", p.at, p.script.len(), p.errors);
        self.renderer.as_mut().unwrap().want_shot();
    }
}

impl BridgePlay {
    fn new(script: Vec<Do>, view: Option<(DVec3, DVec3)>, errors: u32) -> Self {
        Self { script, at: 0, last: u64::MAX, since: None, done: None, view, before: (0, 0), shot: false, errors, furniture: None }
    }
}
