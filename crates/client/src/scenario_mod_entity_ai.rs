//! 场景测试：mod-entity-ai 里要经过 client 的存档或渲染状态才能断言的场景，由测试子代理写。
//!
//! 规格：`openspec/specs/mod-entity-ai/spec.md`；设计：`openspec/changes/archive/2026-12-25-mod-entity-ai/design.md` D5～D8、D10。
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。sim 能断言的在 `crates/sim/tests/scenario_mod_entity_ai.rs`，
//! Waddles 的在 `mods/waddles/tests/scenario/waddles_ai.rs`。
//!
//! 约定：
//! - `tinker` 来自测试模组 `rmc_test_ai`（`modtest::testai`），附件 `counter`、`scratch` 来自 `rmc_test_a`；用到它们的测试
//!   用 `testkit::with_mods` 在子进程里装，子进程里的事件总线是 `crate::hooks::shared()`；
//! - 存档：`WorldData::capture` 后用 `save::testkit::write` 写进系统临时目录下的 `rmc-test-*`（和游戏保存同一条路），再用
//!   `save::open`、`restore_mobs` 放回一份新的 `Mobs`；临时目录测完删掉（断言失败也删）；
//! - 画一帧：`rmc_test_ai` 没有登记渲染器，测试里自己拼一份 `EntityRenderContent` 交给 `Herd::load`，再调 `Herd::frame`；
//!   渲染器把 `charge` 放进渲染状态，模型的 `setup_anim` 把收到的值记进 [`SEEN`]。贴图声明了一张没有的，用紫黑格子代替；
//! - 期望值一律来自规格。

use crate::inventory::Inventory;
use crate::mobs::Herd;
use crate::save::{self, LevelData, PlayerData, WorldData};
use crate::testkit::with_mods;
use glam::{DVec3, Mat4, Vec3};
use modapi::Identifier;
use modapi::client::entity::{AgeableMobRenderer, EntityModel, EntityRenderContent, EntityRenderer, EntityRendererContext, LivingEntityRenderState, RendererFactory};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelLayerLocation, ModelPart, PartPose};
use modtest::testai::{self, TINKER, TinkerData};
use modtest::{TEST_A, counter, scratch};
use sim::hooks::Hooks;
use sim::mob::attributes::{AttributeModifier, ModifierOperation};
use sim::mob::types::{Attribute, EntityKey};
use sim::mob::{Kind, Mob, Mobs};
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

// ---------------- 辅助：生物 ----------------

/// 空的一群，装上事件总线 `hooks`。
fn herd_of(hooks: Arc<Hooks>) -> Mobs {
    let mut mobs = Mobs::new(1);
    mobs.set_hooks(hooks);
    mobs
}

fn tinker() -> Kind {
    Kind::named(TINKER).unwrap_or_else(|| panic!("类型表里应有 {TINKER}"))
}

/// 放一只成体，返回它的可写引用。
fn spawn(mobs: &mut Mobs, kind: Kind, pos: DVec3) -> &mut Mob {
    let id = mobs.spawn(kind, pos, false, false);
    let i = mobs.find(id).expect("刚放的生物应在列表里");
    &mut mobs.list[i]
}

/// 列表里唯一的一只，种类应是 `kind`。
fn only(mobs: &Mobs, kind: Kind) -> &Mob {
    let names: Vec<_> = mobs.list.iter().map(|m| m.kind.spec().name).collect();
    assert_eq!(names, [kind.spec().name], "世界里应只有这一只");
    let m = &mobs.list[0];
    assert!(m.alive(), "它应是活着的");
    m
}

fn fields(m: &Mob) -> &TinkerData {
    m.data::<TinkerData>().expect("tinker 应有字段 TinkerData")
}

fn add_value(id: &str, amount: f64) -> AttributeModifier {
    AttributeModifier { id: Identifier::parse(id).expect("修饰符 id 应合法"), amount, operation: ModifierOperation::AddValue }
}

// ---------------- 辅助：存档 ----------------

/// 世界目录名。
const NAME: &str = "rmc-test-world";

/// 临时存档根目录 `rmc-test-<tag>-*`；丢掉时（断言失败也算）整个删掉。
struct TempWorld {
    root: PathBuf,
}

impl TempWorld {
    fn new(tag: &str) -> Self {
        Self { root: save::testkit::temp_root(tag) }
    }

    fn json(&self) -> PathBuf {
        self.root.join(NAME).join("world.json")
    }

    /// 把带着 `mobs` 的世界写进存档，等写完。
    fn write(&self, mobs: &Mobs) {
        let p = Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival);
        let w = WorldData::capture("rmc-test", 7, 0.0, PlayerData::capture(&p, &Inventory::default()), &crate::game::Drops::new(), LevelData::default(), mobs);
        save::testkit::write(&self.root, NAME, &HashMap::new(), w).unwrap_or_else(|e| panic!("写存档失败：{e}"));
    }

    /// `world.json` 原样读成 JSON。
    fn read_json(&self) -> serde_json::Value {
        let b = std::fs::read(self.json()).unwrap_or_else(|e| panic!("读不了 world.json：{e}"));
        serde_json::from_slice(&b).unwrap_or_else(|e| panic!("world.json 不是 JSON：{e}"))
    }

    /// 读档（`save::open`），把生物放回一份新的 `Mobs`，附件按 `hooks` 里登记的类型认。
    fn load(&self, hooks: Arc<Hooks>) -> Mobs {
        let mut l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("读存档失败：{e}"));
        let mut mobs = herd_of(hooks);
        l.world.as_ref().expect("存档里应有 world.json").restore_mobs(&mut mobs);
        l.save.finish();
        mobs
    }
}

impl Drop for TempWorld {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

// ---------------- 辅助：渲染 ----------------

/// 声明的贴图（没有这个文件，用紫黑格子）。
const TEX: &str = "rmc_test_ai:textures/entity/tinker.png";

/// `tinker` 渲染状态里模组自己的值。
#[derive(Clone, Debug, PartialEq)]
struct TinkerRenderState {
    charge: i32,
}

/// 模型的 `setup_anim` 每次收到的渲染状态里的 `charge`（没有是 None）。只有「渲染状态读得到」在自己的子进程里用。
static SEEN: Mutex<Vec<Option<i32>>> = Mutex::new(Vec::new());

fn tex() -> Identifier {
    Identifier::parse(TEX).expect("贴图名应合法")
}

fn layer() -> ModelLayerLocation {
    ModelLayerLocation::new(Identifier::parse(TINKER).expect("层的模型名应合法"), "main")
}

/// 层定义：根下一个带方块的零件。
fn layer_def() -> LayerDefinition {
    let mut m = MeshDefinition::new();
    m.get_root().add_or_replace_child("body", CubeListBuilder::create().add_box(-2.0, -2.0, -2.0, 4.0, 4.0, 4.0), PartPose::offset(0.0, 12.0, 0.0));
    LayerDefinition::create(m, 32, 32)
}

struct TinkerModel {
    root: ModelPart,
}

impl EntityModel for TinkerModel {
    fn root(&self) -> &ModelPart {
        &self.root
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.root
    }
    fn setup_anim(&mut self, state: &LivingEntityRenderState) {
        SEEN.lock().unwrap().push(state.data.get::<TinkerRenderState>().map(|s| s.charge));
    }
}

/// 渲染器：从生物的字段读 `charge`，放进渲染状态。
fn make_renderer(ctx: &mut EntityRendererContext) -> Result<Box<dyn EntityRenderer>, String> {
    let adult = TinkerModel { root: ctx.bake_layer(&layer())? };
    let baby = TinkerModel { root: ctx.bake_layer(&layer())? };
    let r = AgeableMobRenderer::new(adult, baby, 0.3, vec![tex()], |_| tex()).extract(|m, state, _| {
        if let Some(d) = m.data::<TinkerData>() {
            state.data.set(TinkerRenderState { charge: d.charge });
        }
    });
    Ok(Box::new(r))
}

// ---------------- 实体的字段 ----------------

// mod-entity-ai / 实体的字段 / 存档读回
#[test]
fn 字段存档读回() {
    with_mods(concat!(module_path!(), "::字段存档读回"), &[&testai::MOD], || {
        let hooks = crate::hooks::shared();
        let mut mobs = herd_of(hooks.clone());
        let m = spawn(&mut mobs, tinker(), DVec3::new(3.25, 64.0, -2.75));
        assert_eq!((fields(m).charge, fields(m).scratch), (7, 0), "前提：刚放进世界时是默认值");
        let d = m.data_mut::<TinkerData>().expect("tinker 应有字段 TinkerData");
        (d.charge, d.scratch) = (42, 9);

        let t = TempWorld::new("entity-ai-fields");
        t.write(&mobs);
        let back = t.load(hooks);
        let d = fields(only(&back, tinker()));
        assert_eq!(d.charge, 42, "读回来的 charge 应是 42");
        assert_eq!(d.scratch, 0, "没有给存法的 scratch 应回到默认值 0");
    });
}

// mod-entity-ai / 实体的字段 / 旧存档能读
#[test]
fn 旧存档能读() {
    with_mods(concat!(module_path!(), "::旧存档能读"), &[&testai::MOD], || {
        let hooks = crate::hooks::shared();
        let mark = hooks.attachment::<i32>("rmc_test_ai:mark").expect("应登记了附件 rmc_test_ai:mark");
        // 三样都带上再存，这样记录里三个新键都在；然后把它们删掉，变成旧存档的样子
        let mut mobs = herd_of(hooks.clone());
        let pos = DVec3::new(3.25, 64.0, -2.75);
        let m = spawn(&mut mobs, tinker(), pos);
        m.data_mut::<TinkerData>().expect("tinker 应有字段 TinkerData").charge = 42;
        m.set_data(mark, 3);
        m.add_modifier(Attribute::Armor, add_value("rmc_test_ai:plate", 5.0), true);
        let t = TempWorld::new("entity-ai-old");
        t.write(&mobs);
        let mut v = t.read_json();
        let list = v["mobs"].as_array_mut().expect("world.json 里应有 mobs 列表");
        assert_eq!(list.len(), 1, "前提：存了 1 只");
        let record = list[0].as_object_mut().expect("生物的记录应是对象");
        for key in ["attachments", "mod_data", "modifiers"] {
            assert!(record.remove(key).is_some(), "前提：新存档的记录里有 {key}");
        }
        std::fs::write(t.json(), serde_json::to_vec_pretty(&v).unwrap()).unwrap_or_else(|e| panic!("改不了 world.json：{e}"));

        let back = t.load(hooks);
        let m = only(&back, tinker());
        assert_eq!(m.pos, pos, "应放在存档里的位置");
        assert_eq!(fields(m).charge, 7, "charge 应是默认值 7");
    });
}

// mod-entity-ai / 实体的字段 / 渲染状态读得到
#[test]
fn 渲染状态读得到() {
    with_mods(concat!(module_path!(), "::渲染状态读得到"), &[&testai::MOD], || {
        let mut mobs = herd_of(crate::hooks::shared());
        let m = spawn(&mut mobs, tinker(), DVec3::new(0.0, 0.0, -3.0));
        m.data_mut::<TinkerData>().expect("tinker 应有字段 TinkerData").charge = 42;
        let state = crate::modmobs::render_state(m, 1.0, 0.0);
        assert!(state.data.get::<TinkerRenderState>().is_none(), "前提：引擎自己填的渲染状态里没有模组的值");

        let ty = EntityKey { id: Identifier::parse(TINKER).expect("类型名应合法"), kind: tinker() };
        let factory: RendererFactory = Arc::new(make_renderer);
        let content = EntityRenderContent { layers: vec![(layer(), Arc::new(layer_def) as modapi::client::entity::LayerFn)], renderers: vec![(ty, factory)] };
        let (mut herd, _) = Herd::load(Some(&content));
        assert!(SEEN.lock().unwrap().is_empty(), "前提：还没画过");
        // 相机在原点、视线朝 −Z，带影子（近处不做视锥剔除），亮度满
        let cam = gfx::Camera { block: Default::default(), frac: Vec3::ZERO, view: Mat4::IDENTITY, fov_y: 1.2 };
        let f = herd.frame(&mut Default::default(), mobs.list.iter(), &[], DVec3::ZERO, &cam, 1.0, 1.0, true, |_, _, _| (15, 0), |_| world::AIR);
        assert_eq!(f.mobs.len(), 1, "前提：这一帧画了它");
        assert_eq!(*SEEN.lock().unwrap(), [Some(42)], "setup_anim 收到的渲染状态里 charge 应是 42");
    });
}

// ---------------- 生物上的附件 ----------------

// mod-entity-ai / 生物上的附件 / 随生物存档
#[test]
fn 附件随生物存档() {
    with_mods(concat!(module_path!(), "::附件随生物存档"), &[&TEST_A], || {
        let hooks = crate::hooks::shared();
        let (kept, lost) = (counter(&hooks), scratch(&hooks));
        let mut mobs = herd_of(hooks.clone());
        let cow = spawn(&mut mobs, Kind::Cow, DVec3::new(0.5, 64.0, 0.5));
        cow.set_data(kept, 5);
        cow.set_data(lost, 9);
        assert_eq!((cow.get_data(kept), cow.get_data(lost)), (5, 9), "前提：存之前两个附件都在");

        let t = TempWorld::new("entity-ai-attachments");
        t.write(&mobs);
        let back = t.load(hooks);
        let cow = only(&back, Kind::Cow);
        assert!(cow.has_data(kept), "读回来的牛应有 counter");
        assert_eq!(cow.get_data(kept), 5, "读回来的 counter 应是 5");
        assert!(!cow.has_data(lost), "读回来的牛不应有 scratch");
    });
}

// ---------------- 属性和修饰符 ----------------

// mod-entity-ai / 属性和修饰符 / 永久的存、临时的不存
#[test]
fn 永久的存临时的不存() {
    let mut mobs = herd_of(Hooks::shared_empty());
    let cow = spawn(&mut mobs, Kind::Cow, DVec3::new(0.5, 64.0, 0.5));
    assert_eq!((cow.max_hp(), cow.attribute_value(Attribute::Armor)), (10.0, 0.0), "前提：牛原来血量上限 10、护甲 0");
    cow.add_modifier(Attribute::MaxHealth, add_value("rmc_test_ai:tough", 10.0), true);
    cow.add_modifier(Attribute::Armor, add_value("rmc_test_ai:plate", 5.0), false);
    assert_eq!((cow.max_hp(), cow.attribute_value(Attribute::Armor)), (20.0, 5.0), "前提：存之前两个修饰符都起作用");

    let t = TempWorld::new("entity-ai-modifiers");
    t.write(&mobs);
    let back = t.load(Hooks::shared_empty());
    let cow = only(&back, Kind::Cow);
    assert_eq!(cow.max_hp(), 20.0, "读回来的牛血量上限应是 20");
    assert_eq!(cow.attribute_value(Attribute::MaxHealth), 20.0, "最大生命属性应是 20");
    assert_eq!(cow.attribute_value(Attribute::Armor), 0.0, "临时的护甲不应存下来");
}
