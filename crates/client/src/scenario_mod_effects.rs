//! 场景测试：能力 mod-effects 里要客户端的那些（openspec 变更 mod-effects-particles，任务 3.1）。
//!
//! 规格 `openspec/specs/mod-effects/spec.md`。每个测试函数上方的注释按
//! 「能力 / 需求 / 场景名」写。sim 这一层的场景在 `crates/sim/tests/scenario/mod_effects.rs`。
//!
//! 约定：
//! - 要走完整一刻的用 [`Play`]：真的 `Controller::frame`，一次正好走一刻（交互 → 玩家每刻事件 → 世界 → 玩家）；
//!   命令由测试模组 [`ISSUER`] 在玩家每刻事件里交出，和真的模组一样；
//! - 近战用 `testkit::Rig`：左键走 `Interact::tick`；
//! - 图标在画布的顶点里按图集的位置找，贴图是现场拼的假 jar，不读本机文件；
//! - 用到 `rmc_test_a` 的效果或 Spooky Foods 的测试在子进程里跑（注册表是全局的）；
//! - 期望值一律来自规格。

use crate::camera::Controller;
use crate::gui::Gui;
use crate::gui::atlas::Rect;
use crate::gui::canvas::Canvas;
use crate::inventory::{Inventory, Stack};
use crate::options::Act;
use crate::save::{self, PlayerData, WorldData};
use crate::testkit::{Flat, Rig, with_mods, with_test_mods};
use glam::{DVec3, IVec3};
use modapi::client::ClientContent;
use sim::Blocks;
use sim::effect::{EffectFlags, MobEffectInstance};
use sim::hooks::{Cmd, Env, ExplosionInteraction, Hooks, ModDef, PlayerTick, Prio, Registrar, build};
use sim::mob::{Kind, Mobs};
use sim::player::{GameMode, Keys, Player};
use sim::vitals::{Cause, Effect};
use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use world::{AIR, BlockId};

// ---------------- 辅助：走完整一刻 ----------------

thread_local! {
    /// [`ISSUER`] 下一次玩家每刻事件要交出的命令。
    static TODO: RefCell<Vec<Cmd>> = const { RefCell::new(Vec::new()) };
}

/// 在玩家每刻事件里交出 [`TODO`] 里的命令（交完清空）。
const ISSUER: ModDef = ModDef { id: "rmc_test_issuer", deps: &[], init: init_issuer };
fn init_issuer(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| {
        for c in TODO.with(|t| std::mem::take(&mut *t.borrow_mut())) {
            ctx.cmd(c);
        }
    });
}

/// 一局游戏：生存玩家站在 (0.5, 64, 0.5)，y < 64 是石头，中午。
struct Play {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Play {
    fn new(hooks: Arc<Hooks>) -> Self {
        TODO.with(|t| t.borrow_mut().clear());
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.game.lv.set_hooks(hooks.clone());
        c.game.mobs.set_hooks(hooks);
        c.game.place(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
        // 中午
        c.game.time.set(6000.0);
        c.game.time.paused = true;
        // 没有资源索引，也不开声卡
        let fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        let mut g = Self { c, w: Flat::default(), fx };
        g.ticks(3);
        assert!(g.c.game.player.on_ground && g.c.game.player.pos.y == 64.0, "前提：玩家站在地上，实际在 {}", g.c.game.player.pos);
        assert_eq!(g.c.game.player.vitals.health, 20.0, "前提：满血");
        g
    }

    /// 装上 [`ISSUER`] 的一局。
    fn issuing() -> Self {
        Self::new(Arc::new(build(&[&ISSUER], &Env::default()).expect("测试模组应通过启动检查")))
    }

    /// 走一刻。
    fn tick(&mut self) {
        let n = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, n + 1, "前提：一次正好走一刻");
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.tick();
        }
    }

    /// 处理器在这一刻交出命令，走完这一刻。
    fn issue(&mut self, cmds: Vec<Cmd>) {
        TODO.with(|t| *t.borrow_mut() = cmds);
        self.tick();
        assert!(TODO.with(|t| t.borrow().is_empty()), "前提：处理器被调过，命令交出去了");
    }

    fn at(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    /// 从 `lo` 到 `hi`（都含）填成 `id`。
    fn fill(&mut self, lo: IVec3, hi: IVec3, id: BlockId) {
        for p in cells(lo, hi) {
            self.w.0.insert(p.to_array(), id);
        }
    }

    /// 手里拿一个 `name`，抬头看天按住使用键，到手里这一格空了松开。返回时停在吃完的那一刻走完以后。
    fn eat(&mut self, name: &str) {
        self.c.game.player.vitals.food = 10;
        self.c.game.player.vitals.saturation = 0.0;
        self.c.game.player.x_rot = -90.0;
        let slot = self.c.game.inv.selected;
        self.c.game.inv.items[slot] = Some(stack(name));
        assert!(self.c.act(Act::Use, true), "前提：使用键归 Controller 管");
        for _ in 0..80 {
            self.tick();
            if self.c.game.inv.items[slot].is_none() {
                self.c.act(Act::Use, false);
                assert!(self.c.game.player.vitals.food > 10, "前提：{name} 真的吃下去了");
                return;
            }
        }
        panic!("80 刻内没吃完 {name}");
    }
}

fn cells(lo: IVec3, hi: IVec3) -> impl Iterator<Item = IVec3> {
    (lo.x..=hi.x).flat_map(move |x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z))))
}

fn block(name: &str) -> BlockId {
    world::blocks::reg().default_of(name).unwrap_or_else(|| panic!("应有方块 {name}"))
}

fn stack(name: &str) -> Stack {
    Stack::named(name, 1).unwrap_or_else(|| panic!("应有物品 {name}"))
}

/// 玩家身上这种效果的（剩余刻数, 等级）。
fn on(p: &Player, e: Effect) -> Option<(i32, u8)> {
    p.vitals.effects.iter().find(|x| x.0 == e).map(|x| (x.1, x.2))
}

/// `rmc_test_a` 的效果。
fn fx(path: &str) -> Effect {
    Effect::parse(&format!("rmc_test_a:{path}")).unwrap_or_else(|| panic!("按名字找不到效果 rmc_test_a:{path}"))
}

fn inst(e: Effect, ticks: i32, amp: u8) -> MobEffectInstance {
    MobEffectInstance::new(e, ticks, amp)
}

const BOTH: EffectFlags = EffectFlags { visible: true, show_icon: true, ambient: false };

// ---------------- 辅助：假 jar 和画布 ----------------

/// `rmc-test-` 临时目录，丢掉时删（测试失败时也删）。
struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Self {
        Self(save::testkit::temp_root(tag))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_jar(path: &Path, entries: &[(&str, Vec<u8>)]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).expect("建 jar"));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in entries {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(bytes).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
}

/// 一张 18×18 图标的像素；`k` 不同图就不同，每个像素也不同。
fn pixels(k: u8) -> Vec<u8> {
    (0..18u8).flat_map(|y| (0..18u8).flat_map(move |x| [x * 14, y * 14, k, 255])).collect()
}

fn png18(k: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 18, 18);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().expect("写 png 头").write_image_data(&pixels(k)).expect("写 png 像素");
    out
}

/// 假的原版 jar：效果的底图、急迫和速度的图标。放在 `dir` 的子目录里，扫模组 jar 时扫不到。
fn vanilla(dir: &Path) -> assets::Jar {
    let d = dir.join("vanilla");
    std::fs::create_dir_all(&d).expect("建目录");
    let p = d.join("client.jar");
    let t = "assets/minecraft/textures";
    let names = [format!("{t}/gui/sprites/hud/effect_background.png"), format!("{t}/mob_effect/haste.png"), format!("{t}/mob_effect/speed.png")];
    let list: Vec<_> = names.iter().enumerate().map(|(i, n)| (n.as_str(), png18(i as u8 + 1))).collect();
    write_jar(&p, &list);
    assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开假的原版 jar：{}", e.0))
}

/// 临时的 `rmc_test_a` 模组 jar（两个效果的图标、中文名字），装成全局的模组 jar 表。只能在子进程里调。
fn install_mod_jar(dir: &Path) {
    let toml = b"modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0.0\"\n".to_vec();
    let entries = [
        ("META-INF/neoforge.mods.toml", toml),
        ("assets/rmc_test_a/textures/mob_effect/bleeding.png", png18(100)),
        ("assets/rmc_test_a/textures/mob_effect/marked.png", png18(101)),
        ("assets/rmc_test_a/lang/zh_cn.json", "{\"effect.rmc_test_a.bleeding\": \"测试流血\"}".as_bytes().to_vec()),
    ];
    write_jar(&dir.join("rmc_test_a.jar"), &entries);
    let jars = modjar::Jars::scan(dir).unwrap_or_else(|e| panic!("扫测试 jar 失败：{e}"));
    assert!(jars.by_mod("rmc_test_a").is_some(), "前提：认出了测试 jar");
    modjar::install(jars).unwrap_or_else(|e| panic!("装模组 jar 表失败：{e}"));
}

/// 按真的 HUD 入口画一帧，返回画布。
fn draw(g: &mut Gui, p: &Player) -> Canvas {
    let mut cv = Canvas::new(2.0, g.atlas.white);
    g.draw_hud_layers(&mut cv, &crate::modclient::ClientPlayer::new(p, &Inventory::default()),ClientContent::of(&Hooks::empty()), 0.0, false);
    cv
}

fn icon_rect(g: &mut Gui, name: &str) -> Rect {
    g.tex(name).unwrap_or_else(|| panic!("应取得到贴图 {name}"))
}

/// 用贴图 `r` 画的方片的左上角（GUI 坐标），按画的先后。
fn drawn(cv: &Canvas, r: Rect) -> Vec<[f32; 2]> {
    let (x0, y0, x1, y1) = (r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32);
    cv.verts
        .chunks(6)
        .filter(|q| q.iter().all(|v| v.uv[0] >= x0 && v.uv[0] <= x1 && v.uv[1] >= y0 && v.uv[1] <= y1))
        .map(|q| [0, 1].map(|i| q.iter().map(|v| v.pos[i]).fold(f32::MAX, f32::min) / cv.scale))
        .collect()
}

/// 画布上的全部顶点（位置、贴图坐标、颜色），比两帧用。
fn verts(cv: &Canvas) -> Vec<([f32; 2], [f32; 2], [f32; 4])> {
    cv.verts.iter().map(|v| (v.pos, v.uv, v.color)).collect()
}

// ---------------- 加效果的命令和开关 ----------------

/// 按住前进走 20 刻，走了多远。
fn walked(effect: Option<MobEffectInstance>) -> f64 {
    let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    (p.y_rot, p.x_rot, p.on_ground) = (0.0, 0.0, true);
    if let Some(e) = effect {
        p.add_effect(e);
    }
    let w = Flat::default();
    for _ in 0..20 {
        p.tick(&w, Keys { forward: true, ..Default::default() }, &Default::default());
    }
    p.pos.z - 0.5
}

// mod-effects / 加效果的命令和开关 / 关掉图标就不画
#[test]
fn 关掉图标就不画() {
    let t = Temp::new("effect-icon");
    let mut g = Gui::new(Some(vanilla(&t.0)), None, "en_us");
    g.size = (320.0, 240.0);
    let (haste, speed) = (inst(Effect::Haste, 600, 0), inst(Effect::Speed, 600, 0));
    let player = |list: &[MobEffectInstance]| {
        let mut p = Player::new(DVec3::ZERO, GameMode::Survival);
        list.iter().for_each(|e| p.add_effect(*e));
        p
    };
    let (hr, sr) = (icon_rect(&mut g, "mob_effect/haste"), icon_rect(&mut g, "mob_effect/speed"));

    // 对照：只有急迫；两个都开着图标时画两个
    let alone = draw(&mut g, &player(&[haste]));
    let want = drawn(&alone, hr);
    assert_eq!(want.len(), 1, "只有急迫时画一个急迫图标：{want:?}");
    let both = draw(&mut g, &player(&[speed, haste]));
    assert_eq!((drawn(&both, hr).len(), drawn(&both, sr).len()), (1, 1), "对照：都开着图标时两个都画");
    assert_ne!(drawn(&both, hr), want, "对照：先有速度时急迫往旁边让一格");

    // 速度关了图标，不管先加哪个，画出来的都和只有急迫时一样（底图也不多）
    let hidden = speed.show_icon(false);
    for list in [[haste, hidden], [hidden, haste]] {
        let p = player(&list);
        assert!(p.vitals.has(Effect::Speed) && p.vitals.has(Effect::Haste), "前提：两个效果都在身上");
        let cv = draw(&mut g, &p);
        assert!(drawn(&cv, sr).is_empty(), "关了图标的速度不该画");
        assert_eq!(drawn(&cv, hr), want, "急迫的位置应和只有急迫时一样");
        assert_eq!(verts(&cv), verts(&alone), "整帧应和只有急迫时一样");
    }

    // 速度照常生效
    let (none, shown, off) = (walked(None), walked(Some(speed)), walked(Some(hidden)));
    assert!(none > 1.0 && shown > none * 1.05, "前提：速度让人走得更快（{none} → {shown}）");
    assert_eq!(off, shown, "关了图标的速度应和开着时走得一样快");
}

// ---------------- 图标和名字从模组 jar 读 ----------------

// mod-effects / 图标和名字从模组 jar 读 / 从 jar 里读出图标和名字
// （jar 是现场拼的，不读本机文件，所以测试名里不写 jar）
#[test]
fn 从模组包读出图标和名字() {
    with_test_mods(concat!(module_path!(), "::从模组包读出图标和名字"), || {
        let t = Temp::new("effect-mod-pack");
        install_mod_jar(&t.0);
        let mut g = Gui::new(Some(vanilla(&t.0).with_mods(modjar::get())), None, "zh_cn");
        let e = fx("bleeding");
        let img = g.texture_pixels(&e.icon()).expect("按图标的名字应取得到贴图");
        assert_eq!((img.width, img.height), (18, 18));
        assert_eq!(img.pixels, pixels(100), "像素应和 jar 里的一样");
        assert!(g.tex(&e.icon()).is_some(), "界面画图标的入口也应取得到");
        assert_eq!(g.tr(&e.key()), "测试流血", "应是 zh_cn.json 里写的文字");
    });
}

// mod-effects / 图标和名字从模组 jar 读 / 中性的排下面
#[test]
fn 中性的排下面() {
    with_test_mods(concat!(module_path!(), "::中性的排下面"), || {
        let t = Temp::new("effect-rows");
        install_mod_jar(&t.0);
        let mut g = Gui::new(Some(vanilla(&t.0).with_mods(modjar::get())), None, "en_us");
        g.size = (320.0, 240.0);
        let marked = fx("marked");
        let mut p = Player::new(DVec3::ZERO, GameMode::Survival);
        p.add_effect(inst(Effect::Haste, 600, 0));
        p.add_effect(inst(marked, 600, 0));
        let cv = draw(&mut g, &p);
        let (hr, mr) = (icon_rect(&mut g, "mob_effect/haste"), icon_rect(&mut g, &marked.icon()));
        let (h, m) = (drawn(&cv, hr), drawn(&cv, mr));
        assert_eq!((h.len(), m.len()), (1, 1), "两个图标各画一次");
        // 26.3 Hud：不是 isBeneficial() 的往下 26；两排各自从最右边排起
        assert_eq!(m[0][1] - h[0][1], 26.0, "marked 应在急迫下面一排：{h:?} {m:?}");
        assert_eq!(m[0][0], h[0][0], "两排各自从最右边排起：{h:?} {m:?}");
        assert!(h[0][1] < 26.0, "急迫应在第一排：{h:?}");
    });
}

// ---------------- 效果的存档 ----------------

/// 把玩家和生物写进 `root/w`，走真的存盘。
fn write_world(root: &Path, p: &Player, mobs: &Mobs) {
    let world = WorldData::capture("rmc-test", 7, 0.0, PlayerData::capture(p, &Inventory::default()), &crate::game::Drops::new(), Default::default(), mobs);
    save::testkit::write(root, "w", &Default::default(), world).expect("存档应写成");
}

/// 读回 `root/w` 的玩家和生物。
fn read_world(root: &Path) -> (Player, Mobs) {
    let l = save::open(root, "w").unwrap_or_else(|e| panic!("读档不应报错：{e}"));
    let d = l.world.as_ref().expect("应有世界数据");
    let mut p = Player::new(DVec3::ZERO, GameMode::Survival);
    d.player.as_ref().expect("应有房主").restore_vitals(&mut p);
    let mut mobs = Mobs::new(1);
    d.restore_mobs(&mut mobs);
    (p, mobs)
}

/// 改 `root/w/world.json`。
fn edit_json(root: &Path, f: impl FnOnce(&mut serde_json::Value)) {
    let path = root.join("w").join("world.json");
    let mut v = serde_json::from_slice(&std::fs::read(&path).expect("读 world.json")).expect("world.json 是 JSON");
    f(&mut v);
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).expect("写 world.json");
}

// mod-effects / 效果的存档 / 存了再读一样
#[test]
fn 存了再读一样() {
    with_test_mods(concat!(module_path!(), "::存了再读一样"), || {
        let t = Temp::new("effect-save");
        let bleeding = fx("bleeding");
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        p.add_effect(inst(bleeding, 200, 1).show_icon(false).ambient(true));
        p.add_effect(inst(Effect::Speed, 100, 0));
        let mut mobs = Mobs::new(1);
        let cow = mobs.spawn(Kind::Cow, DVec3::new(3.5, 64.0, 0.5), false, false);
        let i = mobs.find(cow).expect("牛在");
        mobs.list[i].effects.push(inst(Effect::Poison, 60, 0).visible(false).ambient(true));
        write_world(&t.0, &p, &mobs);

        let (q, back) = read_world(&t.0);
        assert_eq!(q.vitals.effects, [(bleeding, 200, 1), (Effect::Speed, 100, 0)], "玩家的效果、剩余刻数、等级");
        assert_eq!(q.vitals.effect_flags(bleeding), EffectFlags { visible: true, show_icon: false, ambient: true }, "bleeding 关了图标、是信标这类给的");
        assert_eq!(q.vitals.effect_flags(Effect::Speed), BOTH, "速度两个开关都开");
        assert_eq!(back.list.len(), 1, "一头牛");
        assert_eq!(back.list[0].kind, Kind::Cow);
        assert_eq!(back.list[0].effects, [inst(Effect::Poison, 60, 0).visible(false).ambient(true)], "牛的中毒 60 刻等级 0、关了粒子");
    });
}

// mod-effects / 效果的存档 / 旧存档照常能读
#[test]
fn 旧存档照常能读() {
    let t = Temp::new("effect-old-save");
    // 版本 3 时真存下来的样本，再填上规格里的速度和一头照那时的字段写的牛
    save::testkit::copy_sample("save-v3-chest", &t.0, "w");
    edit_json(&t.0, |v| {
        let vitals = v["player"]["vitals"].as_object_mut().expect("样本里有玩家的 vitals");
        assert!(!vitals.contains_key("effect_flags"), "前提：旧记录没有新字段");
        vitals.insert("effects".into(), serde_json::json!([["speed", 100, 1]]));
        v["mobs"] = serde_json::json!([{ "kind": "cow", "pos": [3.5, 64.0, 0.5], "yaw": 0.0, "health": 10.0, "age": 0, "love": 0, "variant": 0, "color": 0, "flags": 0 }]);
    });
    let (p, mobs) = read_world(&t.0);
    assert_eq!(p.vitals.effects, [(Effect::Speed, 100, 1)]);
    assert_eq!(p.vitals.effect_flags(Effect::Speed), BOTH, "粒子和图标都开着");
    assert_eq!(mobs.list.len(), 1, "牛应读得出来");
    assert!(mobs.list[0].effects.is_empty(), "生物没有效果");
}

// mod-effects / 效果的存档 / 没注册的效果跳过
#[test]
fn 没注册的效果跳过() {
    let t = Temp::new("effect-gone");
    let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    p.add_effect(inst(Effect::Speed, 100, 0));
    let mut mobs = Mobs::new(1);
    let cow = mobs.spawn(Kind::Cow, DVec3::new(3.5, 64.0, 0.5), false, false);
    let i = mobs.find(cow).expect("牛在");
    mobs.list[i].effects.push(inst(Effect::Poison, 60, 0));
    write_world(&t.0, &p, &mobs);
    // 玩家和牛身上各多一个这次没注册的效果，排在前面；玩家的那个还关了图标
    save::testkit::edit_host(&t.0, "w", |v| {
        let vitals = &mut v["vitals"];
        vitals["effects"].as_array_mut().expect("玩家的效果").insert(0, serde_json::json!(["gone_mod:thing", 300, 0]));
        vitals["effect_flags"] = serde_json::json!([["gone_mod:thing", true, false]]);
    });
    edit_json(&t.0, |v| {
        v["mobs"][0]["effects"].as_array_mut().expect("牛的效果").insert(0, serde_json::json!(["gone_mod:thing", 300, 0, true, true]));
    });
    let (q, back) = read_world(&t.0);
    assert_eq!(q.vitals.effects, [(Effect::Speed, 100, 0)], "玩家只有速度");
    assert_eq!(q.vitals.effect_flags(Effect::Speed), BOTH);
    assert_eq!(back.list.len(), 1, "牛还在");
    assert_eq!(back.list[0].effects, [inst(Effect::Poison, 60, 0)], "需求「其余照常读」：牛只剩中毒");
}

// ---------------- 虚弱 ----------------

/// 蓄满力的生存玩家（`weak` 时有虚弱等级 0）手里拿 `held`，平砍一下面前的牛，返回牛掉了多少血。
fn hit_cow(held: Option<Stack>, weak: bool) -> f32 {
    let mut r = Rig::new(Arc::new(Hooks::empty()), GameMode::Survival);
    let slot = r.inv.selected;
    r.inv.items[slot] = held;
    if weak {
        r.p.add_effect(inst(Effect::Weakness, 600, 0));
        assert_eq!(on(&r.p, Effect::Weakness), Some((600, 0)), "前提：有虚弱等级 0");
    }
    // 换上手里的东西会清掉蓄力，拿着等一秒多蓄满（铁剑要 12.5 刻）
    for _ in 0..25 {
        r.tick();
    }
    let cow = r.mob_ahead(Kind::Cow, false);
    let before = r.mob(cow).expect("牛在").health;
    assert_eq!(before, 10.0, "前提：满血的牛是 10 点血");
    assert!(r.it.hands.attack_strength() >= 20, "前提：蓄满力");
    r.left_click();
    assert!(r.it.hands.attack_strength() < 20, "前提：这一下真的打出去了");
    before - r.mob(cow).expect("牛还在").health
}

// mod-effects / 虚弱 / 虚弱减伤害
#[test]
fn 虚弱减伤害() {
    assert_eq!(hit_cow(Some(stack("iron_sword")), false), 6.0, "前提：没有虚弱时铁剑 6 点");
    assert_eq!(hit_cow(Some(stack("iron_sword")), true), 2.0, "有虚弱时牛掉 2 点血");
}

// mod-effects / 虚弱 / 空手打不出伤害
#[test]
fn 空手打不出伤害() {
    assert_eq!(hit_cow(None, false), 1.0, "前提：没有虚弱时空手 1 点");
    assert_eq!(hit_cow(None, true), 0.0, "有虚弱时牛的血量不变");
}

// ---------------- 延后执行命令 ----------------

// mod-effects / 延后执行命令 / 重生后玩家命令丢掉
// （sim 那边测的是 `modtest::Game` 的重生；这里是 client 真的每刻循环和 `Controller::respawn`）
#[test]
fn 客户端重生后玩家命令丢掉() {
    let p = IVec3::new(5, 64, 5);
    let gold = block("gold_block");
    let after = || vec![Cmd::After { ticks: 10, cmds: vec![Cmd::AddEffect(inst(Effect::Speed, 600, 0)), Cmd::SetBlock(p, gold)] }];

    // 对照：没死的话第 10 刻两条都执行
    let mut g = Play::issuing();
    g.issue(after());
    g.ticks(9);
    assert_eq!((on(&g.c.game.player, Effect::Speed), g.at(p)), (None, AIR), "对照：第 9 刻还没执行");
    g.tick();
    assert!(g.c.game.player.vitals.has(Effect::Speed), "对照：第 10 刻有速度");
    assert_eq!(g.at(p), gold, "对照：第 10 刻换成金块");

    let mut g = Play::issuing();
    g.issue(after());
    g.ticks(4);
    g.c.game.player.hurt(Cause::Magic, f32::MAX);
    assert!(!g.c.game.player.alive(), "前提：玩家死了");
    g.tick();
    assert_eq!(g.at(p), AIR, "前提：死的时候还没执行");
    g.c.respawn();
    for _ in 0..10 {
        g.tick();
        assert!(g.c.game.player.alive(), "前提：重生后活着");
        assert_eq!(on(&g.c.game.player, Effect::Speed), None, "重生后的玩家没有速度");
    }
    assert_eq!(g.at(p), gold, "世界命令照常执行");
}

// ---------------- 爆炸的命令 ----------------

// mod-effects / 爆炸的命令 / 不动方块的爆炸伤生物
#[test]
fn 不动方块的爆炸伤生物() {
    let boom = DVec3::new(20.5, 64.5, 0.5);
    let (lo, hi) = (IVec3::new(12, 58, -8), IVec3::new(29, 70, 8));
    // 返回：旁边 2 格的牛、远处的牛剩的血，变了的方块数
    let run = |interaction| {
        let mut g = Play::issuing();
        // 泥土比石头好炸，方块要是会被动到就一定看得出来
        g.fill(IVec3::new(17, 60, -3), IVec3::new(24, 63, 4), block("dirt"));
        let near = g.c.game.mobs.spawn(Kind::Cow, DVec3::new(22.5, 64.0, 0.5), false, false);
        let far = g.c.game.mobs.spawn(Kind::Cow, DVec3::new(50.5, 64.0, 0.5), false, false);
        let before: Vec<_> = cells(lo, hi).map(|p| g.at(p)).collect();
        g.issue(vec![Cmd::Explode { pos: boom, power: 4.0, interaction }]);
        let changed = cells(lo, hi).zip(before).filter(|(p, b)| g.at(*p) != *b).count();
        let hp = |id| g.c.game.mobs.get(id).expect("刚炸完，牛（或者它的尸体）还在").health;
        (hp(near), hp(far), changed)
    };
    let (near, far, changed) = run(ExplosionInteraction::None);
    assert!(near < 10.0, "旁边 2 格的牛应掉血，还有 {near}");
    assert_eq!(far, 10.0, "30 格外的牛不掉血");
    assert_eq!(changed, 0, "周围的方块都没变");
    // 对照：同一处换成 TNT 的，方块会被炸掉
    assert!(run(ExplosionInteraction::Tnt).2 > 0, "对照：TNT 的应炸掉方块");
}

// mod-effects / 爆炸的命令 / 炸伤玩家
#[test]
fn 炸伤玩家() {
    let mut g = Play::issuing();
    let pos = g.c.game.player.pos;
    g.issue(vec![Cmd::Explode { pos, power: 2.0, interaction: ExplosionInteraction::Tnt }]);
    assert!(g.c.game.player.vitals.health < 20.0, "生存玩家应掉血，还有 {}", g.c.game.player.vitals.health);
}

// ---------------- Spooky Foods 吃完后的其余分支 ----------------

fn with_spooky(test: &str, body: impl FnOnce()) {
    let m = modlist::ALL.iter().copied().find(|m| m.id == "ls_spooky_foods").expect("模组列表里应有 ls_spooky_foods");
    with_mods(test, &[m], body);
}

// mod-effects / Spooky Foods 吃完后的其余分支 / 苦力怕蛋糕爆炸但炸不伤自己
#[test]
fn 苦力怕蛋糕炸不伤自己() {
    with_spooky(concat!(module_path!(), "::苦力怕蛋糕炸不伤自己"), || {
        let mut g = Play::new(crate::hooks::shared());
        let (lo, hi) = (IVec3::new(-4, 58, -4), IVec3::new(4, 63, 4));
        let dirt = block("dirt");
        g.fill(lo, hi, dirt);
        g.eat("ls_spooky_foods:creeper_cake");
        assert_eq!(g.c.game.player.vitals.health, 20.0, "吃完那一刻血量不变");
        // 之后一秒里也不掉（掉进坑里、爆炸晚一刻才结算都算）
        for t in 1..=20 {
            g.tick();
            assert_eq!(g.c.game.player.vitals.health, 20.0, "吃完后第 {t} 刻血量不变");
        }
        let gone = cells(lo, hi).filter(|p| g.at(*p) != dirt).count();
        assert!(gone > 0, "脚下应有方块被炸掉");
        assert_eq!(g.at(IVec3::new(0, 63, 0)), AIR, "脚下那格泥土应被炸掉");
    });
}

// mod-effects / Spooky Foods 吃完后的其余分支 / 岩浆曲奇先着火后抗火
// （mods 那边只查了交出的命令；点燃在 client 执行，这里走客户端的吃完和每刻）
#[test]
fn 岩浆曲奇先着火后抗火() {
    with_spooky(concat!(module_path!(), "::岩浆曲奇先着火后抗火"), || {
        // 当刻：只走交互，着火还没有开始往下数
        let mut r = Rig::new(crate::hooks::shared(), GameMode::Survival);
        r.p.vitals.food = 10;
        r.p.x_rot = -90.0;
        let slot = r.inv.selected;
        r.inv.items[slot] = Some(stack("ls_spooky_foods:magma_cookie"));
        r.it.use_down = true;
        let done = (0..80).any(|_| {
            r.tick();
            r.inv.items[slot].is_none()
        });
        assert!(done, "80 刻内没吃完");
        assert!(r.p.vitals.fire >= 300, "当刻着火应不少于 300 刻，实际 {}", r.p.vitals.fire);
        assert_eq!(on(&r.p, Effect::FireResistance), None, "当刻没有抗火");

        let mut g = Play::new(crate::hooks::shared());
        g.eat("ls_spooky_foods:magma_cookie");
        for t in 1..80 {
            g.tick();
            assert_eq!(on(&g.c.game.player, Effect::FireResistance), None, "第 {t} 刻还没有抗火");
        }
        g.tick();
        // 加上是 540；加上的同一刻里玩家的效果可能已经走过一次
        let got = on(&g.c.game.player, Effect::FireResistance).expect("80 刻后应有抗火");
        assert!(matches!(got, (539..=540, 1)), "应是 540 刻等级 1，实际 {got:?}");
    });
}
