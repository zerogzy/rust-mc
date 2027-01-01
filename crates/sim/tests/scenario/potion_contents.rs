//! 场景测试：potion-contents 在 sim 这一层的部分（openspec 变更 vanilla-extra-potions，specs/potion-contents/spec.md）。
//!
//! 测试用的瞬时效果和药水见 `modtest::testpotion`。瞬时效果每个测试程序都有；药水是单独的模组 `testpotion::MOD`，
//! 登记了会改变 `set_potion` 的行为，不能装进这个程序共用的注册表，而注册表一个进程只能装一次。所以要登记过的药水的测试用
//! [`with_potions`]：把这个测试二进制当子进程再跑一遍，只跑这一个测试，在那里装上它。
//!
//! 场景里写的 `minecraft:` 药水换成 `rmc_test_a:` 下效果一样的：迅捷是 `rush`，神龟是 `shell`，水瓶是 `still`。
//! 用真的 `minecraft:` 药水、药水标签和僵尸的那几条在 `mods/vanilla_extra/tests/scenario/potions.rs`。
//!
//! 期望值来自规格；效果的颜色来自 26.3 `MobEffects`：速度 0x33EBFF、缓慢 0x8BAFE0、抗性提升 0x9146F0。

use glam::DVec3;
use modtest::commandhost::{CommandGame, error_args};
use modtest::testpotion::{self, InstantCall, POTIONS, clear_instant_calls, instant_calls};
use modtest::{Game, RulesDir, modjar, stack};
use sim::alchemy::{Potion, PotionContents, registered};
use sim::commands::nbt::Tag;
use sim::commands::snbt;
use sim::components::{self, get};
use sim::effect::MobEffectInstance;
use sim::hooks::{Cmd, Env, Hooks, ModDef, Registrar, build};
use sim::item::{Name, Stack};
use sim::mob::Kind;
use sim::vitals::Effect;
use std::collections::BTreeMap;
use std::io::Write;

/// `PotionContents.BASE_POTION_COLOR`。
const BASE: u32 = 0x385DC6;
const CONTENTS: &str = "minecraft:potion_contents";

// ---------------- 辅助 ----------------

/// 子进程的标记。
const CHILD: &str = "RMC_TEST_POTIONS_CHILD";

/// 在装了 `testpotion::MOD` 的进程里跑 `body`；`test` 是调它的测试函数的名字。
fn with_potions(test: &str, body: fn()) {
    if std::env::var_os(CHILD).is_some() {
        modtest::install_test_mods_with(&[&testpotion::MOD]);
        return body();
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([format!("potion_contents::{test}").as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("跑不起子进程");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    print!("{stdout}");
    eprint!("{stderr}");
    assert!(stdout.contains("1 passed") || stdout.contains("1 failed"), "子进程里没有跑到测试 {test}");
    assert!(out.status.success(), "测试 {test} 在子进程里失败了（输出见上）");
}

fn tag(s: &str) -> Tag {
    snbt::parse(s).unwrap_or_else(|e| panic!("{s} 不是 SNBT：{e:?}"))
}

/// `/give @s <item>`，得到手里那一叠。
fn give(item: &str) -> Stack {
    let mut g = CommandGame::new();
    g.ok(&format!("give @s {item}"));
    g.host.items[0].clone().unwrap_or_else(|| panic!("{item}：手里应有东西"))
}

fn contents(s: &Stack) -> &PotionContents {
    PotionContents::of(s).unwrap_or_else(|| panic!("应有药水内容：{:?}", components::of_stack(s)))
}

fn potion(id: &str) -> Potion {
    Potion::parse(id).unwrap_or_else(|| panic!("按 id 找不到药水 {id}"))
}

fn inst(e: Effect, ticks: i32, amp: u8) -> MobEffectInstance {
    MobEffectInstance::new(e, ticks, amp)
}

/// 没有药水、只有另加的效果。
fn custom(effects: &[MobEffectInstance]) -> PotionContents {
    PotionContents { custom_effects: effects.to_vec(), ..Default::default() }
}

/// 用这个模组建事件总线。
fn try_build(m: &ModDef) -> Result<Hooks, String> {
    modtest::install_test_mods();
    let rules = RulesDir::new();
    build(&[m], &Env { rules_dir: rules.path().to_path_buf() })
}

fn build_err(m: &ModDef) -> String {
    match try_build(m) {
        Ok(_) => panic!("模组 {} 应该建不起事件总线", m.id),
        Err(e) => e,
    }
}

// ---------------- 登记药水 ----------------

fn init_long_rush(r: &mut Registrar) {
    r.potion("long_rush", "rush", &[inst(Effect::Speed, 9600, 0)]);
}

static LONG_RUSH: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_long_rush };

fn init_twice(r: &mut Registrar) {
    r.potion("twice", "a", &[inst(Effect::Speed, 100, 0)]);
    r.potion("twice", "b", &[]);
}

static TWICE: ModDef = ModDef { id: "rmc_test_potion_dup", deps: &[], init: init_twice };

fn init_bad_path(r: &mut Registrar) {
    r.potion("Bad Path", "a", &[]);
}

static BAD_PATH: ModDef = ModDef { id: "rmc_test_potion_path", deps: &[], init: init_bad_path };

// potion-contents / 登记药水 / 登记后按 id 找得到（事件总线里的表）
#[test]
fn registered_potion_is_in_the_bus() {
    let hooks = try_build(&LONG_RUSH).expect("建得起来");
    let list = registered(&hooks);
    assert_eq!(list.len(), 1, "只登记了一种");
    assert_eq!((list[0].id.as_str(), list[0].name), ("rmc_test_a:long_rush", "rush"));
    assert_eq!(list[0].effects, [inst(Effect::Speed, 9600, 0)]);
}

// potion-contents / 登记药水 / 登记后按 id 找得到（装好以后）
#[test]
fn registered_potion_found_by_id() {
    with_potions("registered_potion_found_by_id", || {
        let p = potion("rmc_test_a:long_rush").get();
        assert_eq!((p.id.as_str(), p.name), ("rmc_test_a:long_rush", "rush"));
        assert_eq!(p.effects, [inst(Effect::Speed, 9600, 0)]);
        assert!(Potion::parse("rmc_test_a:nosuch").is_none(), "没登记过的找不到");
    });
}

// potion-contents / 登记药水 / 同名登记两次启动失败
#[test]
fn registering_twice_fails() {
    let e = build_err(&TWICE);
    assert!(e.contains("twice") && e.contains("rmc_test_potion_dup"), "错误里应有药水和模组 id，实际：{e}");
}

// potion-contents / 登记药水（需求正文：路径不合法时启动失败）
#[test]
fn bad_path_fails() {
    let e = build_err(&BAD_PATH);
    assert!(e.contains("Bad Path") && e.contains("rmc_test_potion_path"), "错误里应有药水和模组 id，实际：{e}");
}

// ---------------- 药水内容的写法 ----------------

// potion-contents / 药水内容的写法 / 三种写法叠得到一起（省掉 `minecraft:` 的那种在 vanilla_extra）
#[test]
fn short_and_full_forms_are_the_same() {
    with_potions("short_and_full_forms_are_the_same", || {
        let [short, full] = [r#""rmc_test_a:rush""#, r#"{potion:"rmc_test_a:rush"}"#].map(|v| give(&format!("rmc_test_a:flask[potion_contents={v}]")));
        assert_eq!(components::of_stack(&short), components::of_stack(&full), "组件完全一样");
        assert!(short.same(&full), "叠得到一起");
        assert_eq!(get(&short, CONTENTS), Some(tag(r#"{potion:"rmc_test_a:rush"}"#)));
        // 模组自己造的（PotionContents.createItemStack）也一样
        assert!(potion("rmc_test_a:rush").stack(short.id, 1).same(&short), "和 Potion::stack 造的叠得到一起");
    });
}

// potion-contents / 药水内容的写法（需求正文：四项都能写）
#[test]
fn all_four_fields() {
    with_potions("all_four_fields", || {
        let s = give(r#"rmc_test_a:flask[potion_contents={potion:"rmc_test_a:rush",custom_color:255,custom_effects:[{id:"slowness",duration:400,amplifier:3}],custom_name:"mix"}]"#);
        let want = PotionContents {
            potion: Some(potion("rmc_test_a:rush")),
            custom_color: Some(255),
            custom_effects: vec![inst(Effect::Slowness, 400, 3)],
            custom_name: Some("mix".into()),
        };
        assert_eq!(*contents(&s), want);
        // 药水自己的效果在前，另加的在后（PotionContents.getAllEffects）
        assert_eq!(want.all_effects().collect::<Vec<_>>(), [inst(Effect::Speed, 3600, 0), inst(Effect::Slowness, 400, 3)]);
    });
}

// potion-contents / 药水内容的写法 / 没有这种药水
#[test]
fn unknown_potion_is_an_error() {
    with_potions("unknown_potion_is_an_error", || {
        for v in [r#""nosuch""#, r#"{potion:"nosuch"}"#] {
            let mut g = CommandGame::new();
            let line = format!("give @s rmc_test_a:flask[potion_contents={v}]");
            let e = g.run(&line).error.unwrap_or_else(|| panic!("{line} 应报错"));
            let args = error_args(&e);
            assert!(args.iter().any(|a| a.contains("minecraft:nosuch")), "{line} 的报错里应有 minecraft:nosuch：{e:?}");
            assert_eq!(g.host.items[0], None, "没给东西");
        }
    });
}

// potion-contents / 药水内容的写法 / 存档里认不出的药水
#[test]
fn unknown_potion_in_a_save_is_kept() {
    with_potions("unknown_potion_in_a_save_is_kept", || {
        let saved = r#"{"minecraft:potion_contents":{potion:"gone_mod:thing"}}"#;
        // 存档读物品走 components::load
        let comps = components::load(saved);
        assert_eq!(components::save(&comps), tag(saved).to_string(), "写回去和读进来的一样");
        // 联机发的是同样的文字，对面用 try_load 读，读不懂会断开，所以留着的也要读得回来
        assert_eq!(components::try_load(saved, usize::MAX), Some(comps.clone()), "联机的入口也读得懂");
        let s = Stack { comps, ..stack("rmc_test_a:flask", 1) };
        let c = contents(&s);
        assert_eq!(c.potion, None, "当成没有药水");
        assert!(!c.has_effects(), "没有效果");
        assert_eq!(c.all_effects().count(), 0);
        assert_eq!(c.color(), BASE);
    });
}

// ---------------- 药水的颜色 ----------------

// potion-contents / 药水的颜色 / 一种效果、几种效果按等级加权、自定颜色、水瓶（登记过的药水）
#[test]
fn colours_of_registered_potions() {
    with_potions("colours_of_registered_potions", || {
        let color = |v: &str| contents(&give(&format!("rmc_test_a:flask[potion_contents={v}]"))).color();
        assert_eq!(color(r#""rmc_test_a:rush""#), 0x33EBFF, "迅捷");
        assert_eq!(color(r#""rmc_test_a:shell""#), 0x8D82E6, "神龟");
        assert_eq!(color(r#"{potion:"rmc_test_a:rush",custom_color:16711680}"#), 0xFF0000, "自定颜色");
        assert_eq!(color(r#""rmc_test_a:still""#), BASE, "水瓶");
        // 另加的效果一起算：速度等级 0、缓慢等级 3，(0x33+4×0x8B)/5、(0xEB+4×0xAF)/5、(0xFF+4×0xE0)/5
        assert_eq!(color(r#"{potion:"rmc_test_a:rush",custom_effects:[{id:"slowness",duration:400,amplifier:3}]}"#), 0x79BBE6, "药水加另加的");
    });
}

// potion-contents / 药水的颜色 / 几种效果按等级加权
#[test]
fn colour_is_weighted_by_level() {
    let c = custom(&[inst(Effect::Slowness, 400, 3), inst(Effect::Resistance, 400, 2)]);
    let mix = |a: u32, b: u32| (4 * a + 3 * b) / 7;
    let want = mix(0x8B, 0x91) << 16 | mix(0xAF, 0x46) << 8 | mix(0xE0, 0xF0);
    assert_eq!(c.color(), want, "实际 {:06X}", c.color());
}

// potion-contents / 药水的颜色（需求正文：只算冒粒子的效果，一个都没有时是底色，写了 custom_color 就用它）
#[test]
fn hidden_effects_do_not_colour() {
    let slow = inst(Effect::Slowness, 400, 3).visible(false);
    assert_eq!(custom(&[inst(Effect::Speed, 100, 0), slow]).color(), 0x33EBFF, "不冒粒子的不算");
    assert_eq!(custom(&[slow]).color(), BASE, "都不冒粒子");
    assert_eq!(PotionContents::default().color(), BASE, "空的");
    assert_eq!(PotionContents { custom_color: Some(0), ..custom(&[slow]) }.color(), 0, "写了黑色就是黑色");
}

// ---------------- 瞬时效果 ----------------

fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[], rules.path()).expect("建得起来");
    clear_instant_calls();
    // 不够自然回血（要 18），也不会饿掉血
    g.player.vitals.food = 17;
    g.player.vitals.saturation = 0.0;
    g.player.vitals.health = 10.0;
    (g, rules)
}

fn fx(path: &str) -> Effect {
    Effect::parse(&format!("rmc_test_a:{path}")).unwrap_or_else(|| panic!("找不到效果 {path}"))
}

// potion-contents / 瞬时效果 / 当场作用、不留在身上
#[test]
fn instant_effect_on_a_player() {
    let (mut g, _r) = game();
    g.apply(vec![Cmd::InstantEffect { effect: fx("mend"), amplifier: 0, scale: 1.0 }]);
    assert_eq!(g.player.vitals.health, 14.0, "当场加 4");
    assert!(g.player.vitals.effects.is_empty(), "不留在身上");
    assert_eq!(instant_calls(), [InstantCall { effect: "mend", amplifier: 0, scale: 1.0, inverted: false, mob: None }]);
    // 走多少刻也只作用一次；强度一半：6 / 2
    g.apply(vec![Cmd::InstantEffect { effect: fx("smite"), amplifier: 0, scale: 0.5 }]);
    g.live(30);
    assert_eq!(g.player.vitals.health, 11.0, "扣 3，只扣一次");
    assert!(g.player.vitals.effects.is_empty(), "不留在身上");
    assert_eq!(instant_calls().len(), 2);
    // 不是瞬时的不归它管
    g.apply(vec![Cmd::InstantEffect { effect: Effect::Speed, amplifier: 0, scale: 1.0 }]);
    assert!(g.player.vitals.effects.is_empty());
}

// potion-contents / 瞬时效果 / 加到身上的每刻作用
#[test]
fn stored_instant_effect_applies_every_tick() {
    let (mut g, _r) = game();
    g.player.vitals.health = 2.0;
    let cow = g.mobs.spawn(Kind::Cow, DVec3::new(3.5, 64.0, 0.5), false, false);
    g.mobs.get_mut(cow).expect("牛在世界里").health = 1.0;
    g.apply(vec![Cmd::AddEffect(inst(fx("mend"), 3, 0)), Cmd::AddMobEffect { mob: cow, effect: inst(fx("mend"), 2, 0) }]);
    assert_eq!(g.player.vitals.health, 2.0, "加上的当时还没作用");
    g.live(5);
    assert_eq!(g.player.vitals.health, 14.0, "3 刻，每刻加 4");
    assert!(g.player.vitals.effects.is_empty(), "到时间就没了");
    g.mob_ticks(5);
    let m = g.mob(cow).expect("牛还在");
    assert_eq!((m.health, m.effects.is_empty()), (9.0, true), "2 刻，每刻加 4");
    assert_eq!(instant_calls().iter().filter(|c| c.mob.is_none()).count(), 3);
    assert_eq!(instant_calls().iter().filter(|c| c.mob == Some(cow)).count(), 2);
}

// potion-contents / 瞬时效果 / 当场作用、不留在身上（给生物；反过来的僵尸在 vanilla_extra）
#[test]
fn instant_effect_on_a_mob() {
    let (mut g, _r) = game();
    let cow = g.mobs.spawn(Kind::Cow, DVec3::new(3.5, 64.0, 0.5), false, false);
    let i = g.mobs.find(cow).expect("牛在世界里");
    g.mobs.list[i].health = 2.0;
    g.apply(vec![Cmd::AddMobEffect { mob: cow, effect: inst(fx("mend"), 1, 0) }]);
    g.mob_ticks(5);
    let m = g.mob(cow).expect("牛还在");
    assert_eq!(m.health, 6.0, "加 4，只加一次");
    assert!(m.effects.is_empty(), "不留在身上");
    assert_eq!(instant_calls(), [InstantCall { effect: "mend", amplifier: 0, scale: 1.0, inverted: false, mob: Some(cow) }]);
    assert_eq!(g.player.vitals.health, 10.0, "玩家没跟着变");
}

// potion-contents / 瞬时效果 / 命令给瞬时效果（`minecraft:instant_health` 在 vanilla_extra）
#[test]
fn effect_command_gives_an_instant_effect() {
    let mut g = CommandGame::new();
    clear_instant_calls();
    g.host.game.player.vitals.food = 17;
    g.host.game.player.vitals.health = 10.0;
    g.ok("effect give @s rmc_test_a:mend 1 1");
    g.host.game.live(3);
    let v = &g.host.game.player.vitals;
    assert_eq!(v.health, 18.0, "等级 1 加 8");
    assert!(v.effects.is_empty(), "不留在身上");
    assert_eq!(instant_calls().len(), 1);
    // computeDurationInTicks：写的秒数当刻数用，没写是 1 刻
    for (args, times) in [("", 1), (" 3", 3)] {
        clear_instant_calls();
        g.ok(&format!("effect give @s rmc_test_a:mend{args}"));
        g.host.game.live(6);
        assert_eq!(instant_calls().len(), times, "effect give @s rmc_test_a:mend{args}");
    }
}

// ---------------- 战利品函数设药水 ----------------

/// 掷 `rolls` 次、每次一个 `flask` 的表，带这些函数。
fn table(rolls: u32, modifier: &str) -> String {
    format!(r#"{{pools:[{{rolls:{rolls},entries:[{{type:"minecraft:item",name:"rmc_test_a:flask",modifier:{modifier}}}]}}]}}"#)
}

/// 掷一次这张表，得到掉在地上的。
fn roll(table: &str) -> Vec<Stack> {
    let mut g = CommandGame::new();
    g.ok(&format!("loot spawn ~ ~ ~ loot {table}"));
    g.host.drops.iter().map(|d| d.stack.clone()).collect()
}

/// 每种药水各掷到几个；每一叠都要是登记过的药水。
fn tally(list: &[Stack]) -> BTreeMap<&'static str, u32> {
    let mut n = BTreeMap::new();
    for s in list {
        let p = contents(s).potion.unwrap_or_else(|| panic!("没有药水：{:?}", components::of_stack(s)));
        *n.entry(p.get().id.as_str()).or_default() += 1;
    }
    n
}

// potion-contents / 战利品函数设药水 / 设成指定的（`/loot` 掷的表）
#[test]
fn set_potion_in_a_command_table() {
    with_potions("set_potion_in_a_command_table", || {
        let got = roll(&table(1, r#"{type:"minecraft:set_potion",id:"rmc_test_a:long_rush"}"#));
        let want = give(r#"rmc_test_a:flask[potion_contents="rmc_test_a:long_rush"]"#);
        let [got] = &got[..] else { panic!("应掉一个：{got:?}") };
        assert_eq!(contents(&got).potion, Some(potion("rmc_test_a:long_rush")));
        assert_eq!(components::of_stack(&got), components::of_stack(&want), "组件和 /give 造的一样");
        assert!(got.same(&want));
        // PotionContents.withPotion：别的几项留着
        let set = r#"[{type:"minecraft:set_components",components:{"minecraft:potion_contents":{potion:"rmc_test_a:rush",custom_color:255}}},{type:"minecraft:set_potion",id:"rmc_test_a:long_rush"}]"#;
        let got = roll(&table(1, set));
        let [got] = &got[..] else { panic!("应掉一个：{got:?}") };
        assert_eq!(*contents(&got), PotionContents { potion: Some(potion("rmc_test_a:long_rush")), custom_color: Some(255), ..Default::default() });
    });
}

// potion-contents / 战利品函数设药水 / 设成指定的（模组 jar 里的表）
#[test]
fn set_potion_in_a_jar_table() {
    with_potions("set_potion_in_a_jar_table", || {
        let dir = RulesDir::new();
        let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";
        let table = r#"{"type":"minecraft:chest","pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"rmc_test_a:flask",
            "modifier":{"type":"minecraft:set_potion","id":"rmc_test_a:long_rush"}}]}]}"#;
        let mut z = zip::ZipWriter::new(std::fs::File::create(dir.path().join("rmc-test-a.jar")).expect("建 jar"));
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, text) in [("META-INF/neoforge.mods.toml", toml), ("data/rmc_test_a/loot_table/chests/flask.json", table)] {
            z.start_file(name, opt).expect("写 zip 条目");
            z.write_all(text.as_bytes()).expect("写 zip 条目");
        }
        z.finish().expect("写完 zip");
        let jars = modjar::Jars::scan(dir.path()).expect("扫假 jar");
        let hooks = try_build(&testpotion::MOD).expect("建事件总线");
        let rules = sim::rules::build_with(&jars, &hooks.data_types());
        let got = rules.roll_table("rmc_test_a:chests/flask", None, &mut || 0.5);
        let [got] = &got[..] else { panic!("应掉一个：{got:?}") };
        let want = give(r#"rmc_test_a:flask[potion_contents="rmc_test_a:long_rush"]"#);
        assert!(got.same(&want), "组件和 /give 造的一样，实际 {:?}", components::of_stack(&got));
    });
}

// potion-contents / 战利品函数设药水 / 从标签里抽（这里 options 写成一串 id；写标签的在 vanilla_extra）
#[test]
fn set_random_potion_from_options() {
    with_potions("set_random_potion_from_options", || {
        let n = tally(&roll(&table(2000, r#"{type:"minecraft:set_random_potion",options:["rmc_test_a:rush","rmc_test_a:shell"]}"#)));
        assert_eq!(n.keys().copied().collect::<Vec<_>>(), ["rmc_test_a:rush", "rmc_test_a:shell"], "只有名单里的，每种都抽到过：{n:?}");
        // 等概率：各 1000 个，标准差约 22
        assert!(n.values().all(|n| (850..=1150).contains(n)), "两种应差不多一样多：{n:?}");
    });
}

// potion-contents / 战利品函数设药水（需求正文：没写 `options` 时从登记过的全部里抽）
#[test]
fn set_random_potion_from_all() {
    with_potions("set_random_potion_from_all", || {
        let n = tally(&roll(&table(2000, r#"{type:"minecraft:set_random_potion"}"#)));
        let mut all = POTIONS;
        all.sort();
        assert_eq!(n.keys().copied().collect::<Vec<_>>(), all, "登记过的每种都抽到过：{n:?}");
        // 等概率：各 500 个，标准差约 19
        assert!(n.values().all(|n| (380..=620).contains(n)), "四种应差不多一样多：{n:?}");
    });
}

// ---------------- 物品按内容起名字和摆放 ----------------

/// 物品的名字，不翻译。
fn name(s: &Stack) -> Option<String> {
    components::name(s, &|key, _| key.to_string()).map(|n| n.0)
}

// potion-contents / 物品按内容起名字和摆放 / 名字的先后（`item.minecraft.potion.effect.swiftness` 在 vanilla_extra）
#[test]
fn name_follows_contents_unless_renamed() {
    with_potions("name_follows_contents_unless_renamed", || {
        // 名字是 `rush`，不是 id 里的 `long_rush`
        let plain = give(r#"rmc_test_a:flask[potion_contents="rmc_test_a:long_rush"]"#);
        assert_eq!(name(&plain).as_deref(), Some("item.rmc_test_a.flask.effect.rush"));
        // 铁砧改名写的是 `Stack::title`
        let renamed = Stack { title: Name::new("快"), ..plain };
        assert_eq!(name(&renamed).as_deref(), Some("快"));
        // 命令写的 custom_name 一样
        let named = give(r#"rmc_test_a:flask[potion_contents="rmc_test_a:long_rush",custom_name="快"]"#);
        assert_eq!(name(&named).as_deref(), Some("快"));
        // 行为没给名字的，用物品本来的
        assert_eq!(name(&stack("rmc_test_a:flask", 1)), None);
    });
}
