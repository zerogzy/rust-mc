//! 场景测试：`attribute` 命令、NBT 的 `attributes`（openspec 变更 player-attributes，specs/commands-entities/spec.md）。
//!
//! 用 `modtest::commandhost::CommandGame`：y < 64 是石头，其余空气，玩家 `Player` 在 (0.5, 64, 0.5)，生存模式。
//! 文字不翻译，反馈是 `键(参数1, 参数2)`。语言键、参数的次序照原版 26.3 `server/commands/AttributeCommand.java`，
//! 数字照 `world/entity/ai/attributes/Attributes.java`。
//! 改了属性以后玩家走、跳、摔、挖、打变成什么样在 `crates/game/tests/scenario/player_attributes.rs`。

use glam::DVec3;
use modtest::commandhost::{CommandGame, error_args, text};
use sim::attribute::{Attribute, Attrs, SavedAttrs, TABLE};
use sim::mob::ext::SavedExt;
use sim::mob::{Kind, Mob};

// ---------------- 辅助 ----------------

const PIG: &str = "@e[type=pig,limit=1]";
const PIG_NAME: &str = "entity.minecraft.pig";

/// 一头猪，在玩家旁边。
fn with_pig() -> (CommandGame, u32) {
    let mut g = CommandGame::new();
    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 3.5));
    (g, pig)
}

fn mob(g: &CommandGame, id: u32) -> &Mob {
    g.host.game.mobs.get(id).unwrap_or_else(|| panic!("没有生物 {id}"))
}

fn only_pig(g: &CommandGame) -> &Mob {
    let all: Vec<&Mob> = g.host.game.mobs.list.iter().filter(|m| m.kind == Kind::Pig).collect();
    assert_eq!(all.len(), 1, "应正好有一头猪");
    all[0]
}

/// 执行一行，要成功，返回 `want`，反馈正好是 `said` 一条。
#[track_caller]
fn says(g: &mut CommandGame, line: &str, want: i32, said: &str) {
    let o = g.run(line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results, [(true, want)], "{line}");
    assert_eq!(o.feedback.iter().map(text).collect::<Vec<_>>(), [said], "{line}");
}

/// 执行一行，要报这个错，参数也对。
#[track_caller]
fn refuses(g: &mut CommandGame, line: &str, key: &str, args: &[&str]) {
    let o = g.run(line);
    let e = o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results));
    let got = error_args(&e);
    assert_eq!((e.key().unwrap_or(""), got.iter().map(String::as_str).collect::<Vec<_>>()), (key, args.to_vec()), "{line}");
}

/// `data get entity <谁> <路径>` 的反馈里的值。
#[track_caller]
fn nbt(g: &mut CommandGame, who: &str, name: &str, path: &str) -> String {
    let line = format!("data get entity {who} {path}");
    let f = g.feedback(&line);
    assert_eq!(f.len(), 1, "{line}：{f:?}");
    let head = format!("commands.data.entity.query({name}, ");
    f[0].strip_prefix(&head).and_then(|s| s.strip_suffix(')')).unwrap_or_else(|| panic!("{line}：{}", f[0])).to_string()
}

// ---------------- attribute 命令 ----------------

// commands-entities / attribute 命令（需求里写的：原版的 40 种属性都认得）
// 次序和数字照 `Attributes.java` 一条条抄：(名字, 默认值, 下限, 上限)。
#[test]
fn all_forty_attributes() {
    let vanilla: [(&str, f64, f64, f64); 40] = [
        ("air_drag_modifier", 1.0, 0.0, 2048.0),
        ("armor", 0.0, 0.0, 30.0),
        ("armor_toughness", 0.0, 0.0, 20.0),
        ("attack_damage", 2.0, 0.0, 2048.0),
        ("attack_knockback", 0.0, 0.0, 5.0),
        ("attack_speed", 4.0, 0.0, 1024.0),
        ("below_name_distance", 10.0, 0.0, 512.0),
        ("block_break_speed", 1.0, 0.0, 1024.0),
        ("block_interaction_range", 4.5, 0.0, 64.0),
        ("bounciness", 0.0, 0.0, 1.0),
        ("burning_time", 1.0, 0.0, 1024.0),
        ("camera_distance", 4.0, 0.0, 32.0),
        ("explosion_knockback_resistance", 0.0, 0.0, 1.0),
        ("entity_interaction_range", 3.0, 0.0, 64.0),
        ("fall_damage_multiplier", 1.0, 0.0, 100.0),
        ("flying_speed", 0.4, 0.0, 1024.0),
        ("follow_range", 32.0, 0.0, 2048.0),
        ("friction_modifier", 1.0, 0.0, 2048.0),
        ("gravity", 0.08, -1.0, 1.0),
        // Java 里是 0.42F，传进去变成双精度
        ("jump_strength", 0.42f32 as f64, 0.0, 32.0),
        ("knockback_resistance", 0.0, -2.0, 1.0),
        ("luck", 0.0, -1024.0, 1024.0),
        ("max_absorption", 0.0, 0.0, 2048.0),
        ("max_health", 20.0, 1.0, 1024.0),
        ("mining_efficiency", 0.0, 0.0, 1024.0),
        ("movement_efficiency", 0.0, 0.0, 1.0),
        ("movement_speed", 0.7, 0.0, 1024.0),
        ("name_tag_distance", 64.0, 0.0, 512.0),
        ("oxygen_bonus", 0.0, 0.0, 1024.0),
        ("safe_fall_distance", 3.0, -1024.0, 1024.0),
        ("scale", 1.0, 0.0625, 16.0),
        ("sneaking_speed", 0.3, 0.0, 1.0),
        ("spawn_reinforcements", 0.0, 0.0, 1.0),
        ("step_height", 0.6, 0.0, 10.0),
        ("submerged_mining_speed", 0.2, 0.0, 20.0),
        ("sweeping_damage_ratio", 0.0, 0.0, 1.0),
        ("tempt_range", 10.0, 0.0, 2048.0),
        ("water_movement_efficiency", 0.0, 0.0, 1.0),
        ("waypoint_transmit_range", 0.0, 0.0, 6.0e7),
        ("waypoint_receive_range", 0.0, 0.0, 6.0e7),
    ];
    let mut g = CommandGame::new();
    for (name, default, min, max) in vanilla {
        let id = format!("minecraft:{name}");
        let rows: Vec<_> = TABLE.iter().filter(|r| r.0 == id).collect();
        assert_eq!(rows.len(), 1, "{id} 应正好有一行");
        assert_eq!((rows[0].1, rows[0].2, rows[0].3), (default, min, max), "{id}");
        // 命令认得：带不带命名空间都行；玩家没有的也是报没有这种属性，不是认不得
        for id in [name, id.as_str()] {
            let e = g.run(&format!("attribute @s {id} get")).error;
            let key = e.as_ref().and_then(|e| e.key());
            assert!(matches!(key, None | Some("commands.attribute.failed.no_attribute")) && (e.is_none() || key.is_some()), "{id}：{e:?}");
        }
    }
}

// commands-entities / attribute 命令 / 看和改基础值
#[test]
fn get_and_change_base() {
    let (mut g, pig) = with_pig();
    let a = format!("attribute {PIG} max_health");
    says(&mut g, &format!("{a} get"), 10, "commands.attribute.value.get.success(attribute.name.max_health, entity.minecraft.pig, 10.0)");
    says(&mut g, &format!("{a} base set 40"), 1, "commands.attribute.base_value.set.success(attribute.name.max_health, entity.minecraft.pig, 40.0)");
    // 倍数只乘在返回值上，反馈里是原来的数
    says(&mut g, &format!("{a} get 2"), 80, "commands.attribute.value.get.success(attribute.name.max_health, entity.minecraft.pig, 40.0)");
    assert_eq!(mob(&g, pig).attribute_value(Attribute::MaxHealth), 40.0);
    says(&mut g, &format!("{a} base reset"), 1, "commands.attribute.base_value.reset.success(attribute.name.max_health, entity.minecraft.pig, 10.0)");
    says(&mut g, &format!("{a} base get"), 10, "commands.attribute.base_value.get.success(attribute.name.max_health, entity.minecraft.pig, 10.0)");
}

// commands-entities / attribute 命令（需求里写的：返回值乘倍数以后去掉小数）
#[test]
fn scale_drops_the_fraction() {
    let (mut g, _) = with_pig();
    let a = format!("attribute {PIG} movement_speed");
    assert_eq!(g.ok(&format!("{a} get 10")), 2, "0.25 × 10 = 2.5");
    assert_eq!(g.ok(&format!("{a} base get 10")), 2);
    assert_eq!(g.ok(&format!("{a} get -10")), -2, "往 0 去掉小数");
    g.ok(&format!("{a} modifier add t:a 0.19 add_value"));
    assert_eq!(g.ok(&format!("{a} modifier value get t:a 10")), 1);
    assert_eq!(g.ok(&format!("{a} modifier value get t:a")), 0);
}

// commands-entities / attribute 命令 / 修饰符
#[test]
fn modifiers() {
    let mut g = CommandGame::new();
    let a = "attribute @s max_health";
    says(&mut g, &format!("{a} modifier add t:a 10 add_value"), 1, "commands.attribute.modifier.add.success(t:a, attribute.name.max_health, Player)");
    says(&mut g, &format!("{a} modifier add t:b 0.5 add_multiplied_base"), 1, "commands.attribute.modifier.add.success(t:b, attribute.name.max_health, Player)");
    says(&mut g, &format!("{a} modifier add t:c 1 add_multiplied_total"), 1, "commands.attribute.modifier.add.success(t:c, attribute.name.max_health, Player)");
    // (20 + 10) × (1 + 0.5) × (1 + 1)
    says(&mut g, &format!("{a} get"), 90, "commands.attribute.value.get.success(attribute.name.max_health, Player, 90.0)");
    assert_eq!(g.ok(&format!("{a} base get")), 20, "基础值不变");
    says(&mut g, &format!("{a} modifier value get t:b 10"), 5, "commands.attribute.modifier.value.get.success(t:b, attribute.name.max_health, Player, 0.5)");
    says(&mut g, &format!("{a} modifier remove t:c"), 1, "commands.attribute.modifier.remove.success(t:c, attribute.name.max_health, Player)");
    says(&mut g, &format!("{a} get"), 45, "commands.attribute.value.get.success(attribute.name.max_health, Player, 45.0)");
}

// commands-entities / attribute 命令 / 已经有了和没有
#[test]
fn modifier_present_or_missing() {
    let mut g = CommandGame::new();
    let a = "attribute @s max_health";
    g.ok(&format!("{a} modifier add t:a 10 add_value"));
    // 三个参数的次序两种错误不一样（`AttributeCommand` 开头的两个 Dynamic3CommandExceptionType）
    refuses(&mut g, &format!("{a} modifier add t:a 5 add_multiplied_base"), "commands.attribute.failed.modifier_already_present", &["t:a", "attribute.name.max_health", "Player"]);
    assert_eq!(g.ok(&format!("{a} get")), 30, "原来的还在，没换掉");
    let missing = ["attribute.name.max_health", "Player", "t:nosuch"];
    refuses(&mut g, &format!("{a} modifier remove t:nosuch"), "commands.attribute.failed.no_modifier", &missing);
    refuses(&mut g, &format!("{a} modifier value get t:nosuch"), "commands.attribute.failed.no_modifier", &missing);
    // 别的属性上的同一个 id 不算
    refuses(&mut g, "attribute @s armor modifier remove t:a", "commands.attribute.failed.no_modifier", &["attribute.name.armor", "Player", "t:a"]);
}

// commands-entities / attribute 命令 / 没有这种属性
#[test]
fn no_such_attribute() {
    let (mut g, _) = with_pig();
    refuses(&mut g, &format!("attribute {PIG} attack_damage get"), "commands.attribute.failed.no_attribute", &[PIG_NAME, "attribute.name.attack_damage"]);
    refuses(&mut g, &format!("attribute {PIG} attack_damage base set 3"), "commands.attribute.failed.no_attribute", &[PIG_NAME, "attribute.name.attack_damage"]);
    refuses(&mut g, &format!("attribute {PIG} attack_damage base reset"), "commands.attribute.failed.no_attribute", &[PIG_NAME, "attribute.name.attack_damage"]);
    g.drop_item("stone", 1, DVec3::new(6.5, 64.0, 0.5));
    assert_eq!(g.fail("attribute @e[type=item,limit=1] max_health get"), "commands.attribute.failed.entity");
    refuses(&mut g, &format!("attribute {PIG} minecraft:nosuch get"), "argument.resource.not_found", &["minecraft:nosuch", "minecraft:attribute"]);
}

// commands-entities / attribute 命令 / 夹在上下限里
#[test]
fn clamped_to_range() {
    let mut g = CommandGame::new();
    says(&mut g, "attribute @s max_health base set 5000", 1, "commands.attribute.base_value.set.success(attribute.name.max_health, Player, 5000.0)");
    says(&mut g, "attribute @s max_health get", 1024, "commands.attribute.value.get.success(attribute.name.max_health, Player, 1024.0)");
    says(&mut g, "attribute @s max_health base get", 5000, "commands.attribute.base_value.get.success(attribute.name.max_health, Player, 5000.0)");
    // 下限是 1
    g.ok("attribute @s max_health base set -3");
    assert_eq!((g.ok("attribute @s max_health get"), g.ok("attribute @s max_health base get")), (1, -3));
}

// ---------------- attributes 的 NBT ----------------

// commands-entities / attributes 的 NBT / 召唤时带上
#[test]
fn summon_with_attributes() {
    let mut g = CommandGame::new();
    g.ok(r#"summon pig ~ ~ ~ {attributes:[{id:"minecraft:max_health",base:40d},{id:"minecraft:nosuch",base:1d}],Health:40f}"#);
    assert_eq!(only_pig(&g).health, 40.0);
    assert_eq!(g.ok(&format!("attribute {PIG} max_health base get")), 40);
    assert_eq!(g.ok(&format!("attribute {PIG} max_health get")), 40);
}

// commands-entities / attributes 的 NBT（需求里写的：`data` 命令写进去当场起作用，这个实体没有的跳过）
#[test]
fn data_merge_attributes() {
    let (mut g, _) = with_pig();
    g.ok(&format!(
        r#"data merge entity {PIG} {{attributes:[{{id:"minecraft:attack_damage",base:9d}},{{id:"minecraft:movement_speed",base:0.5d,modifiers:[{{id:"t:a",amount:1d,operation:"add_multiplied_total"}}]}}]}}"#
    ));
    assert_eq!(g.ok(&format!("attribute {PIG} movement_speed base get 10")), 5);
    assert_eq!(g.ok(&format!("attribute {PIG} movement_speed get 10")), 10);
    assert_eq!(g.fail(&format!("attribute {PIG} attack_damage get")), "commands.attribute.failed.no_attribute");
    assert_eq!(g.fail(&format!(r#"data get entity {PIG} attributes[{{id:"minecraft:attack_damage"}}]"#)), "arguments.nbtpath.nothing_found");
}

// commands-entities / attributes 的 NBT / 读出来
#[test]
fn read_attributes() {
    let (mut g, _) = with_pig();
    g.ok(&format!("attribute {PIG} movement_speed modifier add t:a 0.1 add_value"));
    g.ok(&format!("attribute {PIG} max_health base set 40"));
    let speed = r#"attributes[{id:"minecraft:movement_speed"}]"#;
    assert_eq!(nbt(&mut g, PIG, PIG_NAME, &format!("{speed}.id")), r#""minecraft:movement_speed""#);
    assert_eq!(nbt(&mut g, PIG, PIG_NAME, &format!("{speed}.base")), "0.25d");
    assert_eq!(g.ok(&format!("data get entity {PIG} {speed}.modifiers")), 1, "一个修饰符");
    let m = format!(r#"{speed}.modifiers[{{id:"t:a"}}]"#);
    assert_eq!(nbt(&mut g, PIG, PIG_NAME, &format!("{m}.amount")), "0.1d");
    assert_eq!(nbt(&mut g, PIG, PIG_NAME, &format!("{m}.operation")), r#""add_value""#);
    // 没有修饰符的不写 modifiers
    let health = r#"attributes[{id:"minecraft:max_health"}]"#;
    assert_eq!(nbt(&mut g, PIG, PIG_NAME, &format!("{health}.base")), "40.0d");
    assert_eq!(g.fail(&format!("data get entity {PIG} {health}.modifiers")), "arguments.nbtpath.nothing_found");
}

// commands-entities / attributes 的 NBT（需求里写的：玩家的 NBT 里也有）
#[test]
fn read_player_attributes() {
    let mut g = CommandGame::new();
    g.ok("attribute @s max_health base set 30");
    g.ok("attribute @s max_health modifier add t:a 0.5 add_multiplied_base");
    let health = r#"attributes[{id:"minecraft:max_health"}]"#;
    assert_eq!(nbt(&mut g, "@s", "Player", &format!("{health}.base")), "30.0d");
    assert_eq!(nbt(&mut g, "@s", "Player", &format!(r#"{health}.modifiers[{{id:"t:a"}}].amount"#)), "0.5d");
    assert_eq!(nbt(&mut g, "@s", "Player", &format!(r#"{health}.modifiers[{{id:"t:a"}}].operation"#)), r#""add_multiplied_base""#);
}

/// 改过的属性走一遍 JSON 文本，和真的存档一样。
fn through_text(s: &SavedAttrs) -> SavedAttrs {
    let line = serde_json::to_string(s).expect("写不出来");
    serde_json::from_str(&line).unwrap_or_else(|e| panic!("读不回来：{e}：{line}"))
}

/// 看四样：值、基础值、修饰符的数，命令的反馈（带着双精度的全部数字）。
fn look(g: &mut CommandGame, who: &str, attr: &str) -> Vec<String> {
    ["get", "base get", "modifier value get t:a"].iter().flat_map(|q| g.feedback(&format!("attribute {who} {attr} {q}"))).collect()
}

// commands-entities / attributes 的 NBT / 存和读
#[test]
fn save_and_load() {
    let (mut g, pig) = with_pig();
    g.ok("attribute @s movement_speed base set 0.123");
    g.ok("attribute @s movement_speed modifier add t:a 0.3 add_multiplied_total");
    g.ok("attribute @s gravity base set 0.05");
    g.ok(&format!("attribute {PIG} max_health base set 33.3"));
    g.ok(&format!("attribute {PIG} max_health modifier add t:a 0.1 add_multiplied_base"));
    let before = [look(&mut g, "@s", "movement_speed"), look(&mut g, PIG, "max_health")];
    assert!(before.iter().all(|b| b.len() == 3), "前提：{before:?}");
    let (speed, health) = (g.host.game.player.attribute_value(Attribute::MovementSpeed), mob(&g, pig).attribute_value(Attribute::MaxHealth));

    let player = through_text(&g.host.game.player.vitals.attrs.save());
    let ext = mob(&g, pig).save_ext();
    let own = through_text(&SavedAttrs { bases: ext.bases.clone(), modifiers: ext.modifiers.clone() });
    let ext = SavedExt { bases: own.bases, modifiers: own.modifiers, ..ext };

    // 另开一局，都是没改过的
    let (mut g, pig) = with_pig();
    assert_eq!((g.ok("attribute @s movement_speed base get 1000"), g.ok(&format!("attribute {PIG} max_health get"))), (100, 10), "前提：新的一局没改过");
    g.host.game.player.vitals.attrs = Attrs::load(&player);
    let game = &mut g.host.game;
    game.mobs.list.iter_mut().find(|m| m.id == pig).unwrap().load_ext(&ext, &game.hooks);

    assert_eq!([look(&mut g, "@s", "movement_speed"), look(&mut g, PIG, "max_health")], before);
    assert_eq!(g.host.game.player.attribute_value(Attribute::MovementSpeed), speed);
    assert_eq!(mob(&g, pig).attribute_value(Attribute::MaxHealth), health);
    assert_eq!(g.ok("attribute @s gravity base get 100"), 5);
}
