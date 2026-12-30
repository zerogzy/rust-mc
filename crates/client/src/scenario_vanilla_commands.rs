//! 场景测试：原版命令接到客户端上（openspec 变更 vanilla-commands）：`specs/commands-core/spec.md` 的「聊天栏执行原版命令」
//! 「命令数据随存档保存」，`specs/commands-functions/spec.md` 的「载入和每刻」里要客户端的一个场景。
//! 还有 openspec 变更 commands-entity-data 的 `specs/commands-entities/spec.md`「展示实体的画面」，和命令经客户端宿主改掉落物。
//! 还有 openspec 变更 commands-items 里要客户端、要一局游戏的：带组件的物品和战利品箱随存档、打开箱子才装东西、
//! 规则 `limited_crafting`、带参数的粒子。
//! 命令本身的场景在 `crates/sim/tests/scenario/commands_*.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 聊天栏从 `commands::say` 开始测，它返回的 `Reply::Lines` 就是聊天栏多出来的几行；翻译是假的（[`tr`]），不依赖本机的语言文件；
//! - 存档在系统临时目录的 `rmc-test-` 目录里真的建世界、关掉、重新打开，走 `session::open`、`session::close`，测完删掉。世界是超平坦；
//! - 走刻用游戏每帧的入口 `Controller::frame`，不开声卡。

use crate::camera::Controller;
use crate::commands::{Reply, hints, say};
use crate::display_entities::{Label, Shape, Shown, collect};
use crate::gui::chat::{Chat, WHITE};
use crate::interact::Event;
use crate::testkit::{Flat, in_child};
use ::game::access::Sight;
use ::game::menu::ContainerInput;
use ::game::{Action, PlayerAct, Show};
use glam::{DVec3, IVec3, Mat4, Vec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::{EntityId, ThingKind};
use sim::commands::entities::uuid_text;
use sim::hooks::command::{PermissionLevel, Text, literal};
use sim::hooks::{Env, ModDef, Registrar, build};
use sim::item::Stack;
use sim::player::GameMode;
use sim::uses::Menu;
use std::cell::Cell;
use std::sync::Arc;
use winit::keyboard::KeyCode;

// ---------------- 辅助 ----------------

/// 假翻译：没有参数时 `<键>`，有参数时 `<键:参数,参数>`。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { format!("<{key}>") } else { format!("<{key}:{}>", args.join(",")) }
}

/// 装着这些模组的玩家控制器，玩家站在 (0.5, 64, 0.5)。
fn controller(mods: &[&ModDef]) -> Controller {
    let hooks = build(mods, &Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"));
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    c.game.allow_commands = true;
    c.game.lv.set_hooks(Arc::new(hooks));
    // 补全要先收到命令树
    c.news();
    c
}

/// 发一行，返回聊天栏多出来的几行（文字、颜色）。
fn lines(c: &mut Controller, w: &mut Flat, line: &str) -> Vec<(String, u32)> {
    match say(line, c, w, &tr) {
        Reply::Lines(l) => l,
        Reply::Builtin => panic!("`{line}` 应当直接给出聊天栏的行，却当成了写死的指令"),
    }
}

/// 打开聊天栏，已经打了 `text`，按一次 Tab，返回输入框里的字。
fn tab(c: &Controller, text: &str) -> String {
    let names = |before: &str| hints(before, c);
    let mut chat = Chat::default();
    chat.start(text, &names);
    chat.key(KeyCode::Tab, None, false, false, &mut || None, &names);
    chat.open.as_ref().expect("输入框应开着").edit.text()
}

// ---------------- 聊天栏执行原版命令 ----------------

// commands-core / 聊天栏执行原版命令 / 从聊天栏执行
#[test]
fn chat_runs_vanilla_command() {
    let (mut c, mut w) = (controller(&[]), Flat::default());
    assert_eq!(w.block(0, 70, 0), world::AIR, "前提：(0, 70, 0) 是空气");

    let out = lines(&mut c, &mut w, "/setblock 0 70 0 stone");
    assert_eq!(w.block(0, 70, 0), world::STONE, "(0, 70, 0) 应变成石头");
    // 同模组指令：成功的反馈是白字
    assert_eq!(out, vec![("<commands.setblock.success:0,70,0>".to_string(), WHITE)], "聊天栏应只多一行成功的文字");
}

thread_local! {
    /// 模组的 `/time` 调了几次。执行函数在测试自己的线程里同步调用，并行跑时互不干扰。
    static MOD_TIME: Cell<u32> = const { Cell::new(0) };
}

fn init_time(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("time").executes(|c| {
            MOD_TIME.set(MOD_TIME.get() + 1);
            c.send_success(Text::literal("mod time"));
            Ok(1)
        }));
    });
}

static TIME: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_time };

// commands-core / 聊天栏执行原版命令 / 模组指令优先
#[test]
fn mod_command_wins_over_vanilla() {
    let (mut c, mut w) = (controller(&[&TIME]), Flat::default());
    let vanilla = c.game.cmd.engine.parse("time query time", PermissionLevel::Owners);
    assert!(vanilla.is_ok(), "前提：原版也有 /time");
    MOD_TIME.set(0);

    let out = lines(&mut c, &mut w, "/time");
    assert_eq!(MOD_TIME.get(), 1, "应调模组的执行函数，正好 1 次");
    assert_eq!(out, vec![("mod time".to_string(), WHITE)], "聊天栏里应只有模组的反馈");
}

// commands-core / 聊天栏执行原版命令 / 补全含有原版命令
#[test]
fn completion_includes_vanilla_commands() {
    let c = controller(&[]);
    let has = |list: &[String], want: &str| assert!(list.iter().any(|s| s == want), "候选里应有 {want}：{list:?}");
    has(&hints("", &c), "setblock");
    let after = hints("scoreboard", &c);
    has(&after, "objectives");
    has(&after, "players");

    // 在真的输入框里按 Tab 也补得出来
    assert_eq!(tab(&c, "/setbl"), "/setblock");
    assert_eq!(tab(&c, "/scoreboard obj"), "/scoreboard objectives");
    assert_eq!(tab(&c, "/scoreboard pl"), "/scoreboard players");
}

// ---------------- 展示实体的画面（openspec 变更 commands-entity-data） ----------------

/// `Player` 的 UUID，NBT 里的写法。
const PLAYER_INTS: &str = "[I;-1608632253,-450807400,-1786055591,-2146546415]";

/// 走真的客户端宿主执行一行，不许报错。返回每个执行者的 (成没成, 返回的数)。
fn run(c: &mut Controller, w: &mut Flat, line: &str) -> Vec<(bool, i32)> {
    let out = crate::vanilla_commands::execute(line, PermissionLevel::Owners, c, w);
    assert!(out.error.is_none(), "`{line}` 报错：{:?}", out.error);
    out.results
}

/// 这一帧要画的展示实体，镜头朝 (0, 0)。
fn shown(c: &Controller) -> Vec<Shown> {
    collect(c.game.cmd.engine.things(), (0.0, 0.0), 1.0, 0x3F00_0000)
}

fn near(got: Vec3, want: [f32; 3], what: &str) {
    assert!(got.abs_diff_eq(Vec3::from(want), 1e-5), "{what}：应是 {want:?}，却是 {got}");
}

// commands-entities / 展示实体的画面 / 要画的东西
#[test]
fn collects_block_and_text_displays() {
    let (mut c, mut w) = (controller(&[]), Flat::default());
    run(&mut c, &mut w, r#"summon block_display 1.5 70 2.25 {block_state:"minecraft:stone",transformation:{translation:[0f,0f,0f],left_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],right_rotation:[0f,0f,0f,1f]}}"#);
    run(&mut c, &mut w, "summon marker 2.5 70 2.5");
    run(&mut c, &mut w, "summon interaction 3.5 70 2.5");
    run(&mut c, &mut w, r#"summon text_display -4.5 71 6.75 {text:"hi"}"#);
    assert_eq!(c.game.cmd.engine.things().len(), 4, "前提：四个命令实体都在");

    let s = shown(&c);
    assert_eq!(s.len(), 2, "marker、interaction 不画：{s:?}");
    assert_eq!(s[0].shape, Shape::Block(world::STONE));
    assert_eq!(s[0].pos, DVec3::new(1.5, 70.0, 2.25));
    near(s[0].m.transform_point3(Vec3::ONE), [2.0, 2.0, 2.0], "放大 2 倍的 (1, 1, 1)");
    near(s[0].m.transform_point3(Vec3::ZERO), [0.0; 3], "原点不动，位置只在 pos 里");

    // 没写的照原版的默认值：宽 200、底色 0x40000000、不透明、没有阴影、居中
    let label = Label { text: "hi".into(), color: None, line_width: 200, background: 0x4000_0000, opacity: 255, shadow: false, align: "center".into() };
    assert_eq!(s[1].shape, Shape::Text(label));
    assert_eq!(s[1].pos, DVec3::new(-4.5, 71.0, 6.75));
    assert!(s[1].m.abs_diff_eq(Mat4::IDENTITY, 1e-6), "{:?}", s[1].m);
}

// commands-entities / 展示实体的画面 / 要画的东西
//
// 期望值照 `DisplayRenderer.calculateOrientation` 的 `rotationYXZ(-yaw, pitch, 0)` 手算：偏航 90 绕 Y 转 -90°，
// +Z（朝向 0 的正前方）转到 -X（西），+X 转到 +Z；俯仰 30 先让 +Z 低头 30°。
#[test]
fn display_matrix_carries_entity_rotation() {
    let (mut c, mut w) = (controller(&[]), Flat::default());
    let summon = |rotation: &str| {
        format!(r#"summon block_display 1.5 70 2.5 {{block_state:"minecraft:stone",Rotation:{rotation},transformation:{{translation:[0f,0f,3f],left_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],right_rotation:[0f,0f,0f,1f]}}}}"#)
    };
    run(&mut c, &mut w, &summon("[90f,0f]"));
    run(&mut c, &mut w, &summon("[90f,30f]"));
    let s = shown(&c);
    assert_eq!(s.len(), 2);

    // 平移也跟着实体转：先 transformation、后朝向
    near(s[0].m.transform_point3(Vec3::ZERO), [-3.0, 0.0, 0.0], "平移 (0, 0, 3)");
    near(s[0].m.transform_vector3(Vec3::X), [0.0, 0.0, 2.0], "+X");
    near(s[0].m.transform_vector3(Vec3::Y), [0.0, 2.0, 0.0], "+Y");
    near(s[0].m.transform_vector3(Vec3::Z), [-2.0, 0.0, 0.0], "+Z");
    near(s[0].m.transform_point3(Vec3::ONE), [-5.0, 2.0, 2.0], "(1, 1, 1)");

    // sin 30° = 0.5，cos 30° = 0.8660254
    near(s[1].m.transform_vector3(Vec3::X), [0.0, 0.0, 2.0], "带俯仰的 +X");
    near(s[1].m.transform_vector3(Vec3::Y), [-1.0, 1.732_050_8, 0.0], "带俯仰的 +Y");
    near(s[1].m.transform_vector3(Vec3::Z), [-1.732_050_8, -1.0, 0.0], "带俯仰的 +Z");
}

// commands-entities / 展示实体的画面 / 要画的东西
#[test]
fn item_display_needs_an_item() {
    let (mut c, mut w) = (controller(&[]), Flat::default());
    run(&mut c, &mut w, "summon item_display 1.5 70 2.5");
    assert_eq!(c.game.cmd.engine.things().len(), 1, "前提：没给物品的 item_display 在");
    assert_eq!(shown(&c), [], "没有物品就不画");
    // 没给方块的是空气，也不画
    run(&mut c, &mut w, "summon block_display 1.5 70 2.5");
    assert_eq!(shown(&c), [], "空气不画");

    run(&mut c, &mut w, r#"summon item_display 3.5 70 2.5 {item:{id:"minecraft:diamond",count:2},item_display:"gui"}"#);
    let s = shown(&c);
    assert_eq!(s.len(), 1, "{s:?}");
    let diamond = Stack::named("diamond", 2).expect("应有钻石");
    assert_eq!((&s[0].shape, s[0].pos), (&Shape::Item(diamond, "gui".into()), DVec3::new(3.5, 70.0, 2.5)));
}

/// 玩家站在 (0.5, 64, 0.5) 朝南（+Z）平视，眼睛在 (0.5, 65.62, 0.5)；`interaction` 宽 1、高 1，中心在 (0.5, 65, `z`)。
/// `extra`：别的 NBT，如 `response:1b`。
fn facing_interaction(z: f64, extra: &str) -> (Controller, Flat) {
    let (mut c, mut w) = (controller(&[]), Flat::default());
    run(&mut c, &mut w, &format!("summon interaction 0.5 65 {z:?} {{{extra}}}"));
    c.game.place(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    c.game.lv.time = 1234;
    (c, w)
}

/// 做一个动作，返回这一下挥了几次手。
fn click(c: &mut Controller, w: &mut Flat, a: Action) -> usize {
    c.game.hands_on.events.clear();
    c.game.act(a, w);
    c.game.hands_on.events.iter().filter(|e| matches!(e, Event::Swing | Event::SwingOff)).count()
}

/// 世界里那个 `interaction` 记着的 (`interaction`, `attack`)。
fn clicks(c: &Controller) -> (Option<String>, Option<String>) {
    let t = c.game.cmd.engine.things().iter().find(|t| t.kind == ThingKind::Interaction).expect("应有 interaction");
    let get = |k: &str| t.data.get(k).map(|v| v.to_string());
    (get("interaction"), get("attack"))
}

/// 玩家在这个时刻点的，存成什么样。
fn by_player(time: u64) -> Option<String> {
    Some(format!("{{player:{PLAYER_INTS},timestamp:{time}L}}"))
}

/// 对着 (0, 65, z) 这一格朝北的面右键。
fn use_on(z: i32) -> Action {
    Action::UseItemOn { hit: BlockHit { pos: IVec3::new(0, 65, z), normal: IVec3::NEG_Z, point: DVec3::new(0.5, 65.62, z as f64), inside: false } }
}

/// 开始挖 (0, 65, z) 这一格朝北的面。
fn dig(z: i32) -> Action {
    Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos: IVec3::new(0, 65, z), direction: IVec3::NEG_Z }
}

// commands-entities / 展示实体的画面 / 点 interaction
#[test]
fn clicking_interaction_records_player_and_time() {
    let (mut c, mut w) = facing_interaction(2.5, "");
    assert_eq!(clicks(&c), (None, None), "前提：还没人点过");

    click(&mut c, &mut w, Action::UseItem);
    assert_eq!(clicks(&c), (by_player(1234), None), "右键只记进 interaction");
    c.game.lv.time = 1300;
    click(&mut c, &mut w, Action::Punch);
    assert_eq!(clicks(&c), (by_player(1234), by_player(1300)), "左键只记进 attack");
    // 再点一次，换成新的时间
    c.game.lv.time = 1400;
    click(&mut c, &mut w, Action::UseItem);
    assert_eq!(clicks(&c), (by_player(1400), by_player(1300)));

    // 命令读得到
    let out = lines(&mut c, &mut w, "/data get entity @e[type=interaction,limit=1] interaction.player");
    let want = "<commands.data.entity.query:<entity.minecraft.interaction>,[I; -1608632253, -450807400, -1786055591, -2146546415]>";
    assert_eq!(out, [(want.to_string(), WHITE)]);
    assert_eq!(run(&mut c, &mut w, "data get entity @e[type=interaction,limit=1] attack.timestamp"), [(true, 1300)]);
}

// commands-entities / 展示实体的画面 / 点 interaction（从按键走整帧，不直接调 `Game::act`）
#[test]
fn pressing_buttons_in_a_frame_records_too() {
    let (mut c, mut w) = facing_interaction(2.5, "");
    let mut fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
    let mut frame = |c: &mut Controller, w: &mut Flat| {
        let before = c.game.ticks;
        c.frame(0.05, w, &mut fx);
        assert_eq!(c.game.ticks, before + 1, "前提：走了一刻");
    };
    frame(&mut c, &mut w);
    assert_eq!(clicks(&c), (None, None), "前提：没按就没有记");
    c.interact.press_use();
    frame(&mut c, &mut w);
    let (used, hit) = clicks(&c);
    assert!(used.is_some() && hit.is_none(), "右键：{used:?}、{hit:?}");
    c.interact.press_attack();
    frame(&mut c, &mut w);
    let (still, hit) = clicks(&c);
    assert!(hit.is_some(), "左键没有记");
    assert_eq!(still, used, "左键不动右键记的");
}

// commands-entities / 展示实体的画面 / 点 interaction
#[test]
fn execute_on_selects_who_clicked() {
    let (mut c, mut w) = facing_interaction(2.5, "");
    // 没人点过：后面的不执行
    run(&mut c, &mut w, "execute as @e[type=interaction] on target run tag @s add early");
    run(&mut c, &mut w, "execute as @e[type=interaction] on attacker run tag @s add early");
    click(&mut c, &mut w, Action::UseItem);
    // 右键算 target，不算 attacker
    run(&mut c, &mut w, "execute as @e[type=interaction] on target run tag @s add used");
    run(&mut c, &mut w, "execute as @e[type=interaction] on attacker run tag @s add early");
    click(&mut c, &mut w, Action::Punch);
    run(&mut c, &mut w, "execute as @e[type=interaction] on attacker run tag @s add hit");
    assert_eq!(run(&mut c, &mut w, "execute if entity @a[tag=used,tag=hit,tag=!early]"), [(true, 1)]);
    assert_eq!(run(&mut c, &mut w, "execute if entity @e[type=interaction,tag=!used,tag=!hit]"), [(true, 1)], "标签在玩家头上，不在 interaction 上");
}

// commands-entities / 展示实体的画面 / 点 interaction
#[test]
fn looking_away_does_not_record() {
    let (mut c, mut w) = facing_interaction(2.5, "");
    // 朝北、朝东；朝南但抬头 45°，从盒子上面过去
    for (yaw, pitch) in [(180.0, 0.0), (-90.0, 0.0), (0.0, -45.0)] {
        c.game.place(DVec3::new(0.5, 64.0, 0.5), yaw, pitch);
        click(&mut c, &mut w, Action::UseItem);
        click(&mut c, &mut w, Action::Punch);
        assert_eq!(clicks(&c), (None, None), "偏航 {yaw}、俯仰 {pitch} 没对着它");
    }
    // 盒子的大小照 width、height：调小以后平视从它上面过去（顶在 65.5，眼睛在 65.62）
    c.game.place(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    run(&mut c, &mut w, "data merge entity @e[type=interaction,limit=1] {height:0.5f}");
    click(&mut c, &mut w, Action::UseItem);
    assert_eq!(clicks(&c), (None, None), "高 0.5 时平视对不着");
    run(&mut c, &mut w, "data merge entity @e[type=interaction,limit=1] {height:0.75f}");
    click(&mut c, &mut w, Action::UseItem);
    assert_eq!(clicks(&c), (by_player(1234), None), "高 0.75 时平视对得着");
}

// commands-entities / 展示实体的画面 / 点 interaction
#[test]
fn response_decides_right_click_swing() {
    let (mut c, mut w) = facing_interaction(2.5, "");
    assert_eq!(click(&mut c, &mut w, Action::UseItem), 0, "没有 response，右键不挥手");
    assert_eq!(click(&mut c, &mut w, Action::Punch), 1, "左键总挥手");
    assert_eq!(clicks(&c), (by_player(1234), by_player(1234)), "挥不挥手都要记");

    let (mut c, mut w) = facing_interaction(2.5, "response:1b");
    assert_eq!(click(&mut c, &mut w, Action::UseItem), 1, "response 为真，右键挥手");
    assert_eq!(click(&mut c, &mut w, Action::Punch), 1, "左键总挥手");
    assert_eq!(clicks(&c), (by_player(1234), by_player(1234)));
}

// commands-entities / 展示实体的画面 / 点 interaction
#[test]
fn nearer_block_shields_interaction() {
    // interaction 的盒子从 z = 2 开始；方块在它前面（z = 1）或后面（z = 3）
    let (mut c, mut w) = facing_interaction(2.5, "");
    w.0.insert([0, 65, 1], world::STONE);
    click(&mut c, &mut w, use_on(1));
    assert_eq!(clicks(&c), (None, None), "右键：前面的石头挡着");
    click(&mut c, &mut w, dig(1));
    assert_eq!(clicks(&c), (None, None), "左键：前面的石头挡着");

    let (mut c, mut w) = facing_interaction(2.5, "");
    w.0.insert([0, 65, 3], world::STONE);
    click(&mut c, &mut w, use_on(3));
    assert_eq!(clicks(&c), (by_player(1234), None), "右键：石头在它后面");
    click(&mut c, &mut w, dig(3));
    assert_eq!(clicks(&c), (by_player(1234), by_player(1234)), "左键：石头在它后面");
    assert_eq!(c.game.hands_on.digging().0, false, "点在 interaction 上，没有开始挖后面的石头");
}

// commands-entities / 展示实体的画面 / 点 interaction
//
// 原版比的是准星和方块形状的交点（`LocalPlayer.pick` 里的 `blockHitResult.getLocation()`），不是整格：
// interaction 和台阶在同一格、准星先碰到 interaction 时，左右键都归 interaction。
#[test]
fn interaction_inside_partial_block_cell() {
    let (mut c, mut w) = facing_interaction(2.3, "width:0.4f,height:0.5f");
    run(&mut c, &mut w, "tp @e[type=interaction] 0.5 65.5 2.3");
    w.0.insert([0, 65, 2], world::id_of("stone_slab").expect("应有石台阶"));
    // 低头一点点：在 z = 2.7 碰到台阶顶（y = 65.5），之前在 z = 2.1 先进 interaction 的盒子
    let pitch = (0.12f32 / 2.2).atan().to_degrees();
    c.game.place(DVec3::new(0.5, 64.0, 0.5), 0.0, pitch);
    let eye = DVec3::new(0.5, 64.0 + c.game.player.eye_height_target() as f64, 0.5);
    let hit = sim::collide::pick_block(&w, eye, c.game.player.look_vector().as_dvec3(), 4.5).expect("前提：准星指着台阶");
    assert_eq!((hit.pos, hit.normal), (IVec3::new(0, 65, 2), IVec3::Y), "前提：指着台阶的顶面");
    assert!((hit.point.z - 2.7).abs() < 0.01, "前提：碰到台阶的地方在 interaction 的盒子后面：{}", hit.point);

    click(&mut c, &mut w, Action::UseItemOn { hit });
    assert_eq!(clicks(&c), (by_player(1234), None), "右键：准星先碰到 interaction");
    click(&mut c, &mut w, Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos: hit.pos, direction: hit.normal });
    assert_eq!(clicks(&c), (by_player(1234), by_player(1234)), "左键：准星先碰到 interaction");
}

// commands-entities / 展示实体的画面 / 点 interaction
#[test]
fn interaction_reach() {
    // 盒子的近面离眼睛 = z - 0.5 - 0.5
    for (z, mode, reached) in [
        (3.95, GameMode::Survival, true),
        (4.1, GameMode::Survival, false),
        // 创造模式多 2 格
        (4.1, GameMode::Creative, true),
        (5.95, GameMode::Creative, true),
        (6.1, GameMode::Creative, false),
    ] {
        let (mut c, mut w) = facing_interaction(z, "");
        c.game.player.set_mode(mode);
        click(&mut c, &mut w, Action::UseItem);
        click(&mut c, &mut w, Action::Punch);
        let want = if reached { by_player(1234) } else { None };
        assert_eq!(clicks(&c), (want.clone(), want), "{mode:?}，离 {:.2} 格", z - 1.0);
    }
}

// commands-entities / 展示实体的画面 / 点 interaction
#[test]
fn spectator_does_not_click_interaction() {
    let (mut c, mut w) = facing_interaction(2.5, "response:1b");
    c.game.player.set_mode(GameMode::Spectator);
    click(&mut c, &mut w, Action::UseItem);
    click(&mut c, &mut w, Action::Punch);
    assert_eq!(clicks(&c), (None, None), "旁观模式不记");
    // 换回生存，同样的站位就记
    c.game.player.set_mode(GameMode::Survival);
    click(&mut c, &mut w, Action::UseItem);
    assert_eq!(clicks(&c), (by_player(1234), None));
}

// ---------------- 客户端宿主（openspec 变更 commands-entity-data design.md D4） ----------------

// commands-entities / 掉落物和命令实体 / 召唤和选中掉落物
//
// 引擎里的部分在 `crates/sim/tests/scenario/commands_entities.rs`；这里测命令真的改到游戏的掉落物。
#[test]
fn commands_reach_real_drops() {
    let (mut c, mut w) = (controller(&[]), Flat::default());
    // 正飞向玩家的（捡起来的动画）命令看不见
    c.game.drops.spawn_item(DVec3::new(0.5, 65.0, 0.5), DVec3::ZERO, Stack::named("dirt", 1).expect("应有泥土"), 0);
    c.game.drops.list[0].picked = Some(0);

    run(&mut c, &mut w, r#"summon item 2.5 70 2.5 {Item:{id:"minecraft:stone",count:3},Motion:[0.0d,0.25d,0.0d],PickupDelay:7}"#);
    assert_eq!(c.game.drops.list.len(), 2);
    let i = &c.game.drops.list[1];
    assert_eq!((i.pos, i.delta, i.stack.clone(), i.pickup_delay), (DVec3::new(2.5, 70.0, 2.5), DVec3::new(0.0, 0.25, 0.0), Stack::named("stone", 3).expect("应有石头"), 7));

    assert_eq!(run(&mut c, &mut w, "data merge entity @e[type=item,limit=1] {PickupDelay:100}"), [(true, 1)]);
    assert_eq!(c.game.drops.list[1].pickup_delay, 100);
    assert_eq!(c.game.drops.list[0].pickup_delay, 0, "正被捡起的没动");

    run(&mut c, &mut w, "tp @e[type=item] 5.5 71 -3.5");
    let i = &c.game.drops.list[1];
    assert_eq!((i.pos, i.old, i.old_y), (DVec3::new(5.5, 71.0, -3.5), DVec3::new(5.5, 71.0, -3.5), 71.0), "不从旧位置滑过去");
    assert_eq!((i.stack.count, i.pickup_delay), (3, 100), "挪地方不改别的");

    assert_eq!(run(&mut c, &mut w, "kill @e[type=item]"), [(true, 1)]);
    let left: Vec<_> = c.game.drops.list.iter().map(|i| (i.stack.name(), i.picked)).collect();
    assert_eq!(left, [("dirt", Some(0))], "石头当场没了，只剩正被捡起的");
}

// commands-entities / 实体的 NBT / 读
//
// 文字组件的 `nbt` 配 `entity`（`NbtContents`、`EntityDataSource`）在聊天栏里出字。
#[test]
fn tellraw_shows_entity_nbt() {
    let (mut c, mut w) = (controller(&[]), Flat::default());
    let out = lines(&mut c, &mut w, r#"/tellraw @a {"nbt":"Pos[0]","entity":"@s"}"#);
    assert_eq!(out, [("0.5d".to_string(), WHITE)]);
    // 掉落物也读得到
    run(&mut c, &mut w, r#"summon item 2.5 70 2.5 {Item:{id:"minecraft:stone",count:3}}"#);
    let out = lines(&mut c, &mut w, r#"/tellraw @a {"nbt":"Item.count","entity":"@e[type=item]"}"#);
    assert_eq!(out, [("3".to_string(), WHITE)]);
}

// ---------------- 粒子的参数（openspec 变更 commands-items） ----------------

/// 执行一条 `particle`，照游戏里的路（`Game::settle` 的事件表 → `World::put_particles`）放出来。镜头在玩家眼睛的位置。
fn particles(line: &str) -> crate::entities::World {
    let (mut c, mut w) = (controller(&[]), Flat::default());
    assert_eq!(run(&mut c, &mut w, line), [(true, 1)], "`{line}`");
    let mut world = crate::entities::World::new();
    // 只用原版粒子的一份，不看全局装了什么
    world.fx = crate::particles::Particles::with_kinds(crate::particles::Kinds::new(&sim::hooks::Hooks::shared_empty(), Default::default()));
    let cmds: Vec<_> = c.game.settle(&Sight(&w)).into_iter().filter_map(|s| if let Show::Particles(p) = s { Some(p) } else { None }).collect();
    assert_eq!(cmds.len(), 1, "`{line}` 应交出一条放粒子的命令");
    world.put_particles(&cmds[0], DVec3::new(0.5, 65.62, 0.5));
    world
}

// commands-core / 输出的命令 / 粒子的参数
//
// 石头的方块粒子贴图、物品贴图各给一个别处没有的层号，看碎屑用的是不是石头的。样子一个进程只能设一次，所以在子进程里跑。
// 颜色照 `TerrainParticle`（0.6，石头不染色）、`BreakingItemParticle`（不变暗）。
#[test]
fn block_and_item_particles_are_stone_crumbs() {
    use crate::entities::Kind;
    in_child(concat!(module_path!(), "::block_and_item_particles_are_stone_crumbs"), || {
        const BLOCK_LAYER: u32 = 7;
        const ITEM_LAYER: u32 = 9;
        let mut v = world::visual::fallback();
        v.particle[world::STONE as usize] = (BLOCK_LAYER, 0xFF_FFFF);
        let r = world::blocks::reg();
        let stone = r.item_of(Stack::named("stone", 1).expect("应有石头").id).expect("石头是物品").ident;
        let i = r.items.iter().position(|it| it.ident == stone).expect("物品表里应有石头");
        v.items[i].quads = vec![v.quads.len() as u32];
        v.quads.push(world::visual::Quad { pos: [[0.0; 3]; 4], uv: [[0.0; 2]; 4], layer: ITEM_LAYER, flags: 0, tint: 0xFF_FFFF, pad: 0 });
        world::visual::set(v);
        assert_eq!(world::visual::visuals().particle[world::STONE as usize].0, BLOCK_LAYER, "前提：样子还没设过");

        for (what, kind, layer, color) in [(r#"block{block_state:"stone"}"#, Kind::Block, BLOCK_LAYER, 0.6), (r#"item{item:"stone"}"#, Kind::Crumb, ITEM_LAYER, 1.0)] {
            // 没写个数：就在那个位置放一个
            let world = particles(&format!("particle {what} ~ ~ ~"));
            assert_eq!(world.queued().iter().map(|p| (p.kind, p.layer, p.pos)).collect::<Vec<_>>(), [(kind, layer, DVec3::new(0.5, 64.0, 0.5))], "{what}");
            let world = particles(&format!("particle {what} 0.5 70 0.5 0.1 0.1 0.1 0 20"));
            assert_eq!(world.queued().len(), 20, "{what}：个数照参数");
            for p in world.queued() {
                assert_eq!((p.kind, p.layer), (kind, layer), "{what}");
                assert!(p.color.iter().all(|c| (c - color).abs() < 1e-5), "{what} 的颜色：{:?}", p.color);
            }
            assert_eq!(world.fx.iter().count(), 0, "{what} 只放碎屑，不再放别的");
        }
    });
}

// commands-core / 输出的命令 / 粒子的参数
//
// 范围照 `DustParticle`、`DustParticleBase`、`SingleQuadParticle` 手算：
// 红 = 1 × (0.8～1) × (0.6～1)；大小 = (0.1～0.2) × 0.75 × 2；寿命 = (int)(8 / (0.2～1)) × 2。
#[test]
fn dust_particle_takes_color_and_scale() {
    let world = particles("particle dust{color:[1,0,0],scale:2} 0.5 70 0.5 0.1 0.1 0.1 0 200");
    assert!(world.queued().is_empty(), "不是碎屑");
    let list: Vec<_> = world.fx.iter().collect();
    assert_eq!(list.len(), 200);
    for (id, p) in &list {
        assert_eq!(id.as_str(), "minecraft:dust");
        assert!((0.479..=1.0).contains(&p.color[0]) && p.color[1] == 0.0 && p.color[2] == 0.0, "应是红的：{:?}", p.color);
        assert!((0.1499..=0.3001).contains(&p.quad_size), "大小 {}", p.quad_size);
        assert!((16..=80).contains(&p.lifetime), "寿命 {}", p.lifetime);
    }
    // 没乘倍数时最大 0.15、最长 40 刻
    assert!(list.iter().any(|(_, p)| p.quad_size > 0.2), "倍数要乘到大小上");
    assert!(list.iter().any(|(_, p)| p.lifetime > 40), "倍数要乘到寿命上");
}

// ---------------- 战利品箱（openspec 变更 commands-items） ----------------

/// 数据包的文件：表 `t:a` 一定掉 3 个石头。
const LOOT_PACK: [(&str, &str); 2] = [
    ("pack.mcmeta", r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#),
    ("data/t/loot_table/a.json", r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stone","modifier":{"type":"minecraft:set_count","count":3}}]}]}"#),
];

/// 临时目录，丢掉时（断言失败也算）删掉。
struct TempDir(std::path::PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 装着 [`LOOT_PACK`] 的一局。目录要留到测完。
fn with_loot_pack() -> (Controller, Flat, TempDir) {
    let dir = TempDir(crate::save::testkit::temp_root("commands-loot"));
    for (path, text) in LOOT_PACK {
        let f = dir.0.join("rmc-test-pack").join(path);
        std::fs::create_dir_all(f.parent().expect("应有上级目录")).expect("建数据包目录");
        std::fs::write(f, text).expect("写数据包文件");
    }
    let mut c = controller(&[]);
    c.game.cmd.engine = sim::commands::Commands::new(Some(dir.0.clone()), &c.game.lv.hooks);
    (c, Flat::default(), dir)
}

/// 这一格的方块实体里有什么：(名字, 一共几个)，全是同一种东西；空的是 None。
fn inside(c: &Controller, at: IVec3) -> Option<(&'static str, u32)> {
    let items: Vec<Stack> = c.game.lv.entities[&at].items.iter().flatten().cloned().collect();
    let first = items.first()?.name();
    assert!(items.iter().all(|s| s.name() == first), "应只有一种东西：{items:?}");
    Some((first, items.iter().map(|s| s.count as u32).sum()))
}

/// 开着的界面里一共几个东西。
fn shown_in_menu(c: &Controller) -> u32 {
    c.game.menu.bag.iter().flatten().map(|s| s.count as u32).sum()
}

fn close_menu(c: &mut Controller, w: &mut Flat) {
    let container_id = c.game.menu.id;
    c.game.act(Action::ContainerClose { container_id }, w);
    assert_eq!(c.game.menu.menu, None, "前提：界面关了");
}

// commands-entities / 方块的 NBT / 箱子的战利品表
#[test]
fn opening_loot_chest_fills_it_once() {
    let (mut c, mut w, _dir) = with_loot_pack();
    let at = IVec3::new(2, 70, 2);
    run(&mut c, &mut w, r#"setblock 2 70 2 chest{LootTable:"t:a",LootTableSeed:5L}"#);
    let out = lines(&mut c, &mut w, "/data get block 2 70 2 LootTable");
    assert!(out.len() == 1 && out[0].0.contains("\"t:a\"") && out[0].1 == WHITE, "没打开时读得到表：{out:?}");
    for _ in 0..3 {
        c.game.command_tick(&mut w);
    }
    assert_eq!(inside(&c, at), None, "没打开、只读过，箱子还是空的");

    let chest = w.block(2, 70, 2);
    c.game.open_menu(Menu::Chest(at, None), chest, &mut w);
    assert_eq!(shown_in_menu(&c), 3, "头一次打开，界面里就有东西");
    assert_eq!(inside(&c, at), Some(("stone", 3)));
    assert_eq!(c.game.lv.entities[&at].loot, None, "LootTable 没有了");
    let out = crate::vanilla_commands::execute("data get block 2 70 2 LootTable", PermissionLevel::Owners, &mut c, &mut w);
    assert!(out.error.is_some() || out.results.iter().all(|r| !r.0), "读不到 LootTable 了：{:?}", out.results);

    close_menu(&mut c, &mut w);
    c.game.open_menu(Menu::Chest(at, None), chest, &mut w);
    assert_eq!((shown_in_menu(&c), inside(&c, at)), (3, Some(("stone", 3))), "再打开一次不再装");

    // 拿空了再打开也不再装
    close_menu(&mut c, &mut w);
    c.game.lv.entities.get_mut(&at).expect("箱子应在").items.fill(None);
    c.game.open_menu(Menu::Chest(at, None), chest, &mut w);
    assert_eq!((shown_in_menu(&c), inside(&c, at)), (0, None), "拿空了的不再装");
}

// commands-entities / 方块的 NBT / 箱子的战利品表
//
// 双箱子打开时两半都装（`ChestBlock.MENU_PROVIDER_COMBINER`）。
#[test]
fn opening_double_chest_fills_both_halves() {
    let (mut c, mut w, _dir) = with_loot_pack();
    let (a, b) = (IVec3::new(2, 70, 2), IVec3::new(3, 70, 2));
    for p in [a, b] {
        run(&mut c, &mut w, &format!(r#"setblock {} {} {} chest{{LootTable:"t:a",LootTableSeed:5L}}"#, p.x, p.y, p.z));
    }
    let chest = w.block(2, 70, 2);
    c.game.open_menu(Menu::Chest(a, Some(b)), chest, &mut w);
    assert_eq!(shown_in_menu(&c), 6);
    assert_eq!([inside(&c, a), inside(&c, b)], [Some(("stone", 3)); 2]);
    assert_eq!([&c.game.lv.entities[&a].loot, &c.game.lv.entities[&b].loot], [&None, &None]);
}

// ---------------- 只能合成学会的（openspec 变更 commands-items） ----------------

/// 点一下开着的容器的第 `slot_num` 格；`button_num` 0 左 1 右。
fn click_slot(c: &mut Controller, w: &mut Flat, slot_num: i16, button_num: u8) {
    let container_id = c.game.menu.id;
    c.game.act(Action::ContainerClick { container_id, slot_num, button_num, input: ContainerInput::Pickup }, w);
}

// commands-items / recipe 命令 / 只能合成学会的
//
// 工作台和身上的合成格都试。结果格是第 0 格，合成格从第 1 格开始（`CraftingMenu`、`InventoryMenu`）。
#[test]
fn limited_crafting_needs_the_recipe() {
    let bench = world::id_of("crafting_table").expect("应有工作台");
    let at = IVec3::new(0, 64, 2);
    let sticks = Stack::named("stick", 4);
    assert!(sticks.is_some(), "前提：有木棍");
    // 上下摆两块木板的两格
    for (name, menu, cells) in [("工作台", Some(Menu::Craft(at)), [1, 4]), ("身上的合成格", None, [1, 3])] {
        let (mut c, mut w) = (controller(&[]), Flat::default());
        w.0.insert(at.to_array(), bench);
        match menu {
            Some(m) => c.game.open_menu(m, bench, &mut w),
            None => c.game.open_own(),
        }
        let lay = |c: &mut Controller, w: &mut Flat| {
            assert!(c.game.inv.craft.iter().all(|s| s.is_none()), "前提：{name}里是空的");
            c.game.inv.carried = Stack::named("oak_planks", 2);
            cells.iter().for_each(|&i| click_slot(c, w, i, 1));
            assert_eq!((c.game.inv.carried.clone(), c.game.inv.craft.iter().flatten().count()), (None, 2), "前提：{name}里摆了两块木板");
        };

        c.game.command_tick(&mut w);
        lay(&mut c, &mut w);
        assert_eq!(c.game.menu.result, sticks, "{name}：规则关着，没学会也出");

        run(&mut c, &mut w, "gamerule limited_crafting true");
        c.game.command_tick(&mut w);
        click_slot(&mut c, &mut w, 0, 0);
        assert_eq!((c.game.menu.result.clone(), c.game.inv.carried.clone()), (None, None), "{name}：没学会，出不来、拿不走");
        assert_eq!(c.game.inv.craft.iter().flatten().count(), 2, "{name}：木板没用掉");

        // 学会别的没用
        assert_eq!(run(&mut c, &mut w, "recipe give @s chest"), [(true, 1)]);
        c.game.command_tick(&mut w);
        click_slot(&mut c, &mut w, 0, 0);
        assert_eq!((c.game.menu.result.clone(), c.game.inv.carried.clone()), (None, None), "{name}：只学会了箱子");

        assert_eq!(run(&mut c, &mut w, "recipe give @s stick"), [(true, 1)]);
        c.game.command_tick(&mut w);
        click_slot(&mut c, &mut w, 0, 0);
        assert_eq!(c.game.inv.carried, sticks, "{name}：学会以后做得出 4 根木棍");

        // 忘掉以后又不行，关掉规则就行
        assert_eq!(run(&mut c, &mut w, "recipe take @s stick"), [(true, 1)]);
        c.game.command_tick(&mut w);
        lay(&mut c, &mut w);
        assert_eq!(c.game.menu.result, None, "{name}：忘掉了，又出不来");
        run(&mut c, &mut w, "gamerule limited_crafting false");
        c.game.command_tick(&mut w);
        click_slot(&mut c, &mut w, 0, 0);
        assert_eq!(c.game.inv.carried, sticks, "{name}：关掉规则，没学会也做得出");
    }
}

// ---------------- 存档 ----------------

mod saved {
    use super::*;
    use crate::gui::menu::NewWorld;
    use crate::options::Options;
    use crate::save::{self, testkit::temp_root};
    use crate::session::{self, Config, Info, Opened};
    use sim::mob::Kind;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// 存档根目录下的世界目录名。
    const NAME: &str = "rmc-test-world";

    /// 临时目录里的一个超平坦世界，没有模组。
    struct Game {
        o: Option<Opened>,
        hooks: Arc<sim::hooks::Hooks>,
        pools: Arc<jobs::Pools>,
        options: Options,
        root: PathBuf,
    }

    impl Game {
        fn new(tag: &str) -> Self {
            let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
            Self {
                o: None,
               
                hooks: Arc::new(build(&[], &Env::default()).expect("没有模组的事件总线应建得起来")),
                pools: Arc::new(jobs::build_pools(&topo)),
                options: Options::default(),
                root: temp_root(tag),
            }
        }

        fn dir(&self) -> PathBuf {
            self.root.join(NAME)
        }

        /// 往世界的 `datapacks/rmc-test-pack/` 里写一个文件；打开世界之前写。
        fn write_pack(&self, path: &str, content: &str) {
            let p = self.dir().join("datapacks").join("rmc-test-pack").join(path);
            std::fs::create_dir_all(p.parent().expect("应有上级目录")).expect("建数据包目录");
            std::fs::write(p, content).expect("写数据包文件");
        }

        fn open(&mut self, new: Option<&NewWorld>) {
            assert!(self.o.is_none(), "已经有打开的世界");
            let l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("打不开存档：{e}"));
            assert_eq!(l.world.is_none(), new.is_some(), "前提：新世界还没有 world.json，读档时已经有了");
            let root: &Path = &self.root;
            let cfg = Config { root, view: 2, lod_levels: 1, pools: self.pools.clone(), options: &self.options, seed: 7, preset: "minecraft:flat", settings: None, bench: false, eye: 0.0, start: None, time: None, hooks: self.hooks.clone() };
            self.o = Some(session::open(&cfg, Some(l), new, NAME).expect("打开世界"));
        }

        /// 新建一个世界并打开（超平坦、生存模式、允许作弊）。
        fn create(&mut self) {
            self.open(Some(&NewWorld { name: NAME.into(), seed: 7, creative: false, allow_commands: true, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None }));
        }

        /// 读档打开之前保存过的世界。
        fn reopen(&mut self) {
            self.open(None);
        }

        /// 保存并关闭，等写完。
        fn close(&mut self) {
            let mut o = self.o.take().expect("世界没打开");
            session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
        }

        fn opened(&mut self) -> &mut Opened {
            self.o.as_mut().expect("世界没打开")
        }

        fn camera(&mut self) -> &mut Controller {
            &mut self.opened().camera
        }

        /// 等 (`x`, `z`) 那一列加载好，命令才改得到那里的方块。
        fn load(&mut self, x: i32, z: i32) {
            let start = Instant::now();
            let o = self.opened();
            while !o.streamer.column_loaded(x, z) {
                assert!(start.elapsed() < Duration::from_secs(60), "60 秒了 ({x}, {z}) 还没加载好");
                o.streamer.update((x >> 4, z >> 4), (0.0, 0.0));
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        /// 物品栏里的石头，照格子的次序。
        fn stones(&mut self) -> Vec<Stack> {
            self.camera().game.inv.items.iter().flatten().filter(|s| s.name() == "stone").cloned().collect()
        }

        /// 玩家执行一行，不许报错。
        fn ok(&mut self, line: &str) {
            self.results(line);
        }

        /// 同 [`Self::ok`]，返回每个执行者的 (成没成, 返回的数)。
        fn results(&mut self, line: &str) -> Vec<(bool, i32)> {
            let o = self.opened();
            let out = crate::vanilla_commands::execute(line, PermissionLevel::Owners, &mut o.camera, &mut crate::WorldEdit(&mut o.streamer, &o.lod));
            assert!(out.error.is_none(), "`{line}` 报错：{:?}", out.error);
            out.results
        }

        /// 存好的 `world.json` 里命令数据那一项。
        fn saved_commands(&self) -> serde_json::Value {
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(self.dir().join("world.json")).expect("应有 world.json")).expect("world.json 应是 JSON");
            v.get("commands").expect("world.json 里应有 commands").clone()
        }

        fn score(&mut self, holder: &str, objective: &str) -> Option<i32> {
            self.camera().game.cmd.engine.scoreboard.get(holder, objective)
        }

        /// 活着的猪：编号和 x 坐标，按存档的次序。
        fn pigs(&mut self) -> Vec<(u32, f64)> {
            self.camera().game.mobs.list.iter().filter(|m| m.alive() && m.kind == pig()).map(|m| (m.id, m.pos.x)).collect()
        }

        /// 这只生物在记分板里的名字（它的 UUID）；命令没碰过的还没有 UUID，也就没有分数。
        fn mob_name(&mut self, id: u32) -> Option<String> {
            self.camera().game.cmd.engine.uuid_of(EntityId::Mob(id)).map(uuid_text)
        }

        /// 排着的函数：(名字, 还剩几刻)。
        fn scheduled(&mut self) -> Vec<(String, i64)> {
            let c = self.camera();
            let now = c.game.lv.time as i64;
            c.game.cmd.engine.scheduled().into_iter().map(|(id, at)| (id, at as i64 - now)).collect()
        }
    }

    impl Drop for Game {
        fn drop(&mut self) {
            if let Some(mut o) = self.o.take()
                && let Some(mut s) = o.save.take()
            {
                s.finish();
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn pig() -> Kind {
        Kind::named("pig").expect("应有猪")
    }

    const MCMETA: &str = r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#;

    // commands-core / 命令数据随存档保存 / 存了再读
    #[test]
    fn command_data_survives_reopen() {
        let mut g = Game::new("commands-reopen");
        g.write_pack("pack.mcmeta", MCMETA);
        g.write_pack("data/t/function/f.mcfunction", "scoreboard players add n t 1");
        g.create();
        assert_eq!(g.camera().game.cmd.engine.functions(), ["t:f"], "前提：数据包的函数载入了");

        // 最前面放一头死了的牛：它不进存档，两头猪读档后的编号就和原来不一样
        let cow = Kind::named("cow").expect("应有牛");
        let mobs = &mut g.camera().game.mobs;
        mobs.spawn(cow, DVec3::new(20.5, 64.0, 0.5), false, false);
        mobs.list[0].death = 1;
        mobs.spawn(pig(), DVec3::new(2.5, 64.0, 0.5), false, false);
        mobs.spawn(pig(), DVec3::new(9.5, 64.0, 0.5), false, false);
        let before = g.pigs();
        assert_eq!(before.iter().map(|p| p.1).collect::<Vec<_>>(), [2.5, 9.5], "前提：两头猪");
        // 世界时间不是 0：排期还剩几刻要算对
        g.camera().game.lv.time = 500;

        g.ok("scoreboard objectives add t dummy");
        // 玩家在 x = 0.5，远的是第二头
        g.ok("tag @e[type=pig,sort=furthest,limit=1] add a");
        g.ok("scoreboard players set @e[type=pig,tag=a] t 5");
        g.ok("data merge storage x:y {v:1b}");
        g.ok("schedule function t:f 100t");
        let second = g.mob_name(before[1].0).expect("命令碰过的猪应有 UUID");
        assert_eq!(g.score(&second, "t"), Some(5), "前提：第二头猪 5 分");
        assert_eq!(g.scheduled(), [("t:f".to_string(), 100)], "前提：函数排着");

        g.close();
        g.reopen();

        let after = g.pigs();
        assert_eq!(after.iter().map(|p| p.1).collect::<Vec<_>>(), [2.5, 9.5], "两头猪都应读回来，次序不变");
        assert_ne!(after[1].0, before[1].0, "前提：第二头猪的编号变了，否则测不出分数和标签跟着猪走");
        assert_eq!(g.mob_name(after[1].0), Some(second.clone()), "第二头猪的 UUID 应不变");
        assert_eq!(g.score(&second, "t"), Some(5), "第二头猪的分数应还在");
        assert_eq!(g.camera().game.cmd.engine.scoreboard.holders().cloned().collect::<Vec<_>>(), [second.clone()], "第一头猪没有分数");
        // 选有标签的记上分，看记到了谁头上
        g.ok("scoreboard objectives add tagged dummy");
        g.ok("scoreboard players set @e[tag=a] tagged 1");
        assert_eq!(g.score(&second, "tagged"), Some(1), "第二头猪的标签应还在");
        assert_eq!(g.camera().game.cmd.engine.scoreboard.holders().cloned().collect::<Vec<_>>(), [second], "第一头猪、玩家没有标签");
        assert_eq!(g.camera().game.cmd.engine.storage("x:y").map(|t| t.to_string()).as_deref(), Some("{v:1b}"), "存储应不变");
        assert_eq!(g.scheduled(), [("t:f".to_string(), 100)], "函数应还排着，还剩 100 刻");
    }

    // commands-core / 命令数据随存档保存 / 旧存档
    #[test]
    fn old_save_without_command_data_opens() {
        let mut g = Game::new("commands-old");
        g.create();
        g.camera().game.place(DVec3::new(3.5, 90.0, 4.5), 0.0, 0.0);
        g.ok("scoreboard objectives add t dummy");
        g.ok("scoreboard players set a t 5");
        g.ok("data merge storage x:y {v:1b}");
        g.close();

        // 变成旧存档：去掉命令数据，备份也不留
        let file = g.dir().join("world.json");
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).expect("应有 world.json")).expect("world.json 应是 JSON");
        let gone = v.as_object_mut().expect("world.json 应是对象").remove("commands");
        assert!(gone.is_some(), "前提：存好的 world.json 里有 commands");
        std::fs::write(&file, v.to_string()).expect("写 world.json");
        let bak = g.dir().join("world.json.bak");
        if bak.exists() {
            std::fs::remove_file(&bak).expect("删 world.json.bak");
        }

        g.reopen();
        assert_eq!(g.camera().game.player.pos, DVec3::new(3.5, 90.0, 4.5), "世界应正常打开，玩家在原来的位置");
        let engine = &g.camera().game.cmd.engine;
        assert_eq!(engine.scoreboard.objectives().count(), 0, "记分板应是空的");
        assert_eq!(engine.scoreboard.get("a", "t"), None, "记分板应是空的");
        assert!(engine.storage("x:y").is_none(), "没有命令存储");
        assert!(engine.scheduled().is_empty(), "没有排着的函数");
        // 打开以后命令照常能用
        g.ok("scoreboard objectives add t dummy");
        g.ok("scoreboard players set a t 1");
        assert_eq!(g.score("a", "t"), Some(1));
    }

    // commands-entities / 展示实体的画面 / 存档
    #[test]
    fn command_entities_survive_reopen() {
        let mut g = Game::new("commands-entities");
        g.create();
        g.ok(r#"summon marker 3.5 70 -2.25 {Tags:["m"],data:{k:7}}"#);
        // 三个掉落物：头一个正被捡起，不进存档；带标签的是最后一个，读档后是第二个
        g.ok(r#"summon item 1.5 70 1.5 {Item:{id:"minecraft:gravel",count:1}}"#);
        g.camera().game.drops.list[0].picked = Some(0);
        g.ok(r#"summon item 2.5 70 1.5 {Item:{id:"minecraft:dirt",count:2}}"#);
        g.ok(r#"summon item 4.5 70 1.5 {Item:{id:"minecraft:stone",count:3},Tags:["d"]}"#);

        // 读一遍 NBT，保证都给过 UUID
        g.ok("data get entity @e[type=marker,limit=1] UUID");
        g.ok("data get entity @e[type=item,tag=d,limit=1] UUID");
        let uuids = |g: &mut Game| {
            let game = &g.camera().game;
            let marker = game.cmd.engine.things()[0].id;
            let stone = game.drops.list.iter().find(|i| i.stack.name() == "stone").expect("石头应在").id;
            [EntityId::Thing(marker), EntityId::Item(stone)].map(|id| game.cmd.engine.uuid_of(id).expect("应有 UUID"))
        };
        let before = uuids(&mut g);
        assert_ne!(before[0], before[1], "前提：两个 UUID 不一样");

        g.close();
        let saved = g.saved_commands();
        for key in ["things", "uuids", "extra"] {
            assert!(saved.get(key).is_some(), "有命令实体时应存 {key}：{saved}");
        }
        g.reopen();

        assert_eq!(g.results("execute if entity @e[type=marker]"), [(true, 1)], "marker 应还选得到");
        assert_eq!(g.results("execute if entity @e[type=marker,tag=m]"), [(true, 1)], "marker 的标签应还在");
        assert_eq!(g.results("data get entity @e[type=marker,limit=1] data.k"), [(true, 7)], "marker 的 data 应还在");
        let things = g.camera().game.cmd.engine.things();
        assert_eq!(things.iter().map(|t| (t.kind, t.pos)).collect::<Vec<_>>(), [(ThingKind::Marker, DVec3::new(3.5, 70.0, -2.25))]);

        let drops: Vec<_> = g.camera().game.drops.list.iter().map(|i| (i.stack.name(), i.stack.count)).collect();
        assert_eq!(drops, [("dirt", 2), ("stone", 3)], "前提：正被捡起的没存");
        assert_eq!(uuids(&mut g), before, "UUID 应不变");
        // 用存之前的 UUID 选得到
        assert_eq!(g.results(&format!("execute if entity {}", uuid_text(before[0]))), [(true, 1)]);
        assert_eq!(g.results("execute if entity @e[type=item,tag=d]"), [(true, 1)], "只有一个掉落物有标签");
        assert_eq!(g.results("data get entity @e[type=item,tag=d,limit=1] Item.count"), [(true, 3)], "标签应还在石头上");
    }

    // commands-entities / 展示实体的画面 / 存档
    #[test]
    fn world_without_command_entities_saves_no_entity_keys() {
        let mut g = Game::new("commands-no-entities");
        g.create();
        // 有生物、掉落物，也跑过命令，只是没碰过它们
        g.camera().game.mobs.spawn(pig(), DVec3::new(2.5, 64.0, 0.5), false, false);
        g.camera().game.drops.spawn_item(DVec3::new(4.5, 70.0, 1.5), DVec3::ZERO, Stack::named("stone", 3).expect("应有石头"), 0);
        g.ok("scoreboard objectives add t dummy");
        g.close();

        let saved = g.saved_commands();
        assert!(saved.get("scoreboard").is_some(), "前提：命令数据存了：{saved}");
        for key in ["things", "uuids", "extra"] {
            assert!(saved.get(key).is_none(), "没有命令实体时不该有 {key}：{saved}");
        }
    }

    /// 物品的一个组件，写成 SNBT。
    fn comp(s: &Stack, key: &str) -> Option<String> {
        sim::components::get(s, key).map(|t| t.to_string())
    }

    // commands-items / 物品组件 / 随存档
    #[test]
    fn item_components_survive_reopen() {
        const TAGGED: &str = "stone[custom_data={a:1},max_stack_size=16]";
        let mut g = Game::new("commands-components");
        g.create();
        g.load(2, 2);
        assert_eq!(g.stones(), [], "前提：新玩家没有石头");
        g.ok(&format!("give @s {TAGGED} 10"));
        g.ok(r#"give @s stone[lore=["a"]]"#);
        let at = IVec3::new(2, 70, 2);
        g.ok(r#"setblock 2 70 2 chest{Items:[{Slot:3b,id:"minecraft:stone",count:2,components:{"minecraft:custom_data":{a:1},"minecraft:custom_name":{text:"x",color:"red"}}},{Slot:4b,id:"minecraft:stone",count:5}]}"#);
        let bag = g.stones();
        assert_eq!(bag.iter().map(|s| s.count).collect::<Vec<_>>(), [10, 1], "前提：两种石头各占一格");
        let boxed = g.camera().game.lv.entities[&at].items.clone();
        assert_eq!(boxed.iter().flatten().count(), 2, "前提：箱子里有两叠");

        g.close();
        g.reopen();
        g.load(2, 2);

        // 物品栏里的
        let back = g.stones();
        assert_eq!(back, bag, "物品栏里的应和存之前一样");
        assert_eq!(comp(&back[0], "minecraft:custom_data").as_deref(), Some("{a:1}"));
        assert_eq!(comp(&back[0], "minecraft:max_stack_size").as_deref(), Some("16"));
        assert_eq!(comp(&back[1], "minecraft:lore").as_deref(), Some(r#"["a"]"#));
        // 箱子里的
        let items = g.camera().game.lv.entities[&at].items.clone();
        assert_eq!(items, boxed, "箱子里的应和存之前一样");
        let (tagged, plain) = (items[3].clone().expect("第 3 格应有石头"), items[4].clone().expect("第 4 格应有石头"));
        assert_eq!(comp(&tagged, "minecraft:custom_data").as_deref(), Some("{a:1}"));
        assert_eq!(comp(&tagged, "minecraft:custom_name"), comp(&boxed[3].clone().expect("存之前就有"), "minecraft:custom_name"));
        assert!(comp(&tagged, "minecraft:custom_name").is_some_and(|t| t.contains("red")), "名字的颜色还在");
        assert!(!tagged.same(&plain), "和普通的叠不到一起");

        // 读回来的还照组件叠：普通的另占一格，一样的叠到 16 个为止
        g.ok("give @s stone 3");
        g.ok(&format!("give @s {TAGGED} 8"));
        let mut now: Vec<_> = g.stones().iter().map(|s| (comp(s, "minecraft:custom_data"), comp(s, "minecraft:lore").filter(|l| l != "[]"), s.count)).collect();
        now.sort();
        let (a, lore) = (Some("{a:1}".to_string()), Some(r#"["a"]"#.to_string()));
        assert_eq!(now, [(None, None, 3), (None, lore, 1), (a.clone(), None, 2), (a, None, 16)]);
    }

    // enchantments / 存在物品上 / 存了再读
    #[test]
    fn enchanted_sword_survives_reopen() {
        let want = sim::commands::snbt::parse(r#"{"minecraft:sharpness":5,"minecraft:unbreaking":3}"#).expect("SNBT");
        let mut g = Game::new("enchantments-chest");
        g.create();
        g.load(2, 2);
        let at = IVec3::new(2, 70, 2);
        g.ok(r#"setblock 2 70 2 chest{Items:[{Slot:3b,id:"minecraft:iron_sword",count:1,components:{"minecraft:enchantments":{"minecraft:sharpness":5,"minecraft:unbreaking":3}}}]}"#);
        let sword = g.camera().game.lv.entities[&at].items[3].clone().expect("前提：第 3 格有铁剑");
        assert_eq!((sword.name(), sim::components::get(&sword, "minecraft:enchantments")), ("iron_sword", Some(want.clone())), "前提：存之前附着魔");

        g.close();
        g.reopen();
        g.load(2, 2);

        let items = g.camera().game.lv.entities[&at].items.clone();
        assert_eq!(items.iter().flatten().count(), 1, "箱子里只有这一叠");
        let back = items[3].clone().expect("第 3 格应有铁剑");
        assert_eq!((back.name(), back.count), ("iron_sword", 1));
        assert_eq!(sim::components::get(&back, "minecraft:enchantments"), Some(want));
    }

    // commands-entities / 方块的 NBT / 箱子的战利品表
    //
    // 还没打开的箱子随存档记着 `LootTable`、`LootTableSeed`（`RandomizableContainer.trySaveLootTable`），读档以后打开照样装；
    // 打开过的再存再读不会又装一遍。
    #[test]
    fn unopened_loot_chest_survives_reopen() {
        let mut g = Game::new("commands-loot-chest");
        for (path, text) in LOOT_PACK {
            g.write_pack(path, text);
        }
        g.create();
        g.load(2, 2);
        let at = IVec3::new(2, 70, 2);
        g.ok(r#"setblock 2 70 2 chest{LootTable:"t:a",LootTableSeed:5L}"#);
        g.close();

        g.reopen();
        g.load(2, 2);
        assert_eq!(g.camera().game.lv.entities.get(&at).and_then(|b| b.loot.clone()), Some(("t:a".to_string(), 5)), "表和种子都还在");
        assert_eq!(inside(g.camera(), at), None, "还没打开，箱子是空的");
        // 字符串的返回值是长度
        assert_eq!(g.results("data get block 2 70 2 LootTable"), [(true, 3)]);
        assert_eq!(g.results("data get block 2 70 2 LootTableSeed"), [(true, 5)]);

        let o = g.opened();
        let mut w = crate::WorldEdit(&mut o.streamer, &o.lod);
        let chest = w.block(at.x, at.y, at.z);
        o.camera.game.open_menu(Menu::Chest(at, None), chest, &mut w);
        assert_eq!(inside(g.camera(), at), Some(("stone", 3)), "读档以后打开，照表装 3 个石头");
        g.close();

        g.reopen();
        g.load(2, 2);
        assert_eq!(g.camera().game.lv.entities[&at].loot, None, "打开过的不再记着表");
        assert_eq!(inside(g.camera(), at), Some(("stone", 3)), "装好的东西还在");
    }

    // commands-functions / 载入和每刻 / 游戏里每刻跑
    //
    // 在子进程里跑：`Controller::frame` 会改全局的指南针、时钟画面，不影响并行的别的测试。
    #[test]
    fn datapack_functions_run_every_tick() {
        in_child(concat!(module_path!(), "::datapack_functions_run_every_tick"), || {
            let mut g = Game::new("commands-tick");
            g.write_pack("pack.mcmeta", MCMETA);
            g.write_pack("data/minecraft/tags/function/load.json", r#"{"values":["t:init"]}"#);
            g.write_pack("data/minecraft/tags/function/tick.json", r#"{"values":["t:tick"]}"#);
            g.write_pack("data/t/function/init.mcfunction", "scoreboard objectives add t dummy\nscoreboard players set n t 0\n");
            g.write_pack("data/t/function/tick.mcfunction", "scoreboard players add n t 1\n");
            g.create();

            // 没有资源索引，也不开声卡
            let mut fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
            let start = Instant::now();
            // 玩家脚下的列加载好之前，每帧都不走刻；加载好以后 0.05 秒的一帧正好一刻
            while g.camera().game.ticks < 5 {
                assert!(start.elapsed() < Duration::from_secs(60), "60 秒了还没走完 5 刻，只走了 {}", g.camera().game.ticks);
                let o = g.opened();
                let was = o.camera.game.ticks;
                o.streamer.update(o.camera.column(), (0.0, 0.0));
                // 6000 = 中午
                o.camera.game.time.set(6000.0);
                o.camera.frame(0.05, &mut crate::WorldEdit(&mut o.streamer, &o.lod), &mut fx);
                assert!(o.camera.game.ticks <= was + 1, "前提：一帧最多走一刻");
                if o.camera.game.ticks == was {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            assert_eq!(g.camera().game.ticks, 5, "前提：正好走了 5 刻");
            assert_eq!(g.score("n", "t"), Some(5), "#minecraft:load 跑一次、#minecraft:tick 每刻跑，n 应是 5");
        });
    }
}
