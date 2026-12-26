//! 场景测试：能力 mod-config（openspec 变更 mod-config-commands，`specs/mod-config/spec.md`）里
//! 「Carry On 的配置文件」的 2 个场景，和「Carry On 配置的效果」里画法的 2 个场景（不画手臂姿势、正面朝着玩家）。
//! 搬运数值的 7 个场景要引擎的搬运逻辑，不在这里。
//!
//! 默认文件整份逐行对照。配置项的名字、先后、默认值、范围、说明照抄 Carry On 2.12.4 jar 里 `CarryConfig` 各个类的
//! 字段、构造函数和 `@Property` 注解；文件格式照 design.md D3。
//! 改配置的测试先生成默认文件，换掉一行，再用新建的一份 `Hooks` 加载。只写 [`ConfigDir`] 的临时目录。

use modapi::client::render::{HumanoidPose, HumanoidRenderState, InteractionHand, LayerCtx, Load, Mat4, PartPose, Quat, RenderContent, RenderHand, Vec3};
use modapi::{Env, Hooks, build, reg};
use modtest::ConfigDir;
use modtest::client::{FakePlayer, RecordedWorld, WorldDrawKind};

const EPS: f32 = 1e-5;
const CLIENT: &str = "carryon-client.toml";
const COMMON: &str = "carryon-common.toml";

// ---------------- 辅助：配置 ----------------

/// 只有 Carry On 的一份新的事件总线，从 `dir` 加载过配置。
fn hooks_with(dir: &ConfigDir) -> Hooks {
    // 后面按名字查原版方块要用全局注册表
    modtest::install_test_mods();
    let h = build(&[&carryon::MOD], &Env::default()).expect("只有 carryon 的模组列表应该能建起事件总线");
    h.load_configs(dir.path()).expect("加载配置应该成功");
    h
}

/// 默认配置的事件总线，和把 `carryon-client.toml` 里的一行 `from` 换成 `to` 以后重新建的事件总线。
fn default_and_changed(from: &str, to: &str) -> (Hooks, Hooks) {
    let dir = ConfigDir::new();
    let default = hooks_with(&dir);
    let text = dir.read(CLIENT);
    assert_eq!(text.lines().filter(|l| *l == from).count(), 1, "前提：默认文件里应该正好有一行 {from}，实际：\n{text}");
    let changed = text.replace(from, to);
    dir.write(CLIENT, &changed);
    let h = hooks_with(&dir);
    assert_eq!(dir.read(CLIENT), changed, "改过的值合法，文件不该被改写");
    assert_eq!(dir.files(), [CLIENT, COMMON], "改过的值合法，不该有备份");
    (default, h)
}

/// 空格或换行隔开的元素，写成文件里的列表。
fn list(items: &str) -> String {
    let v: Vec<String> = items.split_whitespace().map(|s| format!("\"{s}\"")).collect();
    format!("[{}]", v.join(", "))
}

/// 逐行比，报出第一处不一样的行。
fn assert_lines(got: &[String], want: &[String], file: &str) {
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert_eq!(g, w, "{file} 第 {} 行不一样", i + 1);
    }
    assert_eq!(got.len(), want.len(), "{file} 的行数不一样，实际：\n{}", got.join("\n"));
}

/// 文件里的表，按先后：（表名，配置项的名字）。不在表里的配置项归在空的表名下。
fn tables(lines: &[String]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for l in lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some(name) = l.strip_prefix('[') {
            out.push((name.trim_end_matches(']').to_string(), Vec::new()));
            continue;
        }
        let key = l.split(" = ").next().unwrap_or(l).to_string();
        if out.is_empty() {
            out.push((String::new(), Vec::new()));
        }
        out.last_mut().expect("上面刚放进一个").1.push(key);
    }
    out
}

// ---------------- 辅助：画法 ----------------

fn furnace_player() -> FakePlayer {
    let id = reg().default_of("furnace").expect("注册表里应该有 furnace");
    carrying(Load::Block { id, inside: None, hive: None })
}

fn chest_player() -> FakePlayer {
    let id = reg().default_of("chest").expect("注册表里应该有 chest");
    carrying(Load::Block { id, inside: None, hive: None })
}

fn carrying(load: Load) -> FakePlayer {
    FakePlayer { carry: Some(load), ..FakePlayer::default() }
}

fn state(p: &FakePlayer, crouch: bool) -> HumanoidRenderState<'_> {
    HumanoidRenderState { is_crouching: crouch, is_fall_flying: false, is_visually_swimming: false, swim_amount: 0.0, player: p }
}

/// 依次绕 Y、X、Z 转（弧度）。
fn rot(y: f32, x: f32, z: f32) -> Quat {
    Quat::from_rotation_y(y) * Quat::from_rotation_x(x) * Quat::from_rotation_z(z)
}

fn assert_mat(got: Mat4, want: Mat4, what: &str) {
    let (g, w) = (got.to_cols_array(), want.to_cols_array());
    for i in 0..16 {
        assert!((g[i] - w[i]).abs() <= EPS, "{what}：矩阵第 {i} 个分量是 {}，应该是 {}\n实际 {got:?}\n期望 {want:?}", g[i], w[i]);
    }
}

/// 触发一次画手事件，返回画的那一个物品模型的矩阵。
fn first_person(h: &Hooks, player: &FakePlayer, hand: InteractionHand, p: Mat4) -> Mat4 {
    let st = state(player, false);
    let mut g = RecordedWorld::default();
    let mut ev = RenderHand::new(hand, p, 1.0, None, [1.0, 0.0], &st);
    assert!(RenderContent::of(h).fire_render_hand(&mut ev, &mut g), "搬着方块时画手事件应该被取消");
    let items = g.of(WorldDrawKind::Item);
    assert_eq!(items.len(), 1, "一只手应该画 1 次物品模型，记录：{:?}", g.draws);
    items[0].pose
}

/// 调一遍玩家模型的各层，返回画的那一个物品模型的矩阵。
fn third_person(h: &Hooks, player: &FakePlayer, l: Mat4) -> Mat4 {
    let st = state(player, false);
    let model = HumanoidPose::default();
    let mut g = RecordedWorld::default();
    RenderContent::of(h).fire_layers(&mut g, &LayerCtx { pose: l, light: [1.0, 0.0], partial_tick: 1.0, state: &st, model: &model });
    let items = g.of(WorldDrawKind::Item);
    assert_eq!(items.len(), 1, "层应该画 1 次物品模型，记录：{:?}", g.draws);
    items[0].pose
}

/// 一个不平凡的起始姿势（各部位都有非 0 的值）。
fn base_pose() -> HumanoidPose {
    let part = |k: f32| PartPose { x: k, y: k + 0.5, z: k - 0.25, x_rot: 0.1 * k, y_rot: -0.07 * k, z_rot: 0.03 * k };
    HumanoidPose { head: part(1.0), body: part(2.0), right_arm: part(-5.0), left_arm: part(5.0), right_leg: part(-1.9), left_leg: part(1.9) }
}

fn setup_anim(h: &Hooks, player: &FakePlayer, crouch: bool) -> HumanoidPose {
    let mut m = base_pose();
    RenderContent::of(h).fire_setup_anim(&mut m, &state(player, crouch));
    m
}

// ---------------- Carry On 的配置文件 ----------------

/// mod-config / Carry On 的配置文件 / 默认的客户端文件
#[test]
fn default_client_file() {
    let dir = ConfigDir::new();
    hooks_with(&dir);
    assert_eq!(dir.files(), [CLIENT, COMMON], "应该正好生成两个文件");
    let got = dir.lines(CLIENT);

    let keys = ["facePlayer", "rotateEntitiesSideways", "renderArms", "modelOverrides"].map(String::from).to_vec();
    assert_eq!(tables(&got), [(String::new(), keys)], "应该没有表，依次是 4 项");

    let want: Vec<String> = [
        "#If the front of the Tile Entities should face the player or should face outward",
        "facePlayer = false",
        "#If Entities should be rotated sideways when carried",
        "rotateEntitiesSideways = false",
        "#Arms should render on sides when carrying. Set to false if you experience issues with mods that replace the player model (like MoBends, etc)",
        "renderArms = true",
        "#Model Overrides based on NBT or Meta. Advanced users only! Read about the format here: https://github.com/Tschipp/CarryOn/wiki/Model-Override-Config",
        r#"modelOverrides = ["minecraft:redstone_wire->(item)minecraft:redstone", "minecraft:bamboo_sapling->(block)minecraft:bamboo", "minecraft:candle_cake->(block)minecraft:cake"]"#,
    ]
    .map(String::from)
    .to_vec();
    assert_lines(&got, &want, CLIENT);
}

/// `CarryConfig$Common$Settings.placementStateExceptions`
const PLACEMENT_STATE_EXCEPTIONS: &str = "minecraft:chest[type] minecraft:stone_button[face] minecraft:vine[north,east,south,west,up]
    minecraft:creeper_head[rotation] minecraft:glow_lichen[north,east,south,west,up,down] minecraft:oak_sign[rotation] minecraft:oak_trapdoor[half]";

/// `CarryConfig$Common$Blacklist.forbiddenTiles`（原件里就有重复的）
const FORBIDDEN_TILES: &str = "#forge:immovable #forge:relocation_not_supported #neoforge:immovable #neoforge:relocation_not_supported
    minecraft:end_portal minecraft:piston_head #c:relocation_not_supported minecraft:end_gateway minecraft:tall_grass minecraft:large_fern
    minecraft:peony minecraft:rose_bush minecraft:lilac minecraft:sunflower minecraft:*_bed minecraft:*_door minecraft:big_dripleaf_stem
    minecraft:lily_pad minecraft:cake minecraft:nether_portal minecraft:tall_seagrass animania:block_trough animania:block_invisiblock
    colossalchests:* ic2:* bigreactors:* forestry:* tconstruct:* rustic:* botania:* astralsorcery:* quark:colored_bed_* immersiveengineering:*
    embers:block_furnace embers:ember_bore embers:ember_activator embers:mixer embers:heat_coil embers:large_tank embers:crystal_cell
    embers:alchemy_pedestal embers:boiler embers:combustor embers:catalzyer embers:field_chart embers:inferno_forge
    storagedrawers:framingtable skyresources:* lootbags:* exsartagine:* aquamunda:tank opencomputers:* malisisdoors:* industrialforegoing:*
    minecolonies:* thaumcraft:pillar* thaumcraft:infernal_furnace thaumcraft:placeholder* thaumcraft:infusion_matrix thaumcraft:golem_builder
    thaumcraft:thaumatorium* magneticraft:oil_heater magneticraft:solar_panel magneticraft:steam_engine magneticraft:shelving_unit
    magneticraft:grinder magneticraft:sieve magneticraft:solar_tower magneticraft:solar_mirror magneticraft:container magneticraft:pumpjack
    magneticraft:solar_panel magneticraft:refinery magneticraft:oil_heater magneticraft:hydraulic_press magneticraft:multiblock_gap
    refinedstorage:* mcmultipart:* enderstorage:* betterstorage:* practicallogistics2:* wearablebackpacks:* rftools:screen
    rftools:creative_screen create:* magic_doorknob:* iceandfire:* ftbquests:* waystones:* contact:* framedblocks:* securitycraft:*
    forgemultipartcbe:* integrateddynamics:cable mekanismgenerators:wind_generator cookingforblockheads:cabinet cookingforblockheads:corner
    cookingforblockheads:counter cookingforblockheads:oven cookingforblockheads:toaster cookingforblockheads:milk_jar
    cookingforblockheads:cow_jar cookingforblockheads:fruit_basket cookingforblockheads:cooking_table cookingforblockheads:fridge
    cookingforblockheads:sink chipped:* irons_spellbooks:* create*:* simple_pipes:* libmultipart:* quark:tiny_potato ait:* vampirism:*
    extrastorage:* relics:researching_table sophisticatedstorage:*chest powah:* advancementtrophies:trophy mekanismgenerators:heat_generator
    mna:filler_block create_enchantment_industry:* graveyard:* immersivepetroleum:* tardis:interior_door cuffed:* littletiles:*
    butchersdelight:* irons_spellbooks:* extended_drawers:* functionalstorage:* sophisticatedstorage:* farmersdelight:*
    modern_industrialization:*_cable modern_industrialization:item_pipe modern_industrialization:*_item_pipe
    modern_industrialization:fluid_pipe modern_industrialization:*_fluid_pipe yigd:* domum_ornamentum:* connectiblechains:* cobblemon:*
    snowrealmagic:* forbidden_arcanus:black_hole domum_ornamentum:* sgjourney:* copycats:* expandedstorage:* replication:*
    coloreditemframes:* simulated:* aeronautics:* aeronautics_bundled:* offroad:* sable:* universal_graves:* reliable_backpacks:backpack
    quarryplus:* fastpaintings:*";

/// `CarryConfig$Common$Blacklist.forbiddenEntities`
const FORBIDDEN_ENTITIES: &str = "#c:capturing_not_supported #c:teleporting_not_supported minecraft:end_crystal minecraft:ender_dragon
    minecraft:ghast minecraft:fireball minecraft:small_fireball minecraft:wither_skull minecraft:shulker minecraft:leash_knot
    minecraft:armor_stand minecraft:dragon_fireball minecraft:item_frame minecraft:painting minecraft:shulker_bullet minecraft:evoker_fangs
    minecraft:glow_item_frame minecraft:tnt minecraft:trident minecraft:arrow minecraft:spectral_arrow minecraft:interaction minecraft:marker
    minecraft:block_display minecraft:item_display minecraft:text_display minecraft:cushion animania:hamster animania:ferret*
    animania:hedgehog* animania:cart animania:wagon mynko:* pixelmon:* mocreatures:* quark:totem vehicle:* securitycraft:* taterzens:npc
    easy_npc:* bodiesbodies:dead_body littletiles:* connectiblechains:* cobblemon:* create:* swem:* toms_mobs:* simulated:* aeronautics:*
    offroad:* coloreditemframes:*";

/// mod-config / Carry On 的配置文件 / 默认的通用文件
#[test]
fn default_common_file() {
    // 抄进来的列表和 jar 里数组的长度一样
    assert_eq!(FORBIDDEN_TILES.split_whitespace().count(), 159, "前提：jar 里 forbiddenTiles 有 159 个");
    assert_eq!(FORBIDDEN_ENTITIES.split_whitespace().count(), 51, "前提：jar 里 forbiddenEntities 有 51 个");

    let dir = ConfigDir::new();
    hooks_with(&dir);
    let got = dir.lines(COMMON);

    let counts: Vec<(String, usize)> = tables(&got).into_iter().map(|(t, k)| (t, k.len())).collect();
    let want_counts = [("settings", 25), ("whitelist", 3), ("blacklist", 3), ("customPickupConditions", 2)].map(|(t, n)| (t.to_string(), n));
    assert_eq!(counts, want_counts, "表的先后和每张表的项数");

    let at = got.iter().position(|l| l.trim().starts_with("maxDistance = ")).expect("应该有 maxDistance");
    let above: Vec<&str> = got[..at].iter().rev().map(|l| l.trim()).take_while(|l| l.starts_with('#')).collect();
    let above: Vec<&str> = above.into_iter().rev().collect();
    assert_eq!(
        above,
        ["#General Settings", "#Maximum distance from where Blocks and Entities can be picked up", "# Default: 2.5", "# Range: 0.0 ~ 1.7976931348623157E308"],
        "maxDistance 上面的注释"
    );

    // 整份文件：每项的名字、先后、默认值、范围、说明。照抄时不写缩进，表里的行下面统一加一个 tab
    let want_text = format!(
        "[settings]
#General Settings
#Maximum distance from where Blocks and Entities can be picked up
# Default: 2.5
# Range: 0.0 ~ 1.7976931348623157E308
maxDistance = 2.5
#Pickup distance scales with player reach
scaleDistance = true
#Max width of entities that can be picked up in survival mode
# Default: 1.5
# Range: 0.0 ~ 10.0
maxEntityWidth = 1.5
#Max height of entities that can be picked up in survival mode
# Default: 2.5
# Range: 0.0 ~ 10.0
maxEntityHeight = 2.5
#Size of entities is considered relative to player scale
relativePlayerScale = true
#Slowness multiplier for blocks
# Default: 1.0
# Range: 0.0 ~ 1.7976931348623157E308
blockSlownessMultiplier = 1.0
#Slowness multiplier for entities
# Default: 1.0
# Range: 0.0 ~ 1.7976931348623157E308
entitySlownessMultiplier = 1.0
#Maximum stack limit for entities
# Default: 10
# Range: > 1
maxEntityStackLimit = 10
#More complex Tile Entities slow down the player more
heavyTiles = true
#Allow all blocks to be picked up, not just Tile Entites. White/Blacklist will still be respected.
pickupAllBlocks = false
#Whether Blocks and Entities slow the creative player down when carried
slownessInCreative = true
#Whether hostile mobs should be able to picked up in survival mode
pickupHostileMobs = false
#Larger Entities slow down the player more
heavyEntities = true
#Allow babies to be carried even when adult mob is blacklisted (or not whitelisted)
allowBabies = false
#Use Whitelist instead of Blacklist for Blocks
useWhitelistBlocks = false
#Use Whitelist instead of Blacklist for Entities
useWhitelistEntities = false
#Use Whitelist instead of Blacklist for Stacking
useWhitelistStacking = false
#Whether the player can hit blocks and entities while carrying or not
hitWhileCarrying = false
#Whether the player drops the carried object when hit or not
dropCarriedWhenHit = false
#Use custom Pickup Scripts. Having this set to false, will not allow you to run scripts, but will increase your performance
useScripts = false
#Allows entities to be stacked on top of each other
stackableEntities = true
#Whether entities' size matters when stacking or not. This means that larger entities cannot be stacked on smaller ones
entitySizeMattersStacking = true
#Usually all the block state information is retained when placing a block that was picked up. But some information is changed to a modified property, like rotation or orientation. In this list, add additional properties that should NOT be saved and instead be updated when placed. Format: modid:block[propertyname]. Note: You don't need to add an entry for every subtype of a same block. For example, we only add an entry for one type of slab, but the change is applied to all slabs.
placementStateExceptions = {placement}
#Whether Players can be picked up. Creative players can't be picked up in Survival Mode
pickupPlayers = true
#Whether players in Survival Mode can pick up unbreakable blocks. Creative players always can.
pickupUnbreakableBlocks = false

[whitelist]
#Whitelist. Read about the format here: https://github.com/Tschipp/CarryOn/wiki/Black---and-Whitelist-Config
#Entities that CAN be picked up (useWhitelistEntities must be true)
allowedEntities = []
#Blocks that CAN be picked up (useWhitelistBlocks must be true)
allowedBlocks = []
#Entities that CAN have other entities stacked on top of them (useWhitelistStacking must be true)
allowedStacking = []

[blacklist]
#Blacklist. Read about the format here: https://github.com/Tschipp/CarryOn/wiki/Black---and-Whitelist-Config
#Blocks that cannot be picked up
forbiddenTiles = {tiles}
#Entities that cannot be picked up
forbiddenEntities = {entities}
#Entities that cannot have other entities stacked on top of them
forbiddenStacking = [\"minecraft:horse\", \"minecraft:ender_dragon\"]

[customPickupConditions]
#Custom Pickup Conditions. Read about the format here: https://github.com/Tschipp/CarryOn/wiki/Custom-Pickup-Condition-Config
#Custom Pickup Conditions for Blocks
customPickupConditionsBlocks = []
#Custom Pickup Conditions for Entities
customPickupConditionsEntities = []",
        placement = list(PLACEMENT_STATE_EXCEPTIONS),
        tiles = list(FORBIDDEN_TILES),
        entities = list(FORBIDDEN_ENTITIES),
    );
    let want: Vec<String> = want_text.lines().map(|l| if l.is_empty() || l.starts_with('[') { l.to_string() } else { format!("\t{l}") }).collect();
    assert_lines(&got, &want, COMMON);
}

// ---------------- Carry On 配置的效果（画法） ----------------

/// mod-config / Carry On 配置的效果 / 不画手臂姿势
#[test]
fn render_arms_off() {
    let (default, off) = default_and_changed("renderArms = true", "renderArms = false");
    let (loaded, empty) = (chest_player(), FakePlayer::default());
    for crouch in [false, true] {
        // 对照：默认配置下搬着箱子会改手臂
        let (with, without) = (setup_anim(&default, &loaded, crouch), setup_anim(&default, &empty, crouch));
        assert_ne!(with.right_arm, without.right_arm, "对照：默认配置下搬着箱子时右臂应该和没搬时不一样（潜行 {crouch}）");
        assert_ne!(with.left_arm, without.left_arm, "对照：默认配置下搬着箱子时左臂应该和没搬时不一样（潜行 {crouch}）");

        let got = setup_anim(&off, &loaded, crouch);
        assert_eq!(got, setup_anim(&off, &empty, crouch), "renderArms = false 时搬着箱子的姿势应该和没搬时一样（潜行 {crouch}）");
        assert_eq!(got, base_pose(), "renderArms = false 时不该改姿势（潜行 {crouch}）");
    }
}

/// mod-config / Carry On 配置的效果 / 正面朝着玩家
#[test]
fn face_player_on() {
    let (default, facing) = default_and_changed("facePlayer = false", "facePlayer = true");
    let player = furnace_player();
    let half_turn = Mat4::from_rotation_y(180f32.to_radians());

    // 第三人称的层：默认的矩阵右边多乘一个绕 Y 转 180°（最后一步平移对整格高的熔炉是 0）
    let l = Mat4::from_scale_rotation_translation(Vec3::splat(0.9375), rot(2.1, 0.15, -0.05), Vec3::new(1.5, -0.7, 2.3));
    let before = third_person(&default, &player, l);
    assert_mat(third_person(&facing, &player, l), before * half_turn, "第三人称，正面朝着玩家");

    // 第一人称：默认是绕 X 转 8°；朝着玩家时先绕 Y 转 180°，再绕 X 转 -8°
    let p = Mat4::from_rotation_translation(rot(0.3, -0.2, 0.1), Vec3::new(0.12, -0.34, -0.56));
    let held = p * Mat4::from_scale(Vec3::splat(2.5)) * Mat4::from_translation(Vec3::new(0.0, -0.5, -1.0));
    let tilt = |deg: f32| Mat4::from_rotation_x(deg.to_radians());
    for hand in [InteractionHand::MainHand, InteractionHand::OffHand] {
        let before = first_person(&default, &player, hand, p);
        assert_mat(before, held * tilt(8.0), "对照：第一人称，默认配置");
        let after = first_person(&facing, &player, hand, p);
        assert_mat(after, held * half_turn * tilt(-8.0), "第一人称，正面朝着玩家");
        // 倾斜跟着变号以后，正好是在默认的矩阵右边多绕竖轴转 180°
        assert_mat(after, before * half_turn, "第一人称，和默认配置比");
    }
}
