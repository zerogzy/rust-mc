//! 测试模组 `rmc_test_ai`（openspec 变更 mod-entity-ai，design.md D12）：五种生物，只用 `modapi` 的接口写。
//! 场景测试用 [`crate::install_test_mods_with`] 装它；client 的试玩视图 `--ui-test ai-play:*` 装带外观的 [`LOOK_MOD`]。
//!
//! | 类型 | 是什么 |
//! |---|---|
//! | `stalker` | 怪物：血 20、速度 0.25、攻击 3、跟随范围 16；追打玩家，挨打还手 |
//! | `coward` | 躲 `stalker`：8 格、走 1.0、近了跑 1.4 |
//! | `brute` | 血 40、护甲 20、击退抗性 1，站着不动 |
//! | `tinker` | 自己写的 Goal（[`Charge`]）、字段（[`TinkerData`]）和附件（`rmc_test_ai:mark`） |
//! | `lurker` | 怪物：血 20，站着不动，暗处生成（规格 monsters 用） |

use modapi::client::entity::{AgeableMobRenderer, EntityRenderer, EntityRendererContext, EntityRenderersRegistrar};
use modapi::{
    Attribute, AttributeSupplier, AttachmentType, EntityClass, EntityFields, EntityKey, EntityTypeBuilder, Flags, Goal, GoalBehaviour, GoalCtx, ItemProps, MobCategory, ModDef, Registrar, serde_json,
    Heightmap, Operation, SpawnPlacementType, check_monster_spawn_rules,
};

pub static MOD: ModDef = ModDef { id: "rmc_test_ai", deps: &[], init };

/// 同 [`MOD`]，五种生物另外登记了渲染器，外观借 Waddles 企鹅的模型层和贴图（所以要一起装 Waddles）。client 的
/// 试玩视图装这个。
pub static LOOK_MOD: ModDef = ModDef { id: "rmc_test_ai", deps: &["waddles"], init: init_with_looks };

fn init_with_looks(r: &mut Registrar) {
    use waddles::client::{PenguinModel, get_texture_location, penguin_layer, penguin_layer_baby, textures};
    for key in register(r) {
        r.register_entity_renderer(key, |ctx: &mut EntityRendererContext| {
            let adult = PenguinModel::new(ctx.bake_layer(&penguin_layer())?)?;
            let baby = PenguinModel::new(ctx.bake_layer(&penguin_layer_baby())?)?;
            Ok(Box::new(AgeableMobRenderer::new(adult, baby, 0.5, textures(), |s| get_texture_location(s, false))) as Box<dyn EntityRenderer>)
        });
    }
}

/// `tinker` 的字段：`charge` 随存档（键 `Charge`），`scratch` 不存。
#[derive(Clone, Debug, PartialEq)]
pub struct TinkerData {
    pub charge: i32,
    pub scratch: i32,
    /// `ai_step` 走过几次。
    pub steps: i32,
}

impl TinkerData {
    pub fn new() -> Self {
        Self { charge: 7, scratch: 0, steps: 0 }
    }
}

impl Default for TinkerData {
    fn default() -> Self {
        Self::new()
    }
}

/// `tinker` 自己写的 Goal：没在走的时候往东走 4 格，走到了 `charge` 加一。
struct Charge {
    walked: bool,
}

impl GoalBehaviour for Charge {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.navigation_done()
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        let to = c.position() + modapi::DVec3::new(4.0, 0.0, 0.0);
        self.walked = c.move_to(to, 1.0);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        if std::mem::take(&mut self.walked)
            && let Some(d) = c.data_mut::<TinkerData>()
        {
            d.charge += 1;
        }
    }
}

/// 注册的五种类型的全名（`Kind::named`、`mob::kind_of` 能查）。
pub const STALKER: &str = "rmc_test_ai:stalker";
pub const COWARD: &str = "rmc_test_ai:coward";
pub const BRUTE: &str = "rmc_test_ai:brute";
pub const TINKER: &str = "rmc_test_ai:tinker";
pub const LURKER: &str = "rmc_test_ai:lurker";

fn mob(r: &mut Registrar, path: &str, class: EntityClass, category: MobCategory, attributes: AttributeSupplier) -> EntityKey {
    let key = r.entity_type(path, EntityTypeBuilder::of(class.should_drop_loot(false), category).sized(0.6, 1.8));
    r.entity_attributes(key, attributes);
    r.spawn_egg_item(&format!("{path}_spawn_egg"), ItemProps::of(), key);
    key
}

pub fn init(r: &mut Registrar) {
    register(r);
}

fn register(r: &mut Registrar) -> [EntityKey; 5] {
    r.attachment("mark", AttachmentType::builder(|| 0i32).serialize().build());
    let stalker = EntityClass::monster()
        .goal(0, Goal::Float)
        .goal(2, Goal::MeleeAttack { speed: 1.0, follow_even_if_not_seen: false })
        .goal(5, Goal::RandomStroll { speed: 1.0 })
        .goal(6, Goal::LookAtPlayer { distance: 8.0 })
        .goal(6, Goal::RandomLookAround)
        .target_goal(1, Goal::HurtByTarget { ignore: &[], alert_others: false })
        .target_goal(2, Goal::NearestAttackableTarget { target: "minecraft:player", must_see: true });
    let attributes = AttributeSupplier::monster().add(Attribute::MaxHealth, 20.0).add(Attribute::MovementSpeed, 0.25).add(Attribute::AttackDamage, 3.0).add(Attribute::FollowRange, 16.0);
    let stalker = mob(r, "stalker", stalker, MobCategory::Monster, attributes);

    let coward = EntityClass::animal().goal(1, Goal::AvoidEntity { avoid: STALKER, max_dist: 8.0, walk: 1.0, sprint: 1.4 });
    let coward = mob(r, "coward", coward, MobCategory::Creature, AttributeSupplier::animal().add(Attribute::MovementSpeed, 0.25));

    let brute = AttributeSupplier::mob().add(Attribute::MaxHealth, 40.0).add(Attribute::MovementSpeed, 0.2).add(Attribute::Armor, 20.0).add(Attribute::KnockbackResistance, 1.0);
    let brute = mob(r, "brute", EntityClass::monster(), MobCategory::Monster, brute);

    let tinker = EntityClass::animal()
        .goal(1, Goal::Custom { name: "Charge", new: || Box::new(Charge { walked: false }) })
        .fields(
            EntityFields::of(TinkerData::new)
                .save(|d, out| {
                    out.insert("Charge".into(), d.charge.into());
                })
                .read(|d, input| d.charge = input.get("Charge").and_then(serde_json::Value::as_i64).map_or(7, |n| n as i32))
                .sync(
                    |d, out| out.extend(d.charge.to_le_bytes()),
                    |d, b| {
                        if let Ok(b) = b.try_into() {
                            d.charge = i32::from_le_bytes(b);
                        }
                    },
                ),
        )
        .ai_step(|c| {
            if let Some(d) = c.data_mut::<TinkerData>() {
                d.steps += 1;
            }
        });
    let tinker = mob(r, "tinker", tinker, MobCategory::Creature, AttributeSupplier::animal().add(Attribute::MovementSpeed, 0.25));

    let lurker = AttributeSupplier::monster().add(Attribute::MaxHealth, 20.0).add(Attribute::FollowRange, 35.0);
    let lurker = mob(r, "lurker", EntityClass::monster().finalize_spawn(|_| {}), MobCategory::Monster, lurker);
    r.spawn_placement(lurker, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_monster_spawn_rules, Operation::And);
    [stalker, coward, brute, tinker, lurker]
}
