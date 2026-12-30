//! 场景测试：mod-entity-ai 的需求「Waddles 企鹅接上 Goal 和字段」（openspec 变更 mod-entity-ai，
//! specs/mod-entity-ai/spec.md，design.md D10、D11），4 个场景。不读 jar，也不读别的本机文件。
//!
//! - 建局用 `modtest::Game::new(&[&waddles::MOD], rules)`，玩家是生存模式、打得着（`prey`）。
//! - 让企鹅走路：玩家拿着鳕鱼站在远处引它过来。
//! - 「画一帧」不真的渲染（[`draw`]）：从事件总线取企鹅的渲染器，照引擎每帧的顺序填渲染状态 →
//!   `extract_render_state` → 选模型 → `reset_all` → `setup_anim`，再读两只鳍的角度。

use modapi::client::entity::{EntityRenderContent, EntityRenderer, EntityRendererContext, LivingEntityRenderState};
use modapi::client::model::ModelLayerLocation;
use modapi::{DVec3, Hooks, Identifier};
use modtest::sim;
use modtest::{Game, RulesDir, stack};
use sim::mob::{Act, Kind, Mob};
use waddles::client::PenguinRenderState;
use waddles::entity::Penguin;

/// 速度倍数的容差。
const EPS: f32 = 1e-6;
/// 两个角度（弧度）差到多少才算不同。
const ANGLE_DIFF: f32 = 1e-3;

const PENGUIN: &str = "waddles:adelie_penguin";

// ---------------- 辅助 ----------------

/// 只装 `waddles` 的一局，玩家是生存模式；规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    modtest::install_test_mods_with(&[&waddles::MOD]);
    let rules = RulesDir::new();
    let mut g = Game::new(&[&waddles::MOD], rules.path()).expect("waddles 启动成功");
    g.prey = true;
    assert!(g.player.mode == sim::player::GameMode::Survival, "前提：玩家是生存模式");
    (g, rules)
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

/// 放一只成体企鹅。
fn spawn_adult(g: &mut Game, pos: DVec3) -> u32 {
    let kind = Kind::named(PENGUIN).expect("按全名查得到 waddles:adelie_penguin");
    let id = g.mobs.spawn(kind, pos, false, false);
    assert!(!mob(g, id).baby(), "前提：放的是成体");
    id
}

/// 企鹅的字段。
fn fields(g: &Game, id: u32) -> &Penguin {
    mob(g, id).data::<Penguin>().expect("企鹅声明了字段 Penguin")
}

/// 正在跑的 Goal：(优先级, 类名)。
fn running(g: &Game, id: u32) -> Vec<(i32, &'static str)> {
    mob(g, id).goal_selector().iter().filter(|r| r.running).map(|r| (r.priority, r.name)).collect()
}

/// 用模组登记的建法造出企鹅的渲染器。
fn penguin_renderer(hooks: &Hooks) -> Box<dyn EntityRenderer> {
    let content = EntityRenderContent::of(hooks).expect("waddles 登记了渲染器");
    let ty = content.renderers.iter().map(|r| r.0).find(|t| t.id.as_str() == PENGUIN).expect("登记了企鹅的渲染器");
    let factory = content.renderer(ty).expect("取得到企鹅渲染器的建法");
    let lookup = |at: &ModelLayerLocation| content.layer(at).map(|f| f());
    factory(&mut EntityRendererContext::new(&lookup, ty.id)).expect("造得出企鹅的渲染器")
}

/// 引擎填的那部分渲染状态（一刻的末尾，partial tick 是 1），`data` 是空的。
fn engine_state(m: &Mob) -> LivingEntityRenderState {
    LivingEntityRenderState {
        entity_type: Identifier::parse(PENGUIN).unwrap(),
        age_in_ticks: 0.0,
        body_rot: m.yaw,
        y_rot: 0.0,
        x_rot: m.pitch,
        walk_animation_pos: m.walk,
        walk_animation_speed: m.stride,
        is_baby: m.baby(),
        scale: 1.0,
        age_scale: 1.0,
        death_time: 0.0,
        has_red_overlay: false,
        is_in_water: false,
        custom_name: None,
        data: Default::default(),
    }
}

/// 选模型 → 还原 → 摆姿势，返回（左鳍, 右鳍）的三个角度。
fn flippers(r: &mut dyn EntityRenderer, state: &LivingEntityRenderState) -> [[f32; 3]; 2] {
    let model = r.model(state);
    model.root_mut().reset_all();
    model.setup_anim(state);
    ["flipper_left", "flipper_right"].map(|name| {
        let p = model.root().get_child(name).unwrap_or_else(|e| panic!("根下取不到 {name}：{e}"));
        [p.x_rot, p.y_rot, p.z_rot]
    })
}

/// 画一帧：返回填好的渲染状态和两只鳍的角度。
fn draw(r: &mut dyn EntityRenderer, m: &Mob) -> (LivingEntityRenderState, [[f32; 3]; 2]) {
    let mut state = engine_state(m);
    assert!(state.data.get::<PenguinRenderState>().is_none(), "前提：引擎填的状态里还没有企鹅自己的值");
    r.extract_render_state(m, &mut state, 1.0);
    let angles = flippers(r, &state);
    (state, angles)
}

/// 渲染状态里的 `rotationFlipper`；没放进去直接失败。
fn state_flipper(state: &LivingEntityRenderState) -> i16 {
    state.data.get::<PenguinRenderState>().expect("extract_render_state 应放进 PenguinRenderState").rotation_flipper
}

// ---------------- 场景 ----------------

// mod-entity-ai / Waddles 企鹅接上 Goal 和字段 / 十条 Goal 都在
#[test]
fn ten_goals_registered() {
    let (mut g, _rules) = game();
    let id = spawn_adult(&mut g, DVec3::new(4.5, 64.0, 0.5));
    // 选择器在第一次想的时候建
    g.mob_ticks(1);
    let list: Vec<(i32, &str)> = mob(&g, id).goal_selector().iter().map(|r| (r.priority, r.name)).collect();
    assert_eq!(
        list,
        [
            (0, "FloatGoal"),
            (1, "PanicGoal"),
            (2, "PanicGoal"),
            (3, "BreedGoal"),
            (4, "AvoidEntityGoal"),
            (5, "TemptGoal"),
            (6, "FollowParentGoal"),
            (7, "RandomStrollGoal"),
            (8, "LookAtPlayerGoal"),
            (10, "RandomLookAroundGoal"),
        ]
    );
}

// mod-entity-ai / Waddles 企鹅接上 Goal 和字段 / 逃跑压过引诱
#[test]
fn panic_beats_tempt() {
    let (mut g, _rules) = game();
    g.held = Some(stack("cod", 1));
    let id = spawn_adult(&mut g, DVec3::new(6.5, 64.0, 0.5));
    let far = mob(&g, id).pos.distance(g.player.pos);
    g.mob_ticks(20);
    let m = mob(&g, id);
    assert_eq!(m.doing(), Act::Follow, "前提：正在跟过来");
    assert!(m.pos.distance(g.player.pos) < far - 0.1, "前提：离玩家近了（原来 {far}，现在 {}）", m.pos.distance(g.player.pos));
    assert!(running(&g, id).contains(&(5, "TemptGoal")), "前提：引诱在跑：{:?}", running(&g, id));

    let i = g.mobs.find(id).expect("企鹅还在");
    let from = g.player.pos;
    g.mobs.hurt(&g.world, i, 1.0, sim::mob::PLAYER, Some(from), 0.4);
    let m = mob(&g, id);
    assert!(m.alive() && m.health < m.max_hp(), "前提：挨了打、没死（血 {}）", m.health);
    assert_eq!(g.held.clone().map(|s| s.name()), Some("cod"), "前提：玩家手里还拿着鳕鱼");

    g.mob_ticks(2);
    let m = mob(&g, id);
    assert_eq!(m.doing(), Act::Flee, "应在逃跑，正在跑的 Goal：{:?}", running(&g, id));
    assert!((m.pace() - 1.5).abs() < EPS, "逃跑的速度倍数应是 1.5，实际 {}", m.pace());
    assert!(!running(&g, id).contains(&(5, "TemptGoal")), "引诱应被换下：{:?}", running(&g, id));
}

// mod-entity-ai / Waddles 企鹅接上 Goal 和字段 / 鳍的字段照 jar 是 0
#[test]
fn flipper_fields_stay_zero() {
    let (mut g, _rules) = game();
    g.held = Some(stack("cod", 1));
    let id = spawn_adult(&mut g, DVec3::new(4.5, 64.0, 0.5));
    // 玩家每 50 刻换到另一头，引着企鹅来回走，一共 200 刻
    let (mut east, mut west) = (0.0, 0.0);
    for leg in 0..4 {
        g.player.pos = DVec3::new(if leg % 2 == 0 { 9.5 } else { -0.5 }, 64.0, 0.5);
        for _ in 0..50 {
            let x = mob(&g, id).pos.x;
            g.mob_ticks(1);
            let dx = mob(&g, id).pos.x - x;
            if dx > 0.0 { east += dx } else { west -= dx }
        }
    }
    assert!(east > 1.0 && west > 1.0, "前提：来回都走了（往东 {east} 格，往西 {west} 格）");

    let f = fields(&g, id).clone();
    assert_eq!(f.rotation_flipper, 0, "字段 rotationFlipper 应是 0");
    assert!(!f.move_flipper, "字段 moveFlipper 应是假");
    let mut r = penguin_renderer(&g.hooks);
    let (state, _) = draw(&mut *r, mob(&g, id));
    assert_eq!(state_flipper(&state), 0, "渲染状态里的 rotationFlipper 应是 0");
}

// mod-entity-ai / Waddles 企鹅接上 Goal 和字段 / 渲染状态取自字段
#[test]
fn render_state_reads_field() {
    let (mut g, _rules) = game();
    g.held = Some(stack("cod", 1));
    let start = DVec3::new(8.5, 64.0, 0.5);
    let id = spawn_adult(&mut g, start);
    assert_eq!(*fields(&g, id), Penguin { rotation_flipper: 0, move_flipper: false }, "前提：字段的初值");
    let i = g.mobs.find(id).expect("企鹅还在");
    g.mobs.list[i].data_mut::<Penguin>().expect("企鹅声明了字段 Penguin").move_flipper = true;

    g.mob_ticks(20);
    let m = mob(&g, id);
    assert!(m.pos.distance(start) > 0.1, "前提：20 刻里走动了，实际挪了 {} 格", m.pos.distance(start));
    assert!(m.stride > 0.0, "前提：画这一帧时还在走（走路幅度 {}）", m.stride);
    let field = fields(&g, id).rotation_flipper;
    assert!(field > 0, "字段 rotationFlipper 应大于 0，实际 {field}");

    let mut r = penguin_renderer(&g.hooks);
    let (state, moved) = draw(&mut *r, m);
    assert_eq!(state_flipper(&state), field, "渲染状态里的值应和字段一样");

    // 对照：同一帧，只把 rotationFlipper 换成 0
    let mut zero = state.clone();
    zero.data.set(PenguinRenderState { rotation_flipper: 0 });
    let still = flippers(&mut *r, &zero);
    for (k, name) in ["左鳍", "右鳍"].into_iter().enumerate() {
        let diff = (0..3).map(|a| (moved[k][a] - still[k][a]).abs()).fold(0.0, f32::max);
        assert!(diff > ANGLE_DIFF, "{name}的角度应和 rotationFlipper 为 0 时不同：{:?} 对 {:?}（rotationFlipper = {field}）", moved[k], still[k]);
    }
}
