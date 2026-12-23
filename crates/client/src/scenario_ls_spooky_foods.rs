//! ls-spooky-foods 能力在 client 层的场景测试（openspec 变更 mod-item-blockentity，任务 3.3，
//! 规格 `openspec/changes/mod-item-blockentity/specs/ls-spooky-foods/spec.md`）。由子代理写。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//! 其余 ls-spooky-foods 场景在 `mods/ls_spooky_foods` 的测试里。
//!
//! 约定：
//! - 要像游戏启动那样装全部模组（`modlist::ALL`），测试本体用 [`with_game_mods`] 在子进程里跑：子进程里最先调
//!   `hooks::load(规则目录, None)`（`modlist::start(None, …)`），模组 jar 从 `paths::mods()`（`run/mods/`）读；
//!   规则目录用 `modtest::RulesDir`（`rmc-test-*`，用完删掉）。写法照 `scenario_mcwwindows.rs`。
//! - 吃东西走真实输入：按住使用键（`it.use_down = true`），每刻调 `Interact::tick`。写法照 `scenario_item_behavior.rs`
//!   的 `Rig`，这里自己写一份。
//! - 名字是游戏里显示的名字：`Gui::item_name`（英文 `en_us`）；期望值从 jar 里的 `en_us.json` 读。
//! - 模型、贴图：物品模型定义按 `assets::resource::item_model` 找，模型的 `layer0` 贴图从 jar 读得出来，过程中不写
//!   "找不到、用缺失贴图"的警告（`world::log::Capture`）。原版 jar 用 `assets::find_jar(None)`，找不到时测试失败。
//! - 期望值一律来自规格。

use crate::gui::Gui;
use crate::gui::screen::Tab;
use crate::interact::Interact;
use crate::inventory::{Inventory, Slot, Stack};
use crate::testkit::{Flat, nobody};
use glam::DVec3;
use modtest::RulesDir;
use sim::level::Level;
use sim::mob::Mobs;
use sim::player::{GameMode, Player};
use world::BlockId;
use world::blocks::reg;

// ---------------- 辅助 ----------------

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_LS_SPOOKY_FOODS_CHILD";

/// 模组 id。
const MOD: &str = "ls_spooky_foods";

/// `run/mods/` 里这个模组的 jar。
const JAR: &str = "ls_spooky_foods-1.0.3-neoforge-26.3.jar";

/// 规格里的 14 个物品（不带前缀）。
const ITEMS: [&str; 14] = [
    "ashen_apple",
    "creeper_cake",
    "ender_egg",
    "fireball_lollipop",
    "frozen_rotten_flesh",
    "magma_cookie",
    "mud_bread",
    "phantom_ghast_drink",
    "rotten_apple",
    "sculk_steak",
    "skeleton_bone_broth",
    "slimy_honeycomb",
    "spider_eye_soup",
    "spoiled_chicken_bowl",
];

/// 子进程里像游戏启动那样装全部模组再跑 `body`；父进程把同一个测试二进制当子进程再跑一遍（只跑这一个测试），
/// 退出码不是 0 就失败。`test` 写 `module_path!()` 加 `::` 加测试函数名。
fn with_game_mods(test: &str, body: impl FnOnce()) {
    // 测试二进制里的测试名不带 crate 名
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    if std::env::var(CHILD).as_deref() == Ok(name) {
        let rules = RulesDir::new();
        crate::hooks::load(rules.path(), None).unwrap_or_else(|e| panic!("装不上游戏的模组：{e}"));
        body();
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, name)
        .output()
        .expect("跑不起子进程");
    let text = |b: &[u8]| String::from_utf8_lossy(b).to_string();
    print!("{}", text(&out.stdout));
    eprint!("{}", text(&out.stderr));
    let ran = text(&out.stdout).contains("1 passed") || text(&out.stdout).contains("1 failed");
    assert!(ran, "子进程里没有跑到测试 {name}");
    assert!(out.status.success(), "测试 {name} 在子进程里失败了（输出见上）");
}

/// 物品的背包编号；`minecraft:` 开头的原版物品也认不带命名空间的写法。查不到直接失败。
fn item(full: &str) -> BlockId {
    reg()
        .item(full)
        .or_else(|| full.strip_prefix("minecraft:").and_then(|s| reg().item(s)))
        .unwrap_or_else(|| panic!("注册表里查不到物品 {full}"))
}

fn stack(full: &str, n: u8) -> Stack {
    Stack::new(item(full), n)
}

fn spooky(name: &str) -> String {
    format!("{MOD}:{name}")
}

/// 一个生存玩家、物品栏、测试世界（y < 64 是石头）、Level 和交互状态。
struct Rig {
    p: Player,
    inv: Inventory,
    w: Flat,
    lv: Level,
    it: Interact,
}

impl Rig {
    /// 生存玩家站在 (0.5,64,0.5)，抬头看天（右键打不到方块），饥饿值 `food`、饱和 0，手里（快捷栏第 0 格）是 `hand`。
    fn new(food: i32, hand: Slot) -> Self {
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, -90.0, true);
        p.vitals.food = food;
        p.vitals.saturation = 0.0;
        let mut inv = Inventory::default();
        inv.selected = 0;
        inv.items[0] = hand;
        Self { p, inv, w: Flat::default(), lv: Level::new(1), it: Interact::default() }
    }

    /// 走一刻交互。
    fn tick(&mut self) {
        self.it.tick(&mut self.p, false, &mut self.inv, &mut self.w, &mut self.lv, &mut nobody(&mut Mobs::new(1)));
    }

    fn hand(&self) -> Slot {
        self.inv.items[self.inv.selected]
    }

    /// 按住使用键最多 `max` 刻，手里这一格一变就松开；返回变的那一刻（从 1 数），一直没变是 None。
    fn eat_once(&mut self, max: u32) -> Option<u32> {
        let before = self.hand();
        self.it.use_down = true;
        for t in 1..=max {
            self.tick();
            if self.hand() != before {
                self.it.use_down = false;
                self.tick();
                return Some(t);
            }
        }
        self.it.use_down = false;
        self.tick();
        None
    }

    /// 按住使用键 `n` 刻再松开。
    fn hold(&mut self, n: u32) {
        self.it.use_down = true;
        for _ in 0..n {
            self.tick();
        }
        self.it.use_down = false;
        self.tick();
    }

    /// 物品栏 36 格和副手里某种物品的总数。
    fn total(&self, full: &str) -> u32 {
        let id = item(full);
        self.inv.items.iter().chain(std::iter::once(&self.inv.offhand)).flatten().filter(|s| s.id == id).map(|s| s.count as u32).sum()
    }
}

/// 两个状态相同的世界（饥饿值 10、饱和 0，手里各 1 个），同一刻开始按住使用键，分别吃 `a`、`b`，
/// 返回各自手里这一格第一次变的那一刻。
fn race(a: &str, b: &str) -> (u32, u32) {
    let mut ra = Rig::new(10, Some(stack(a, 1)));
    let mut rb = Rig::new(10, Some(stack(b, 1)));
    let (ha, hb) = (ra.hand(), rb.hand());
    ra.it.use_down = true;
    rb.it.use_down = true;
    let (mut ta, mut tb) = (None, None);
    for t in 1..=80 {
        ra.tick();
        rb.tick();
        if ta.is_none() && ra.hand() != ha {
            ta = Some(t);
        }
        if tb.is_none() && rb.hand() != hb {
            tb = Some(t);
        }
        if ta.is_some() && tb.is_some() {
            break;
        }
    }
    (ta.unwrap_or_else(|| panic!("80 刻内没吃完 {a}")), tb.unwrap_or_else(|| panic!("80 刻内没吃完 {b}")))
}

/// 原版 jar 加上装好的全局模组 jar 表（`modjar::get()`，`hooks::load` 装的）的读取器。
fn game_jar() -> assets::Jar {
    let p = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar），物品模型的父模型在里面");
    assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开原版 jar：{e}")).with_mods(modjar::get())
}

/// 读模型 `name`（带命名空间）的 json。
fn model_json(jar: &assets::Jar, name: &str) -> Option<serde_json::Value> {
    let full = if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") };
    let b = jar.another().read(&assets::asset_path("models", full.trim_start_matches("minecraft:"), ".json")).ok()?;
    serde_json::from_slice(modjar::strip_bom(&b)).ok()
}

/// 平面物品模型（父链里有 `item/generated` / `builtin/generated`）的 `layer0` 贴图名。不是平面物品或没有 `layer0` 时
/// 返回出错说明。
fn layer0(jar: &assets::Jar, model: &str) -> Result<String, String> {
    let mut chain = Vec::new();
    let mut cur = Some(model.to_string());
    while let Some(n) = cur.take().filter(|_| chain.len() < 32) {
        let Some(v) = model_json(jar, &n) else { return Err(format!("模型 {n} 读不出来")) };
        let parent = v["parent"].as_str().map(str::to_string);
        chain.push(v);
        match parent {
            Some(p) if matches!(p.trim_start_matches("minecraft:"), "item/generated" | "builtin/generated") => {
                let mut key = "layer0".to_string();
                for _ in 0..16 {
                    let Some(t) = chain.iter().find_map(|v| v["textures"][key.as_str()].as_str()) else { return Err(format!("模型 {model} 没有贴图 {key}")) };
                    match t.strip_prefix('#') {
                        Some(k) => key = k.to_string(),
                        None => return Ok(t.to_string()),
                    }
                }
                return Err(format!("模型 {model} 的贴图引用成环"));
            }
            Some(p) if p.trim_start_matches("minecraft:").starts_with("builtin/") => return Err(format!("模型 {model} 的父链到了 {p}")),
            p => cur = p,
        }
    }
    Err(format!("模型 {model} 不是平面物品（父链里没有 item/generated）"))
}

// ---------------- 模组和物品注册 ----------------

// ls-spooky-foods / 模组和物品注册 / 模组列表里有它
#[test]
fn 模组列表里有它() {
    with_game_mods(concat!(module_path!(), "::模组列表里有它"), || {
        assert!(modlist::ALL.iter().any(|m| m.id == MOD), "默认的模组列表里应有 {MOD}，有 {:?}", modlist::ALL.iter().map(|m| m.id).collect::<Vec<_>>());
        let hooks = crate::hooks::shared();
        let got: Vec<_> = hooks.jar_resources().iter().filter(|(id, _)| *id == MOD).collect();
        assert_eq!(got, vec![&(MOD, "1.0.3")], "装好后 {MOD} 的版本应是 1.0.3，jar_resources 是 {:?}", hooks.jar_resources());
    });
}

// ls-spooky-foods / 模组和物品注册 / 创造模式物品页
#[test]
fn 创造模式物品页() {
    with_game_mods(concat!(module_path!(), "::创造模式物品页"), || {
        let r = reg();
        let key = "item_group.ls_spooky_foods.spooky_foods";
        // 创造模式物品栏里的每个模组物品页和它的标题键
        let titled: Vec<(Tab, String)> = Tab::all()
            .into_iter()
            .filter_map(|t| match t {
                Tab::Items(i) => r.mod_tabs.iter().find(|m| m.index == i).map(|m| (t, m.title.to_string())),
                _ => None,
            })
            .collect();
        let Some((tab, _)) = titled.iter().find(|(_, k)| k == key) else {
            panic!("创造模式物品栏里应有标题键为 {key} 的一页，模组物品页的标题键是 {:?}", titled.iter().map(|(_, k)| k).collect::<Vec<_>>());
        };
        let items = tab.items();
        let names: Vec<String> = items.iter().map(|&id| r.item_of(id).map_or(format!("#{id}"), |i| i.name.to_string())).collect();
        assert_eq!(items.len(), 14, "这一页应正好 14 个物品，实际是 {names:?}");
        let mut want: Vec<String> = ITEMS.iter().map(|n| spooky(n)).collect();
        let mut got = names.clone();
        want.sort();
        got.sort();
        assert_eq!(got, want, "这一页里应正好是规格里的 14 个物品");
        let first: Vec<String> = ["spider_eye_soup", "creeper_cake", "rotten_apple", "slimy_honeycomb", "skeleton_bone_broth", "ashen_apple", "magma_cookie"].iter().map(|n| spooky(n)).collect();
        assert_eq!(names[..7].to_vec(), first, "前 7 个的顺序不对，整页是 {names:?}");
    });
}

// ls-spooky-foods / 模组和物品注册 / 模型、贴图和名字从 jar 读
#[test]
fn 模型贴图和名字从jar读() {
    with_game_mods(concat!(module_path!(), "::模型贴图和名字从jar读"), || {
        let path = crate::paths::mods().join(JAR);
        assert!(path.is_file(), "这个场景要 {} 在（run/mods/ 里放 {JAR}），找不到", path.display());
        let jars = modjar::get();
        let mj = jars.by_mod(MOD).unwrap_or_else(|| panic!("装好的模组 jar 表里应认出 {MOD}（{}）", path.display()));

        // 模型和贴图：14 个物品各自的物品模型定义、模型、layer0 贴图都从 jar 读到，没有缺失贴图的警告
        let jar = game_jar();
        let mut bad = Vec::new();
        let log = world::log::Capture::start();
        for n in ITEMS {
            let full = spooky(n);
            match resource_model(&jar, &full) {
                Err(e) => bad.push(format!("{full}：{e}")),
                Ok(m) => match layer0(&jar, &m) {
                    Err(e) => bad.push(format!("{full}：{e}")),
                    Ok(t) => {
                        if !t.starts_with(&format!("{MOD}:")) {
                            bad.push(format!("{full}：layer0 贴图 {t} 不在 {MOD} 命名空间"));
                        }
                        if let Err(e) = jar.another().texture(t.trim_start_matches("minecraft:")) {
                            bad.push(format!("{full}：贴图 {t} 读不出来（{e}）"));
                        }
                    }
                },
            }
        }
        bad.extend(log.lines().into_iter().map(|l| format!("警告：{l}")));
        drop(log);
        assert!(bad.is_empty(), "有 {} 处没从 jar 读到或成了缺失贴图：\n{}", bad.len(), bad.join("\n"));

        // 名字：游戏里显示的英文名字和 jar 里 en_us.json 的一样
        let b = mj.read("assets/ls_spooky_foods/lang/en_us.json").expect("jar 里应有 assets/ls_spooky_foods/lang/en_us.json");
        let lang: std::collections::HashMap<String, String> = serde_json::from_slice(modjar::strip_bom(&b)).expect("jar 里的 en_us.json 读不出来");
        let want = lang.get("item.ls_spooky_foods.ashen_apple").expect("jar 的 en_us.json 里应有 item.ls_spooky_foods.ashen_apple");
        let gui = Gui::new(None, None, "en_us");
        assert_eq!(&gui.item_name(item("ls_spooky_foods:ashen_apple")), want, "ls_spooky_foods:ashen_apple 显示的英文名字应和 jar 里的一样");
    });
}

/// 物品 `full` 的物品模型（`resource::item_model`）；是缺失贴图的模型或没有时返回出错说明。
fn resource_model(jar: &assets::Jar, full: &str) -> Result<String, String> {
    match assets::resource::item_model(jar, full) {
        None => Err("没有物品模型定义，或者写法不认识".into()),
        Some(m) if m == "minecraft:builtin/missing" => Err("物品模型是缺失贴图的模型".into()),
        Some(m) => Ok(m),
    }
}

// ---------------- 食物数值 ----------------

// ls-spooky-foods / 食物数值 / 幻翼恶魂饮料不饿也能喝
#[test]
fn 幻翼恶魂饮料不饿也能喝() {
    with_game_mods(concat!(module_path!(), "::幻翼恶魂饮料不饿也能喝"), || {
        let drink = item("ls_spooky_foods:phantom_ghast_drink");
        let mut r = Rig::new(20, Some(stack("ls_spooky_foods:phantom_ghast_drink", 1)));
        r.hold(40);
        assert_ne!(r.hand().map(|s| s.id), Some(drink), "饥饿值 20 按住 40 刻应喝完，手里不该还是 phantom_ghast_drink");
    });
}

// ls-spooky-foods / 食物数值 / 其余的不饿吃不了
#[test]
fn 其余的不饿吃不了() {
    with_game_mods(concat!(module_path!(), "::其余的不饿吃不了"), || {
        let mut r = Rig::new(20, Some(stack("ls_spooky_foods:ashen_apple", 5)));
        r.hold(40);
        assert_eq!(r.hand(), Some(stack("ls_spooky_foods:ashen_apple", 5)), "饥饿值 20 时 ashen_apple 应吃不了，数量不变");
    });
}

// ls-spooky-foods / 食物数值 / 蜘蛛眼汤吃 30 刻
#[test]
fn 蜘蛛眼汤吃30刻() {
    with_game_mods(concat!(module_path!(), "::蜘蛛眼汤吃30刻"), || {
        let (soup, bread) = race("ls_spooky_foods:spider_eye_soup", "minecraft:bread");
        assert_eq!(soup + 2, bread, "蜘蛛眼汤第 {soup} 刻吃完，面包第 {bread} 刻，应早 2 刻");
    });
}

// ---------------- 吃完换成的物品 ----------------

// ls-spooky-foods / 吃完换成的物品 / 饮料喝完剩玻璃瓶
#[test]
fn 饮料喝完剩玻璃瓶() {
    with_game_mods(concat!(module_path!(), "::饮料喝完剩玻璃瓶"), || {
        let mut r = Rig::new(10, Some(stack("ls_spooky_foods:phantom_ghast_drink", 1)));
        assert!(r.eat_once(80).is_some(), "80 刻内没喝完 phantom_ghast_drink");
        assert_eq!(r.hand().map(|s| (s.id, s.count)), Some((item("minecraft:glass_bottle"), 1)), "手里这一格应是 1 个玻璃瓶");
    });
}

// ls-spooky-foods / 吃完换成的物品 / 骨头汤吃完剩碗
#[test]
fn 骨头汤吃完剩碗() {
    with_game_mods(concat!(module_path!(), "::骨头汤吃完剩碗"), || {
        let mut r = Rig::new(10, Some(stack("ls_spooky_foods:skeleton_bone_broth", 1)));
        assert!(r.eat_once(80).is_some(), "80 刻内没吃完 skeleton_bone_broth");
        assert_eq!(r.hand().map(|s| (s.id, s.count)), Some((item("minecraft:bowl"), 1)), "手里这一格应是 1 个碗");
    });
}

// ls-spooky-foods / 吃完换成的物品 / 变质鸡肉碗吃完不剩碗
#[test]
fn 变质鸡肉碗吃完不剩碗() {
    with_game_mods(concat!(module_path!(), "::变质鸡肉碗吃完不剩碗"), || {
        let mut r = Rig::new(10, Some(stack("ls_spooky_foods:spoiled_chicken_bowl", 1)));
        assert_eq!(r.total("minecraft:bowl"), 0);
        assert!(r.eat_once(80).is_some(), "80 刻内没吃完 spoiled_chicken_bowl");
        assert_eq!(r.hand(), None, "手里这一格应是空的");
        assert_eq!(r.total("minecraft:bowl"), 0, "背包里不该多出碗");
    });
}
