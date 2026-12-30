//! 场景测试：commands-entities（openspec 变更 commands-entity-data，specs/commands-entities/spec.md）。
//!
//! 管 7 条需求：实体的 UUID、掉落物和命令实体、实体的 NBT、方块的 NBT、execute on、原版的实体类型标签；
//! 「展示实体的画面」在客户端，不在本文件。规格里每个场景至少一个测试，另外每条命令补一个失败的场景。
//!
//! 用 `modtest::commandhost::CommandGame`：y < 64 是石头，其余空气，玩家 `Player` 在 (0.5, 64, 0.5)，生存模式，物品栏是空的。
//! 文字不翻译，反馈是 `键(参数1, 参数2)`。语言键、NBT 的键名和默认值照原版 26.3：
//! `server/commands/data/{EntityDataAccessor,BlockDataAccessor}`、`server/commands/{SummonCommand,ExecuteCommand}`、
//! `world/entity/{Entity,Display,Interaction,Marker}`、`world/entity/item/ItemEntity`。

use glam::{DVec3, IVec3};
use modtest::commandhost::CommandGame;
use modtest::stack;
use sim::commands::{EntityId, Thing, ThingKind};
use sim::hooks::command::{CommandError, PLAYER_NAME, PermissionLevel};
use sim::mob::{Kind, Mob, flag};

// ---------------- 辅助 ----------------

/// 只有一个玩家时他的实体。
const ME: EntityId = EntityId::Player(sim::mob::PLAYER);

/// 离线模式下 `Player` 的 UUID（`UUID.nameUUIDFromBytes("OfflinePlayer:Player")`）。
const PLAYER_UUID: &str = "a01e3843-e521-3998-958a-f459800e4d11";
const PLAYER_UUID_INTS: [i32; 4] = [-1608632253, -450807400, -1786055591, -2146546415];

const NOT_FOUND: &str = "argument.entity.notfound.entity";
const UNCHANGED: &str = "commands.data.merge.failed";
const NO_BLOCK_ENTITY: &str = "commands.data.block.invalid";
const IF_FAIL: &str = "commands.execute.conditional.fail";

/// 执行一行，要报错，得到错误。
fn error(g: &mut CommandGame, line: &str) -> CommandError {
    let o = g.run(line);
    assert!(o.results.iter().all(|r| !r.0), "{line} 报错的同时又算成功：{o:?}");
    o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results))
}

/// 错误的语言键和参数。
fn key_args(e: &CommandError) -> (&str, Vec<&str>) {
    (e.key().unwrap_or(""), e.args().iter().map(String::as_str).collect())
}

/// 解析一行，要解析得过，得到列出的缺的东西。
fn missing(g: &CommandGame, line: &str) -> Vec<String> {
    match g.commands.parse(line, PermissionLevel::Gamemasters) {
        Ok(p) => p.missing().to_vec(),
        Err(e) => panic!("{line} 解析不过：{e:?}"),
    }
}

/// `UUID.toString`：自己算，不用引擎的那个函数。
fn uuid_text(u: [i32; 4]) -> String {
    let h: String = u.iter().map(|v| format!("{:08x}", *v as u32)).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// `[I; a, b, c, d]`：`data get` 的反馈里整数数组的写法。
fn ints(u: [i32; 4]) -> String {
    format!("[I; {}, {}, {}, {}]", u[0], u[1], u[2], u[3])
}

fn mob(g: &CommandGame, id: u32) -> &Mob {
    g.host.game.mobs.get(id).unwrap_or_else(|| panic!("没有生物 {id}"))
}

/// 世界里唯一的那只生物。
fn only_mob(g: &CommandGame) -> u32 {
    let list = &g.host.game.mobs.list;
    assert_eq!(list.len(), 1, "应该正好有一只生物");
    list[0].id
}

/// 唯一的那个命令实体。
fn only_thing(g: &CommandGame) -> Thing {
    let t = g.commands.things();
    assert_eq!(t.len(), 1, "应该正好有一个命令实体：{t:?}");
    t[0].clone()
}

fn has_tag(g: &CommandGame, id: EntityId, tag: &str) -> bool {
    g.commands.tags(id).is_some_and(|t| t.contains(tag))
}

/// `data get entity <谁> <路径>` 的反馈。
fn query(g: &mut CommandGame, who: &str, path: &str) -> Vec<String> {
    g.feedback(&format!("data get entity {who} {path}"))
}

/// 实体那条反馈的样子：`commands.data.entity.query(名字, 值)`。
fn entity_query(name: &str, value: &str) -> [String; 1] {
    [format!("commands.data.entity.query({name}, {value})")]
}

/// 方块那条反馈的样子：`commands.data.block.query(x, y, z, 值)`。
fn block_query(p: [i32; 3], value: &str) -> [String; 1] {
    [format!("commands.data.block.query({}, {}, {}, {value})", p[0], p[1], p[2])]
}

/// 方块实体里的格子。
fn slots(g: &CommandGame, p: [i32; 3]) -> Vec<sim::item::Slot> {
    g.host.game.lv.entities.get(&IVec3::from_array(p)).unwrap_or_else(|| panic!("{p:?} 没有方块实体")).items.clone()
}

fn chat(g: &CommandGame) -> Vec<&str> {
    g.host.chat.iter().map(|c| c.0.as_str()).collect()
}

fn near(a: DVec3, b: DVec3) -> bool {
    (a - b).abs().max_element() < 1e-6
}

const CHEST: [i32; 3] = [2, 70, 2];
const CHEST_WITH_STONE: &str = r#"setblock 2 70 2 chest{Items:[{Slot:3b,id:"minecraft:stone",count:2}]}"#;

// ---------------- 实体的 UUID ----------------

/// 能力 commands-entities / 实体的 UUID / 玩家的 UUID
#[test]
fn player_uuid_is_offline_uuid() {
    let mut g = CommandGame::new();
    assert_eq!(PLAYER_NAME, "Player", "前提：玩家叫 Player");
    assert_eq!(query(&mut g, "@s", "UUID"), entity_query("Player", "[I; -1608632253, -450807400, -1786055591, -2146546415]"));
    assert_eq!(g.commands.uuid_of(ME), Some(PLAYER_UUID_INTS));
    // 四个数的数组，读数返回长度
    assert_eq!(g.ok("data get entity @s UUID"), 4);
    // 写成字符串能选到玩家自己
    assert_eq!(g.ok(&format!("tag {PLAYER_UUID} add me")), 1);
    assert!(has_tag(&g, ME, "me"));
}

/// 能力 commands-entities / 实体的 UUID / 用 UUID 选实体
#[test]
fn select_by_uuid() {
    let mut g = CommandGame::new();
    g.ok("summon pig 3 64 3");
    let pig = only_mob(&g);
    let other = g.mob(Kind::Pig, DVec3::new(6.5, 64.0, 0.5));
    let u = g.mob_name(pig);
    let ints_of = g.commands.uuid_of(EntityId::Mob(pig)).expect("问过名字以后要有 UUID");
    assert_eq!(u, uuid_text(ints_of), "记分板里的名字是 UUID 小写带连字符的写法");
    // 版本 4、变体 2（`Mth.createInsecureUUID`）
    assert_eq!(u.as_bytes()[14], b'4', "{u}");
    assert!(matches!(u.as_bytes()[19], b'8' | b'9' | b'a' | b'b'), "{u}");
    assert_ne!(u, PLAYER_UUID);
    assert_ne!(u, g.mob_name(other), "两头猪的 UUID 不一样");
    // 再问一次不变
    assert_eq!(g.mob_name(pig), u);

    assert_eq!(g.ok(&format!("tag {u} add x")), 1);
    assert!(has_tag(&g, EntityId::Mob(pig), "x"));
    assert!(!has_tag(&g, EntityId::Mob(other), "x"));
    assert!(!has_tag(&g, ME, "x"));
    assert_eq!(g.ok("execute if entity @e[tag=x]"), 1);
    // NBT 里的 UUID 是同一个
    assert_eq!(query(&mut g, &u, "UUID"), entity_query("entity.minecraft.pig", &ints(ints_of)));

    // 没有实体用的 UUID
    let e = error(&mut g, "tag 00000000-0000-4000-8000-000000000001 add x");
    assert_eq!(key_args(&e), (NOT_FOUND, vec![]));
}

/// 能力 commands-entities / 实体的 UUID / 分数记在 UUID 上
#[test]
fn scores_are_kept_under_uuid() {
    let mut g = CommandGame::new();
    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    g.ok("scoreboard objectives add obj dummy");
    assert_eq!(g.ok("scoreboard players set @e[type=pig,limit=1] obj 7"), 7);
    let u = g.mob_name(pig);
    assert_eq!(g.score(&u, "obj"), Some(7));

    g.save_and_load();
    let pig = only_mob(&g);
    assert_eq!(g.commands.uuid_of(EntityId::Mob(pig)).map(uuid_text), Some(u.clone()), "读回来 UUID 变了");
    assert_eq!(g.mob_name(pig), u);
    assert_eq!(g.score(&u, "obj"), Some(7));
    assert_eq!(g.ok("scoreboard players get @e[type=pig,limit=1] obj"), 7);
    assert_eq!(g.ok(&format!("scoreboard players get {u} obj")), 7);
    // `Scoreboard.getTrackedPlayers` 是 `ScoreHolder.forNameOnly`：列出来的是记分板里的名字（UUID），不是实体的显示名。
    // 放在最后：前面存档的断言不被它挡住。
    assert_eq!(g.feedback("scoreboard players list"), [format!("commands.scoreboard.players.list.success(1, {u})")]);
}

// ---------------- 掉落物和命令实体 ----------------

/// 能力 commands-entities / 掉落物和命令实体 / 召唤和选中掉落物
#[test]
fn summon_and_select_item() {
    let mut g = CommandGame::new();
    assert!(g.host.drops.is_empty());
    assert_eq!(g.ok(r#"summon item ~ ~1 ~ {Item:{id:"minecraft:stone",count:3},Tags:["d"]}"#), 1);
    assert_eq!(g.host.drops.len(), 1, "{:?}", g.host.drops);
    let d = g.host.drops[0].clone();
    assert_eq!(d.stack, stack("stone", 3));
    assert!(near(d.pos, DVec3::new(0.5, 65.0, 0.5)), "掉落物在 {}", d.pos);
    assert!(has_tag(&g, EntityId::Item(d.id), "d"));

    assert_eq!(g.ok("execute if entity @e[type=item,tag=d]"), 1);
    assert_eq!(g.ok("execute if entity @e[type=item]"), 1);
    assert_eq!(g.fail("execute if entity @e[type=item,tag=nope]"), IF_FAIL);
    // 不是别的种类
    assert_eq!(g.fail("execute if entity @e[type=!item,type=!player]"), IF_FAIL);

    assert_eq!(g.ok("kill @e[type=item]"), 1);
    assert!(g.host.drops.is_empty(), "{:?}", g.host.drops);
    assert_eq!(g.fail("kill @e[type=item]"), NOT_FOUND);
}

/// 能力 commands-entities / 掉落物和命令实体 / 召唤和选中掉落物（世界里本来就有的掉落物：选中、距离、`tp`、`tag`、记分）
#[test]
fn existing_items_are_entities() {
    let mut g = CommandGame::new();
    let far = g.drop_item("stone", 4, DVec3::new(9.5, 64.0, 0.5));
    let close = g.drop_item("dirt", 1, DVec3::new(2.5, 64.0, 0.5));
    assert_eq!(g.ok("execute if entity @e[type=item]"), 2);
    assert_eq!(g.ok("tag @e[type=item,distance=..5] add near"), 1);
    assert!(has_tag(&g, EntityId::Item(close), "near"));
    assert!(!has_tag(&g, EntityId::Item(far), "near"));

    assert_eq!(g.ok("tp @e[tag=near] 5 71 5"), 1);
    let at = |g: &CommandGame, id: u32| g.host.drops.iter().find(|d| d.id == id).expect("掉落物不见了").pos;
    assert!(near(at(&g, close), DVec3::new(5.5, 71.0, 5.5)), "{}", at(&g, close));
    assert!(near(at(&g, far), DVec3::new(9.5, 64.0, 0.5)), "{}", at(&g, far));

    g.ok("scoreboard objectives add obj dummy");
    assert_eq!(g.ok("scoreboard players set @e[tag=near] obj 3"), 3);
    assert_eq!(g.ok("execute if entity @e[type=item,scores={obj=3}]"), 1);

    // 存了再读：标签和分数跟着掉落物
    g.save_and_load();
    assert_eq!(g.ok("execute if entity @e[type=item,tag=near,scores={obj=3}]"), 1);
    assert_eq!(g.ok("kill @e[type=item,tag=near]"), 1);
    assert_eq!(g.host.drops.iter().map(|d| d.stack.clone()).collect::<Vec<_>>(), [stack("stone", 4)]);
}

/// 能力 commands-entities / 掉落物和命令实体 / 标记实体
#[test]
fn marker_entity() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok(r#"summon marker 3 70 3 {Tags:["m"]}"#), 1);
    let t = only_thing(&g);
    assert_eq!(t.kind, ThingKind::Marker);
    assert!(near(t.pos, DVec3::new(3.5, 70.0, 3.5)), "{}", t.pos);
    assert!(has_tag(&g, EntityId::Thing(t.id), "m"));

    assert_eq!(g.ok("tp @e[type=marker] 5 71 5"), 1);
    assert!(near(only_thing(&g).pos, DVec3::new(5.5, 71.0, 5.5)), "{}", only_thing(&g).pos);
    assert!(g.is(5, 71, 5, "air"));
    assert_eq!(g.ok("execute at @e[tag=m] run setblock ~ ~ ~ stone"), 1);
    assert!(g.is(5, 71, 5, "stone"));
    assert!(g.is(3, 70, 3, "air"), "方块放到了召唤时的位置");

    // 取反选不到它：除了玩家没有别的实体
    assert_eq!(g.fail("execute if entity @e[type=!marker,type=!player]"), IF_FAIL);
    assert_eq!(g.ok("execute if entity @e[type=!marker]"), 1, "只该选到玩家");
    assert_eq!(g.ok("execute if entity @e[type=marker]"), 1);

    // 不动、不受重力：悬在空中走 20 刻还在原地
    g.tick(20);
    assert!(near(only_thing(&g).pos, DVec3::new(5.5, 71.0, 5.5)), "{}", only_thing(&g).pos);

    assert_eq!(g.ok("kill @e[tag=m]"), 1);
    assert!(g.commands.things().is_empty(), "{:?}", g.commands.things());
    assert_eq!(g.fail("execute if entity @e[tag=m]"), IF_FAIL);
    assert_eq!(g.fail("kill @e[tag=m]"), NOT_FOUND);
    assert_eq!(g.fail("tp @e[type=marker] 5 71 5"), NOT_FOUND);
}

/// 能力 commands-entities / 掉落物和命令实体 / 标记实体（五种命令实体：召唤、选中、`tag`、`tp`、记分、`kill`）
#[test]
fn every_command_entity_kind() {
    let kinds = [
        ("marker", ThingKind::Marker),
        ("item_display", ThingKind::ItemDisplay),
        ("block_display", ThingKind::BlockDisplay),
        ("text_display", ThingKind::TextDisplay),
        ("interaction", ThingKind::Interaction),
    ];
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add obj dummy");
    for (i, (name, _)) in kinds.iter().enumerate() {
        assert_eq!(missing(&g, &format!("summon {name} ~ ~ ~")), Vec::<String>::new(), "{name} 不该列为缺");
        assert_eq!(g.feedback(&format!("summon {name} {} 70 0", i * 2)), [format!("commands.summon.success(entity.minecraft.{name})")]);
    }
    let got: Vec<ThingKind> = g.commands.things().iter().map(|t| t.kind).collect();
    assert_eq!(got, kinds.map(|k| k.1));
    assert_eq!(g.ok("execute if entity @e[type=!player]"), 5);

    for (i, (name, kind)) in kinds.iter().enumerate() {
        let id = g.commands.things().iter().find(|t| t.kind == *kind).expect("召唤出来的不见了").id;
        let sel = format!("@e[type={name}]");
        assert_eq!(g.ok(&format!("execute if entity {sel}")), 1, "{name}");
        // 完整 id 也认
        assert_eq!(g.ok(&format!("execute if entity @e[type=minecraft:{name}]")), 1, "{name}");
        // 位置对：以它为圆心 1 格以内只有它
        assert_eq!(g.ok(&format!("execute positioned {} 70 0 if entity @e[type=!player,distance=..1]", i * 2)), 1, "{name}");

        assert_eq!(g.ok(&format!("tag {sel} add t{i}")), 1, "{name}");
        assert!(has_tag(&g, EntityId::Thing(id), &format!("t{i}")), "{name}");
        assert_eq!(g.fail(&format!("tag {sel} add t{i}")), "commands.tag.add.failed", "{name}");
        assert_eq!(g.ok(&format!("execute if entity @e[tag=t{i}]")), 1, "{name}");

        assert_eq!(g.ok(&format!("tp {sel} 1.5 80 {}.5", i)), 1, "{name}");
        let pos = g.commands.thing(id).expect("tp 以后不见了").pos;
        assert!(near(pos, DVec3::new(1.5, 80.0, i as f64 + 0.5)), "{name} 在 {pos}");

        assert_eq!(g.ok(&format!("scoreboard players set {sel} obj {}", i + 1)), i as i32 + 1, "{name}");
        let uuid = g.commands.uuid_of(EntityId::Thing(id)).map(uuid_text).expect("记了分数就有 UUID");
        assert_eq!(g.score(&uuid, "obj"), Some(i as i32 + 1), "{name}");
    }
    for (i, (name, _)) in kinds.iter().enumerate() {
        assert_eq!(g.ok(&format!("kill @e[type={name}]")), 1, "{name}");
        assert_eq!(g.commands.things().len(), 4 - i, "{name} 没去掉");
        assert_eq!(g.fail(&format!("kill @e[type={name}]")), NOT_FOUND, "{name}");
    }
}

/// 能力 commands-entities / 掉落物和命令实体 / 标记实体（`kill` 的反馈里是被去掉的实体的名字：`KillCommand` 用 `getDisplayName`）
#[test]
fn kill_feedback_names_the_command_entity() {
    let mut g = CommandGame::new();
    g.ok("summon marker 3 70 3");
    assert_eq!(g.feedback("kill @e[type=marker]"), ["commands.kill.success.single(entity.minecraft.marker)"]);
    g.ok(r#"summon text_display 3 70 3 {CustomName:"Sign"}"#);
    assert_eq!(g.feedback("kill @e[type=text_display]"), ["commands.kill.success.single(Sign)"]);
    // 几个一起：`commands.kill.success.multiple(个数)`
    g.ok("summon marker 3 70 3");
    g.ok("summon marker 4 70 3");
    assert_eq!(g.feedback("kill @e[type=marker]"), ["commands.kill.success.multiple(2)"]);
}

/// 能力 commands-entities / 掉落物和命令实体 / 召唤和选中掉落物（掉落物的名字是物品的名字：`ItemEntity.getName`）
#[test]
fn kill_feedback_names_the_item() {
    let mut g = CommandGame::new();
    g.drop_item("stone", 3, DVec3::new(2.5, 64.0, 0.5));
    assert_eq!(g.feedback("kill @e[type=item]"), ["commands.kill.success.single(minecraft:stone)"]);
}

/// 能力 commands-entities / 掉落物和命令实体 / 命令实体随存档
#[test]
fn command_entities_survive_save() {
    let mut g = CommandGame::new();
    g.ok(r#"summon marker 3 70 3 {Tags:["m","k"],data:{k:1}}"#);
    g.ok(r#"summon block_display 5.25 71 -2.5 {block_state:"minecraft:stone",Rotation:[45f,10f],billboard:"center",Tags:["b"],NoGravity:1b}"#);
    g.ok("scoreboard objectives add obj dummy");
    g.ok("scoreboard players set @e[type=marker] obj 9");
    let before: Vec<Thing> = g.commands.things().to_vec();
    assert_eq!(before.iter().map(|t| t.kind).collect::<Vec<_>>(), [ThingKind::Marker, ThingKind::BlockDisplay]);
    let nbt_before = [g.feedback("data get entity @e[type=marker,limit=1]"), g.feedback("data get entity @e[type=block_display,limit=1]")];
    assert_eq!(nbt_before.each_ref().map(Vec::len), [1, 1]);
    let uuids = before.iter().map(|t| g.commands.uuid_of(EntityId::Thing(t.id)).expect("读过 NBT 就有 UUID")).collect::<Vec<_>>();
    assert_ne!(uuids[0], uuids[1]);

    g.save_and_load();

    // 位置、朝向、自己的键
    assert_eq!(g.commands.things(), before);
    assert!(near(before[1].pos, DVec3::new(5.25, 71.0, -2.5)), "{}", before[1].pos);
    assert_eq!((before[1].yaw, before[1].pitch), (45.0, 10.0));
    // 标签
    let tags = |g: &CommandGame, t: &Thing| g.commands.tags(EntityId::Thing(t.id)).map(|s| s.iter().cloned().collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(tags(&g, &before[0]), ["k", "m"]);
    assert_eq!(tags(&g, &before[1]), ["b"]);
    // UUID、分数
    let after = before.iter().map(|t| g.commands.uuid_of(EntityId::Thing(t.id))).collect::<Vec<_>>();
    assert_eq!(after, uuids.iter().copied().map(Some).collect::<Vec<_>>());
    assert_eq!(g.score(&uuid_text(uuids[0]), "obj"), Some(9));
    // 整份 NBT（多出来的键也在）
    assert_eq!(g.feedback("data get entity @e[type=marker,limit=1]"), nbt_before[0]);
    assert_eq!(g.feedback("data get entity @e[type=block_display,limit=1]"), nbt_before[1]);
    assert_eq!(g.ok("data get entity @e[type=marker,limit=1] data.k"), 1);
    assert_eq!(query(&mut g, "@e[type=block_display,limit=1]", "NoGravity"), entity_query("entity.minecraft.block_display", "1b"));
    assert_eq!(query(&mut g, "@e[type=block_display,limit=1]", "billboard"), entity_query("entity.minecraft.block_display", "\"center\""));
    assert_eq!(g.ok("execute if entity @e[tag=m,tag=k,type=marker]"), 1);

    // 读回来以后新召唤的不和旧的撞编号
    g.ok("summon marker 0 70 0");
    let mut ids: Vec<u32> = g.commands.things().iter().map(|t| t.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), 3, "{ids:?}");
}

/// 能力 commands-entities / 掉落物和命令实体 / 没给物品的掉落物
#[test]
fn item_without_stack_vanishes() {
    let mut g = CommandGame::new();
    let o = g.run("summon item ~ ~ ~");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(o.results, [(true, 1)]);
    assert!(g.host.drops.is_empty(), "{:?}", g.host.drops);
    assert_eq!(g.fail("execute if entity @e[type=item]"), IF_FAIL);
    assert_eq!(g.fail("kill @e[type=item]"), NOT_FOUND);
    // 物品读不出来（个数是 0）也一样
    assert_eq!(g.ok(r#"summon item ~ ~ ~ {Item:{id:"minecraft:stone",count:0}}"#), 1);
    assert!(g.host.drops.is_empty(), "{:?}", g.host.drops);
}

/// 能力 commands-entities / 掉落物和命令实体 / 召唤不了的情况（`SummonCommand` 的失败）
#[test]
fn summon_failures() {
    let mut g = CommandGame::new();
    // `Level.isInSpawnableBounds`：高度在 -20000000..20000000，水平在 ±30000000 以内
    let e = error(&mut g, "summon marker ~ 20000000 ~");
    assert_eq!(key_args(&e), ("commands.summon.invalidPosition", vec![]));
    assert_eq!(g.ok("summon marker ~ 19999999 ~"), 1);
    g.ok("kill @e[type=marker]");
    let e = error(&mut g, r#"summon item 30000001 70 0 {Item:{id:"minecraft:stone",count:1}}"#);
    assert_eq!(key_args(&e), ("commands.summon.invalidPosition", vec![]));
    assert!(g.commands.things().is_empty() && g.host.drops.is_empty());
    // 原版也没有的种类
    let e = g.commands.parse("summon minecraft:markr", PermissionLevel::Gamemasters).err().expect("解析过了");
    assert_eq!(e.key(), Some("argument.resource.not_found"));
}

// ---------------- 实体的 NBT ----------------

/// 能力 commands-entities / 实体的 NBT / 读
#[test]
fn read_entity_nbt() {
    let mut g = CommandGame::new();
    assert_eq!(query(&mut g, "@s", "Pos"), entity_query("Player", "[0.5d, 64.0d, 0.5d]"));
    assert_eq!(g.ok("data get entity @s Pos"), 3);
    assert_eq!(g.ok("data get entity @s Pos[1]"), 64);
    assert_eq!(query(&mut g, "@s", "Pos[1]"), entity_query("Player", "64.0d"));
    // 带倍数：`commands.data.entity.get(路径, 名字, 倍数, 值)`
    assert_eq!(g.ok("data get entity @s Pos[1] 2"), 128);
    assert_eq!(g.feedback("data get entity @s Pos[1] 2"), ["commands.data.entity.get(Pos[1], Player, 2.00, 128)"]);
    // 玩家的别的键
    assert_eq!(query(&mut g, "@s", "Health"), entity_query("Player", "20.0f"));
    assert_eq!(query(&mut g, "@s", "foodLevel"), entity_query("Player", "20"));
    assert_eq!(query(&mut g, "@s", "playerGameType"), entity_query("Player", "0"));
    assert_eq!(query(&mut g, "@s", "Dimension"), entity_query("Player", "\"minecraft:overworld\""));
    g.host.items[0] = Some(stack("stone", 5));
    assert_eq!(query(&mut g, "@s", "Inventory[0].id"), entity_query("Player", "\"minecraft:stone\""));
    assert_eq!(g.ok("data get entity @s Inventory[{Slot:0b}].count"), 5);

    // 没有这个键
    let e = error(&mut g, "data get entity @s nope");
    assert_eq!(key_args(&e), ("arguments.nbtpath.nothing_found", vec!["nope"]));
    // 不是数不能乘倍数
    let e = error(&mut g, "data get entity @s Pos 2");
    assert_eq!(key_args(&e), ("commands.data.get.invalid", vec!["Pos"]));
    // 实体只能是一个
    let e = g.commands.parse("data get entity @e Pos", PermissionLevel::Gamemasters).err().expect("解析过了");
    assert_eq!(e.key(), Some("argument.entity.toomany"));
    // 一个都没选到
    assert_eq!(g.fail("data get entity @e[type=pig,limit=1] Pos"), NOT_FOUND);
}

/// 能力 commands-entities / 实体的 NBT / 读（生物、掉落物的键）
#[test]
fn read_mob_and_item_nbt() {
    let mut g = CommandGame::new();
    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, -2.5));
    let pig_sel = "@e[type=pig,limit=1]";
    assert_eq!(query(&mut g, pig_sel, "Pos"), entity_query("entity.minecraft.pig", "[3.5d, 64.0d, -2.5d]"));
    assert_eq!(query(&mut g, pig_sel, "Health"), entity_query("entity.minecraft.pig", "10.0f"));
    assert_eq!(mob(&g, pig).health, 10.0);
    assert_eq!(g.ok(&format!("data get entity {pig_sel} Motion")), 3);
    assert_eq!(g.ok(&format!("data get entity {pig_sel} Rotation")), 2);
    // 没有标签时没有 Tags 这个键（`Entity.saveWithoutId`）
    assert_eq!(g.fail(&format!("data get entity {pig_sel} Tags")), "arguments.nbtpath.nothing_found");
    g.ok(&format!("tag {pig_sel} add a"));
    assert_eq!(query(&mut g, pig_sel, "Tags"), entity_query("entity.minecraft.pig", "[\"a\"]"));

    let sheep = g.mob(Kind::Sheep, DVec3::new(-3.5, 64.0, 0.5));
    g.host.game.mobs.list.iter_mut().find(|m| m.id == sheep).unwrap().color = 14;
    assert_eq!(query(&mut g, "@e[type=sheep,limit=1]", "Color"), entity_query("entity.minecraft.sheep", "14b"));
    assert_eq!(query(&mut g, "@e[type=sheep,limit=1]", "Sheared"), entity_query("entity.minecraft.sheep", "0b"));

    g.drop_item("stone", 4, DVec3::new(9.5, 64.0, 0.5));
    let item_sel = "@e[type=item,limit=1]";
    assert_eq!(g.ok(&format!("data get entity {item_sel} Item.count")), 4);
    assert_eq!(g.feedback(&format!("data get entity {item_sel} Item.id")).len(), 1);
    assert!(g.feedback(&format!("data get entity {item_sel} Item.id"))[0].ends_with(", \"minecraft:stone\")"));
    assert_eq!(g.ok(&format!("data get entity {item_sel} Pos[0] 2")), 19);
    g.tick(3);
    assert_eq!(g.ok(&format!("data get entity {item_sel} Age")), 3);
}

/// 能力 commands-entities / 实体的 NBT / 写生物
#[test]
fn write_mob_nbt() {
    let mut g = CommandGame::new();
    g.ok("summon pig 3 64 3");
    let pig = only_mob(&g);
    assert_eq!(mob(&g, pig).health, 10.0, "前提：猪刚出来是满血 10");
    assert_eq!(g.feedback("data merge entity @e[type=pig,limit=1] {Health:3f}"), ["commands.data.entity.modified(entity.minecraft.pig)"]);
    assert_eq!(mob(&g, pig).health, 3.0);
    assert_eq!(g.ok("data modify entity @e[type=pig,limit=1] Pos[1] set value 80d"), 1);
    assert!(near(mob(&g, pig).pos, DVec3::new(3.5, 80.0, 3.5)), "{}", mob(&g, pig).pos);

    let e = error(&mut g, "data merge entity @e[type=pig,limit=1] {Health:3f}");
    assert_eq!(key_args(&e), (UNCHANGED, vec![]));
    assert_eq!(mob(&g, pig).health, 3.0);
    let e = error(&mut g, "data modify entity @e[type=pig,limit=1] Pos[1] set value 80d");
    assert_eq!(key_args(&e), (UNCHANGED, vec![]));

    // 血夹在 0 和上限之间（`LivingEntity.setHealth`）
    assert_eq!(g.ok("data merge entity @e[type=pig,limit=1] {Health:500f}"), 1);
    assert_eq!(mob(&g, pig).health, 10.0);

    // 朝向、速度
    assert_eq!(g.ok("data merge entity @e[type=pig,limit=1] {Rotation:[90f,10f],Motion:[0.0d,0.5d,0.0d]}"), 1);
    assert_eq!((mob(&g, pig).yaw, mob(&g, pig).pitch), (90.0, 10.0));
    assert!(near(mob(&g, pig).vel, DVec3::new(0.0, 0.5, 0.0)), "{}", mob(&g, pig).vel);
}

/// 能力 commands-entities / 实体的 NBT / 写生物（`data remove`、类型不对的值、UUID 改不了）
#[test]
fn remove_wrong_type_and_uuid() {
    let mut g = CommandGame::new();
    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    let sel = "@e[type=pig,limit=1]";
    let uuid = g.mob_name(pig);

    // UUID 改不了：命令照样算成功（`EntityDataAccessor.setData` 载入以后把 UUID 放回去）
    assert_eq!(g.ok(&format!("data merge entity {sel} {{UUID:[I;1,2,3,4]}}")), 1);
    assert_eq!(g.mob_name(pig), uuid);
    assert_eq!(g.ok(&format!("tag {uuid} add still")), 1);
    assert_eq!(g.fail("tag 00000001-0000-0002-0000-000300000004 add x"), NOT_FOUND);

    // 类型不对的值不进字段：满血的猪写一个字符串的 Health，读出来还是数
    assert_eq!(g.ok(&format!("data merge entity {sel} {{Health:\"x\"}}")), 1);
    assert_eq!(mob(&g, pig).health, 10.0);
    assert_eq!(query(&mut g, sel, "Health"), entity_query("entity.minecraft.pig", "10.0f"));
    // Pos 要正好三个数（`Vec3.CODEC`）
    assert_eq!(g.ok(&format!("data merge entity {sel} {{Pos:[1.0d,2.0d]}}")), 1);
    assert!(near(mob(&g, pig).pos, DVec3::new(3.5, 64.0, 0.5)), "{}", mob(&g, pig).pos);

    // remove：多出来的键去得掉，再去一次没有改变
    g.ok(&format!("data merge entity {sel} {{NoAI:1b}}"));
    assert_eq!(g.ok(&format!("data remove entity {sel} NoAI")), 1);
    assert_eq!(g.fail(&format!("data get entity {sel} NoAI")), "arguments.nbtpath.nothing_found");
    let e = error(&mut g, &format!("data remove entity {sel} NoAI"));
    assert_eq!(key_args(&e), (UNCHANGED, vec![]));
    // remove 标签
    g.ok(&format!("tag {sel} add a"));
    g.ok(&format!("tag {sel} add b"));
    assert_eq!(g.ok(&format!("data remove entity {sel} Tags[0]")), 1);
    assert!(!has_tag(&g, EntityId::Mob(pig), "a") && has_tag(&g, EntityId::Mob(pig), "b"), "{:?}", g.commands.tags(EntityId::Mob(pig)));
}

/// 能力 commands-entities / 实体的 NBT / 写生物（掉落物：改物品、拾取冷却；去掉 Item 就消失）
#[test]
fn write_item_nbt() {
    let mut g = CommandGame::new();
    g.drop_item("stone", 3, DVec3::new(2.5, 64.0, 0.5));
    let sel = "@e[type=item,limit=1]";
    assert_eq!(g.ok(&format!("data merge entity {sel} {{Item:{{id:\"minecraft:dirt\",count:5}}}}")), 1);
    assert_eq!(g.host.drops[0].stack, stack("dirt", 5));
    assert_eq!(g.ok(&format!("data modify entity {sel} Item.count set value 7")), 1);
    assert_eq!(g.host.drops[0].stack, stack("dirt", 7));
    assert_eq!(g.ok(&format!("data modify entity {sel} PickupDelay set value 40s")), 1);
    assert_eq!(g.host.drops[0].pickup_delay, 40);
    assert_eq!(g.ok(&format!("data modify entity {sel} Pos set value [4.5d,70.0d,4.5d]")), 1);
    assert!(near(g.host.drops[0].pos, DVec3::new(4.5, 70.0, 4.5)), "{}", g.host.drops[0].pos);
    let e = error(&mut g, &format!("data modify entity {sel} Item.count set value 7"));
    assert_eq!(key_args(&e), (UNCHANGED, vec![]));
    // `ItemEntity.readAdditionalSaveData`：没有物品就 discard
    assert_eq!(g.ok(&format!("data remove entity {sel} Item")), 1);
    assert!(g.host.drops.is_empty(), "{:?}", g.host.drops);
}

/// 能力 commands-entities / 实体的 NBT / 玩家改不了
#[test]
fn player_nbt_is_read_only() {
    let mut g = CommandGame::new();
    let health = g.host.game.player.vitals.health;
    assert_eq!(health, 20.0, "前提：玩家满血");
    for line in [
        "data merge entity @s {Health:1f}",
        "data modify entity @s Health set value 1f",
        "data modify entity @s Pos[1] set value 80d",
        "data remove entity @s Health",
        "data merge entity @s {foo:1b}",
    ] {
        let e = error(&mut g, line);
        assert_eq!(key_args(&e), ("commands.data.entity.invalid", vec![]), "{line}");
    }
    assert_eq!(g.host.game.player.vitals.health, health);
    assert!(near(g.host.game.player.pos, DVec3::new(0.5, 64.0, 0.5)));
    assert_eq!(g.fail("data get entity @s foo"), "arguments.nbtpath.nothing_found");
}

/// 能力 commands-entities / 实体的 NBT / 召唤时带 NBT
#[test]
fn summon_with_nbt() {
    let mut g = CommandGame::new();
    let fb = g.feedback(r#"summon pig ~ ~ ~ {Health:2f,Rotation:[90f,10f],NoAI:1b,CustomName:"Bob"}"#);
    assert_eq!(fb, ["commands.summon.success(Bob)"]);
    let pig = only_mob(&g);
    let m = mob(&g, pig);
    assert_eq!((m.kind, m.health, m.yaw, m.pitch), (Kind::Pig, 2.0, 90.0, 10.0));
    // 召唤的位置盖过 NBT，这里没写 Pos：在玩家脚下
    assert!(near(m.pos, DVec3::new(0.5, 64.0, 0.5)), "{}", m.pos);

    assert_eq!(query(&mut g, "@e[type=pig,limit=1]", "NoAI"), entity_query("Bob", "1b"));
    assert_eq!(g.ok("data get entity @e[type=pig,limit=1] NoAI"), 1);
    assert_eq!(query(&mut g, "@e[type=pig,limit=1]", "CustomName"), entity_query("Bob", "\"Bob\""));

    // 名字选得到它，别的名字选不到，没起名的猪不算
    let plain = g.mob(Kind::Pig, DVec3::new(6.5, 64.0, 0.5));
    assert_eq!(g.ok("tag @e[name=Bob] add bob"), 1);
    assert!(has_tag(&g, EntityId::Mob(pig), "bob"));
    assert!(!has_tag(&g, EntityId::Mob(plain), "bob"));
    assert_eq!(g.fail("tag @e[name=Alice] add x"), NOT_FOUND);
    assert_eq!(g.ok("execute if entity @e[type=pig,name=!Bob]"), 1);

    // NBT 里的 Pos 不算数：召唤在命令写的位置
    g.ok(r#"summon cow 8 64 8 {Pos:[1.0d,90.0d,1.0d],Tags:["c"]}"#);
    let cow = g.host.game.mobs.list.iter().find(|m| m.kind == Kind::Cow).expect("没有牛").pos;
    assert!(near(cow, DVec3::new(8.5, 64.0, 8.5)), "{cow}");
}

/// 能力 commands-entities / 实体的 NBT / 多出来的键
#[test]
fn unknown_keys_are_kept() {
    let mut g = CommandGame::new();
    g.ok("summon marker ~ ~ ~");
    assert_eq!(g.fail("data get entity @e[type=marker,limit=1] data"), "arguments.nbtpath.nothing_found");
    assert_eq!(g.ok("data merge entity @e[type=marker,limit=1] {data:{a:{b:5}}}"), 1);
    assert_eq!(g.ok("data get entity @e[type=marker,limit=1] data.a.b"), 5);
    assert_eq!(query(&mut g, "@e[type=marker,limit=1]", "data"), entity_query("entity.minecraft.marker", "{a: {b: 5}}"));
    // 再并进去一个键，原来的还在
    assert_eq!(g.ok("data modify entity @e[type=marker,limit=1] data.a.c set value \"x\""), 1);
    assert_eq!(query(&mut g, "@e[type=marker,limit=1]", "data.a"), entity_query("entity.minecraft.marker", "{b: 5, c: \"x\"}"));

    // 生物：引擎没有对应东西的键存得进、读得出，类型不变，随存档
    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    assert_eq!(g.ok("data merge entity @e[type=pig,limit=1] {NoAI:1b,Silent:1b,custom:{n:[1,2,3]},Fire:40s}"), 1);
    for (path, value) in [("NoAI", "1b"), ("Silent", "1b"), ("custom.n", "[1, 2, 3]"), ("Fire", "40s")] {
        assert_eq!(query(&mut g, "@e[type=pig,limit=1]", path), entity_query("entity.minecraft.pig", value), "{path}");
    }
    assert_eq!(mob(&g, pig).health, 10.0, "别的键不该动到血");
    g.save_and_load();
    for (path, value) in [("NoAI", "1b"), ("Silent", "1b"), ("custom.n", "[1, 2, 3]"), ("Fire", "40s")] {
        assert_eq!(query(&mut g, "@e[type=pig,limit=1]", path), entity_query("entity.minecraft.pig", value), "存了再读以后的 {path}");
    }
    assert_eq!(g.ok("data get entity @e[type=marker,limit=1] data.a.b"), 5);
}

/// 能力 commands-entities / 没有 AI 的生物 / NoAI 的生物不动
#[test]
fn no_ai_stands_still() {
    let mut g = CommandGame::new();
    g.ok("summon pig 3 70 0 {NoAI:1b}");
    let id = only_mob(&g);
    let other = g.mob(Kind::Pig, DVec3::new(-3.5, 70.0, 0.5));
    let start = mob(&g, id).pos;
    // 两头都有要去的地方，都被打飞
    for m in &mut g.host.game.mobs.list {
        m.goal = Some(m.pos + DVec3::new(0.0, -6.0, 8.0));
        m.vel = DVec3::new(0.2, 0.1, 0.0);
    }
    g.host.game.mob_ticks(60);
    assert_eq!(mob(&g, id).pos, start, "不走、不落、打不飞");
    let moved = mob(&g, other).pos - DVec3::new(-3.5, 70.0, 0.5);
    assert!(moved.y == -6.0 && moved.with_y(0.0).length() > 0.5, "对照：没有 NoAI 的落到地上、挪了地方，实际 {moved}");

    // 照样受伤
    assert_eq!(g.ok("damage @e[type=pig,limit=1,nbt={NoAI:1b}] 1"), 1);
    assert_eq!(mob(&g, id).health, 9.0);

    // 去掉以后又会落下来，这个键不写了
    g.host.game.mobs.get_mut(id).unwrap().vel = DVec3::ZERO;
    assert_eq!(g.ok("data merge entity @e[type=pig,limit=1,nbt={NoAI:1b}] {NoAI:0b}"), 1);
    assert_eq!(g.fail("execute if data entity @e[type=pig,limit=1,sort=nearest] NoAI"), IF_FAIL);
    g.host.game.mob_ticks(60);
    assert_eq!(mob(&g, id).pos.y, 64.0);
}

/// 能力 net-effects / 世界的表现走下行包 / 生物死后的白烟（服务端这一侧，`LivingEntity.makePoofParticles`）
#[test]
fn death_puff_is_poof() {
    use sim::level::Event;
    let mut g = CommandGame::new();
    let id = g.mob(Kind::Cow, DVec3::new(3.5, 64.0, 0.5));
    let (w, h) = (mob(&g, id).width(), mob(&g, id).height());
    g.ok("kill @e[type=cow]");
    let mut puffs = Vec::new();
    for _ in 0..25 {
        g.host.game.mob_ticks(1);
        let mut all = g.events();
        all.append(&mut g.host.game.mobs.out.events);
        puffs.extend(all.into_iter().filter_map(|e| if let Event::Puff { kind, pos, spread, count } = e { Some((kind, pos, spread, count)) } else { None }));
    }
    assert!(g.host.game.mobs.get(id).is_none(), "前提：牛没了");
    let [(kind, pos, spread, count)] = puffs[..] else { panic!("应正好冒一次：{puffs:?}") };
    assert_eq!((kind, count, spread), ("poof", 20, DVec3::new(w, h * 0.5, w)));
    assert!((pos.y - (64.0 + h * 0.5)).abs() < 1e-9, "身子正中：{pos}");
}

/// 能力 commands-entities / 实体的 NBT / nbt 条件
#[test]
fn nbt_selector_option() {
    let mut g = CommandGame::new();
    let weak = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    let strong = g.mob(Kind::Pig, DVec3::new(6.5, 64.0, 0.5));
    g.ok("data merge entity @e[type=pig,limit=1,sort=nearest] {Health:2f}");
    assert_eq!((mob(&g, weak).health, mob(&g, strong).health), (2.0, 10.0), "前提：近的那头血是 2");

    assert_eq!(g.ok("tag @e[type=pig,nbt={Health:2f}] add weak"), 1);
    assert!(has_tag(&g, EntityId::Mob(weak), "weak") && !has_tag(&g, EntityId::Mob(strong), "weak"));
    assert_eq!(g.ok("tag @e[type=pig,nbt=!{Health:2f}] add strong"), 1);
    assert!(has_tag(&g, EntityId::Mob(strong), "strong") && !has_tag(&g, EntityId::Mob(weak), "strong"));
    // 类型不一样不算相等（`NbtUtils.compareNbt`）
    assert_eq!(g.fail("execute if entity @e[type=pig,nbt={Health:2}]"), IF_FAIL);
    // 列表：写的每一项实体那边都要有
    assert_eq!(g.ok(r#"execute if entity @e[nbt={Tags:["weak"]}]"#), 1);
    assert_eq!(g.fail(r#"execute if entity @e[nbt={Tags:["weak","strong"]}]"#), IF_FAIL);
    // 两个 nbt= 都要满足
    assert_eq!(g.ok(r#"execute if entity @e[nbt={Tags:["strong"]},nbt=!{Health:2f}]"#), 1);
    assert_eq!(g.fail(r#"execute if entity @e[nbt={Tags:["strong"]},nbt={Health:2f}]"#), IF_FAIL);

    // 规格的两条
    assert_eq!(g.ok("kill @e[type=pig,nbt={Health:2f}]"), 1);
    assert_eq!(g.ok("execute if entity @e[type=pig,nbt=!{Health:2f}]"), 1);
    assert_eq!(mob(&g, strong).health, 10.0, "杀错了猪");
    assert_eq!(g.fail("kill @e[type=pig,nbt={Health:2f}]"), NOT_FOUND);

    // 玩家多一个 SelectedItem（`EntitySelectorOptions` 的 nbt）
    assert_eq!(g.fail(r#"execute if entity @a[nbt={SelectedItem:{id:"minecraft:stone"}}]"#), IF_FAIL);
    g.host.items[0] = Some(stack("stone", 1));
    assert_eq!(g.ok(r#"execute if entity @a[nbt={SelectedItem:{id:"minecraft:stone"}}]"#), 1);
    assert_eq!(g.fail(r#"execute if entity @a[nbt={SelectedItem:{id:"minecraft:dirt"}}]"#), IF_FAIL);
    // 命令实体
    g.ok(r#"summon text_display ~ ~ ~ {text:"hi"}"#);
    g.ok(r#"summon text_display ~ ~ ~ {text:"ho"}"#);
    assert_eq!(g.ok(r#"execute if entity @e[type=text_display,nbt={text:"hi"}]"#), 1);
    assert_eq!(g.ok(r#"execute if entity @e[type=text_display,nbt={billboard:"fixed"}]"#), 2);
}

/// 能力 commands-entities / 实体的 NBT / 存进实体
#[test]
fn store_into_entity() {
    let mut g = CommandGame::new();
    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    g.ok("scoreboard objectives add obj dummy");
    g.ok("scoreboard players set #n obj 6");
    let o = g.run("execute store result entity @e[type=pig,limit=1] Health float 0.5 run scoreboard players get #n obj");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(o.results, [(true, 6)]);
    assert_eq!(mob(&g, pig).health, 3.0);
    assert_eq!(query(&mut g, "@e[type=pig,limit=1]", "Health"), entity_query("entity.minecraft.pig", "3.0f"));

    // 存进命令实体的键、多出来的键
    g.ok("summon interaction ~ ~ ~");
    g.run("execute store result entity @e[type=interaction,limit=1] width float 0.25 run scoreboard players get #n obj");
    assert_eq!(only_thing(&g).size(), (1.5, 1.0));
    g.run("execute store result entity @e[type=interaction,limit=1] data.n int 2 run scoreboard players get #n obj");
    assert_eq!(query(&mut g, "@e[type=interaction,limit=1]", "data.n"), entity_query("entity.minecraft.interaction", "12"));
    // success：命令失败存 0
    g.run("execute store success entity @e[type=interaction,limit=1] data.n int 1 run scoreboard players get #nobody obj");
    assert_eq!(g.ok("data get entity @e[type=interaction,limit=1] data.n"), 0);
}

/// 能力 commands-entities / 实体的 NBT / 读（`execute if|unless data entity`）
#[test]
fn execute_if_data_entity() {
    let mut g = CommandGame::new();
    g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    // 返回匹配到的个数（`checkMatchingData`）
    assert_eq!(g.ok("execute if data entity @s Pos[]"), 3);
    assert_eq!(g.ok("execute if data entity @e[type=pig,limit=1] Health"), 1);
    assert_eq!(g.fail("execute if data entity @e[type=pig,limit=1] NoAI"), IF_FAIL);
    g.ok("data merge entity @e[type=pig,limit=1] {NoAI:1b}");
    assert_eq!(g.ok("execute if data entity @e[type=pig,limit=1] NoAI"), 1);
    assert_eq!(g.ok("execute if data entity @e[type=pig,limit=1] {NoAI:1b}"), 1);
    assert_eq!(g.fail("execute if data entity @e[type=pig,limit=1] {NoAI:0b}"), IF_FAIL);
    // 用在中间：条件成立才跑后面的
    g.run("execute unless data entity @e[type=pig,limit=1] NoAI run say no");
    g.run("execute if data entity @e[type=pig,limit=1] NoAI run say yes");
    assert_eq!(chat(&g).len(), 1, "{:?}", chat(&g));
    assert!(chat(&g)[0].contains("yes"), "{:?}", chat(&g));
}

/// 能力 commands-entities / 实体的 NBT / 展示实体的键
#[test]
fn display_entity_keys() {
    let mut g = CommandGame::new();
    let line = r#"summon block_display ~ ~ ~ {block_state:"stone",transformation:{translation:[0f,1f,0f],left_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],right_rotation:[0f,0f,0f,1f]}}"#;
    assert_eq!(g.ok(line), 1);
    let sel = "@e[type=block_display,limit=1]";
    let name = "entity.minecraft.block_display";
    assert_eq!(g.ok(&format!("data get entity {sel} transformation.scale[0]")), 2);
    assert_eq!(query(&mut g, sel, "transformation.scale"), entity_query(name, "[2.0f, 2.0f, 2.0f]"));
    assert_eq!(query(&mut g, sel, "transformation.translation"), entity_query(name, "[0.0f, 1.0f, 0.0f]"));
    assert_eq!(query(&mut g, sel, "block_state"), entity_query(name, "\"minecraft:stone\""));
    assert_eq!(query(&mut g, sel, "billboard"), entity_query(name, "\"fixed\""));
    assert_eq!(only_thing(&g).block(), Some(modtest::block("stone")));
    // `Display.addAdditionalSaveData` 的别的键和默认值
    for (path, value) in [
        ("interpolation_duration", "0"),
        ("teleport_duration", "0"),
        ("view_range", "1.0f"),
        ("shadow_radius", "0.0f"),
        ("shadow_strength", "1.0f"),
        ("width", "0.0f"),
        ("height", "0.0f"),
        ("glow_color_override", "-1"),
    ] {
        assert_eq!(query(&mut g, sel, path), entity_query(name, value), "{path}");
    }
    assert_eq!(g.fail(&format!("data get entity {sel} brightness")), "arguments.nbtpath.nothing_found");

    // 改：值不合适的回到默认值（`read(…).orElse(FIXED)`），合适的写进去
    assert_eq!(g.ok(&format!("data merge entity {sel} {{billboard:\"center\"}}")), 1);
    assert_eq!(query(&mut g, sel, "billboard"), entity_query(name, "\"center\""));
    assert_eq!(g.ok(&format!("data merge entity {sel} {{billboard:\"nosuch\"}}")), 1);
    assert_eq!(query(&mut g, sel, "billboard"), entity_query(name, "\"fixed\""));
    // teleport_duration 夹在 0..=59
    g.ok(&format!("data merge entity {sel} {{teleport_duration:99}}"));
    assert_eq!(g.ok(&format!("data get entity {sel} teleport_duration")), 59);
    g.ok("kill @e[type=block_display]");

    // 没写 block_state 是空气，变换是单位变换（`Transformation.IDENTITY`）
    g.ok("summon block_display ~ ~ ~");
    assert_eq!(query(&mut g, sel, "block_state"), entity_query(name, "\"minecraft:air\""));
    assert_eq!(
        query(&mut g, sel, "transformation"),
        entity_query(name, "{left_rotation: [0.0f, 0.0f, 0.0f, 1.0f], right_rotation: [0.0f, 0.0f, 0.0f, 1.0f], scale: [1.0f, 1.0f, 1.0f], translation: [0.0f, 0.0f, 0.0f]}")
    );
}

/// 能力 commands-entities / 实体的 NBT / 方块状态的写法（`BlockState.CODEC`）
#[test]
fn block_state_forms() {
    let mut g = CommandGame::new();
    let sel = "@e[type=block_display,limit=1]";
    let name = "entity.minecraft.block_display";
    g.ok(r#"summon block_display ~ ~ ~ {block_state:{id:"oak_log",properties:{axis:"x"}}}"#);
    let r = world::blocks::reg();
    assert_eq!(only_thing(&g).block(), Some(r.with(modtest::block("oak_log"), "axis", "x")));
    assert_eq!(query(&mut g, sel, "block_state.id"), entity_query(name, "\"minecraft:oak_log\""));
    assert_eq!(query(&mut g, sel, "block_state.properties.axis"), entity_query(name, "\"x\""));
    // 默认状态只写名字
    g.ok(&format!("data modify entity {sel} block_state.properties.axis set value \"y\""));
    assert_eq!(query(&mut g, sel, "block_state"), entity_query(name, "\"minecraft:oak_log\""));
    g.ok("kill @e[type=block_display]");
    // 1.21 以前的写法：26.3 不认
    g.ok(r#"summon block_display ~ ~ ~ {block_state:{Name:"minecraft:stone"}}"#);
    assert_eq!(query(&mut g, sel, "block_state"), entity_query(name, "\"minecraft:air\""));
}

/// 能力 commands-entities / 实体的 NBT / 展示实体的键（`text_display`、`item_display`、`interaction` 自己的键和默认值）
#[test]
fn other_command_entity_keys() {
    let mut g = CommandGame::new();
    // text_display：`Display.TextDisplay`
    g.ok("summon text_display ~ ~ ~");
    let (sel, name) = ("@e[type=text_display,limit=1]", "entity.minecraft.text_display");
    for (path, value) in [
        ("line_width", "200"),
        ("background", "1073741824"),
        ("text_opacity", "-1b"),
        ("shadow", "0b"),
        ("see_through", "0b"),
        ("default_background", "0b"),
        ("alignment", "\"center\""),
        ("billboard", "\"fixed\""),
    ] {
        assert_eq!(query(&mut g, sel, path), entity_query(name, value), "{path}");
    }
    assert_eq!(g.ok(&format!("data merge entity {sel} {{text:\"hi\",alignment:\"left\",line_width:50,shadow:1b}}")), 1);
    assert_eq!(query(&mut g, sel, "text"), entity_query(name, "\"hi\""));
    assert_eq!(query(&mut g, sel, "alignment"), entity_query(name, "\"left\""));
    assert_eq!(query(&mut g, sel, "shadow"), entity_query(name, "1b"));
    assert_eq!(g.ok(&format!("data get entity {sel} line_width")), 50);
    assert_eq!(only_thing(&g).text().0, "hi");
    g.ok("kill @e[type=text_display]");

    // item_display：`Display.ItemDisplay`
    g.ok("summon item_display ~ ~ ~");
    let (sel, name) = ("@e[type=item_display,limit=1]", "entity.minecraft.item_display");
    assert_eq!(query(&mut g, sel, "item_display"), entity_query(name, "\"none\""));
    assert_eq!(g.fail(&format!("data get entity {sel} item")), "arguments.nbtpath.nothing_found");
    assert_eq!(only_thing(&g).item(), None);
    assert_eq!(g.ok(&format!("data merge entity {sel} {{item:{{id:\"minecraft:stone\",count:2}},item_display:\"head\"}}")), 1);
    assert_eq!(query(&mut g, sel, "item.id"), entity_query(name, "\"minecraft:stone\""));
    assert_eq!(g.ok(&format!("data get entity {sel} item.count")), 2);
    assert_eq!(query(&mut g, sel, "item_display"), entity_query(name, "\"head\""));
    assert_eq!(only_thing(&g).item(), Some(stack("stone", 2)));
    g.ok("kill @e[type=item_display]");

    // interaction：宽、高默认 1，没人点过就没有 attack、interaction
    g.ok("summon interaction ~ ~ ~");
    let (sel, name) = ("@e[type=interaction,limit=1]", "entity.minecraft.interaction");
    for (path, value) in [("width", "1.0f"), ("height", "1.0f"), ("response", "0b")] {
        assert_eq!(query(&mut g, sel, path), entity_query(name, value), "{path}");
    }
    for path in ["attack", "interaction"] {
        assert_eq!(g.fail(&format!("data get entity {sel} {path}")), "arguments.nbtpath.nothing_found", "{path}");
    }
    assert_eq!(g.ok(&format!("data merge entity {sel} {{width:2f,height:3f,response:1b}}")), 1);
    assert_eq!(only_thing(&g).size(), (2.0, 3.0));
    assert_eq!(query(&mut g, sel, "response"), entity_query(name, "1b"));
    g.ok("kill @e[type=interaction]");

    // marker 没有自己的键
    g.ok("summon marker ~ ~ ~");
    for path in ["billboard", "transformation", "width"] {
        assert_eq!(g.fail(&format!("data get entity @e[type=marker,limit=1] {path}")), "arguments.nbtpath.nothing_found", "{path}");
    }
}

// ---------------- 方块的 NBT ----------------

/// 能力 commands-entities / 方块的 NBT / 放下带东西的箱子
#[test]
fn setblock_chest_with_items() {
    let mut g = CommandGame::new();
    assert_eq!(missing(&g, CHEST_WITH_STONE), Vec::<String>::new());
    assert_eq!(g.ok(CHEST_WITH_STONE), 1);
    assert!(g.is(2, 70, 2, "chest"));
    let s = slots(&g, CHEST);
    assert_eq!(s.len(), 27);
    assert_eq!(s[3], Some(stack("stone", 2)));
    assert_eq!(s.iter().flatten().count(), 1, "别的格子该是空的：{s:?}");

    assert_eq!(g.ok("data get block 2 70 2 Items[0].count"), 2);
    assert_eq!(g.ok("data get block 2 70 2 x"), 2);
    assert_eq!(g.ok("data get block 2 70 2 y"), 70);
    assert_eq!(g.ok("data get block 2 70 2 z"), 2);
    assert_eq!(g.ok("data get block 2 70 2 Items[0].Slot"), 3);
    assert_eq!(g.feedback("data get block 2 70 2 id"), block_query(CHEST, "\"minecraft:chest\""));
    assert_eq!(g.feedback("data get block 2 70 2 Items"), block_query(CHEST, "[{Slot: 3b, count: 2, id: \"minecraft:stone\"}]"));
    assert_eq!(g.feedback("data get block 2 70 2 x 3"), ["commands.data.block.get(x, 2, 70, 2, 3.00, 6)"]);

    // 一模一样再放一次：没有改变
    assert_eq!(g.fail(CHEST_WITH_STONE), "commands.setblock.failed");
    // 方块一样、里面的东西不一样：算改了
    assert_eq!(g.ok(r#"setblock 2 70 2 chest{Items:[{Slot:0b,id:"minecraft:dirt",count:1}]}"#), 1);
    let s = slots(&g, CHEST);
    assert_eq!((s[0].clone(), s[3].clone()), (Some(stack("dirt", 1)), None));

    // fill 也带 NBT
    assert_eq!(g.ok(r#"fill 6 70 2 6 71 2 barrel{Items:[{Slot:1b,id:"minecraft:stone",count:4}]}"#), 2);
    for y in [70, 71] {
        assert_eq!(slots(&g, [6, y, 2])[1], Some(stack("stone", 4)), "y={y}");
    }
}

/// 能力 commands-entities / 方块的 NBT / 改方块
#[test]
fn modify_block_nbt() {
    let mut g = CommandGame::new();
    g.ok(CHEST_WITH_STONE);
    assert_eq!(g.feedback("data modify block 2 70 2 Items[0].count set value 5"), ["commands.data.block.modified(2, 70, 2)"]);
    assert_eq!(slots(&g, CHEST)[3], Some(stack("stone", 5)));
    let e = error(&mut g, "data modify block 2 70 2 Items[0].count set value 5");
    assert_eq!(key_args(&e), (UNCHANGED, vec![]));

    // merge：Items 整个换掉（列表不逐项合并）
    assert_eq!(g.ok(r#"data merge block 2 70 2 {Items:[{Slot:0b,id:"minecraft:dirt",count:1},{Slot:26b,id:"minecraft:stone",count:9}]}"#), 1);
    let s = slots(&g, CHEST);
    assert_eq!((s[0].clone(), s[3].clone(), s[26].clone()), (Some(stack("dirt", 1)), None, Some(stack("stone", 9))));
    // append
    assert_eq!(g.ok(r#"data modify block 2 70 2 Items append value {Slot:5b,id:"minecraft:stone",count:1}"#), 1);
    assert_eq!(slots(&g, CHEST)[5], Some(stack("stone", 1)));
    // store
    g.ok("scoreboard objectives add obj dummy");
    g.ok("scoreboard players set #n obj 6");
    g.run("execute store result block 2 70 2 Items[{Slot:5b}].count int 2 run scoreboard players get #n obj");
    assert_eq!(slots(&g, CHEST)[5], Some(stack("stone", 12)));

    // remove
    g.ok(CHEST_WITH_STONE);
    assert_eq!(g.ok("data remove block 2 70 2 Items[0]"), 1);
    assert!(slots(&g, CHEST).iter().all(Option::is_none), "{:?}", slots(&g, CHEST));
    let e = error(&mut g, "data remove block 2 70 2 Items[0]");
    assert_eq!(key_args(&e), (UNCHANGED, vec![]));
    assert!(g.is(2, 70, 2, "chest"));
}

/// 能力 commands-entities / 方块的 NBT / 不是方块实体
#[test]
fn block_without_block_entity() {
    let mut g = CommandGame::new();
    assert!(g.is(0, 63, 0, "stone"), "前提：脚下是石头");
    for line in [
        "data get block 0 63 0",
        "data get block 0 63 0 x",
        "data merge block 0 63 0 {a:1}",
        "data modify block 0 63 0 a set value 1",
        "data remove block 0 63 0 a",
        "data get block 0 70 0",
        "execute if data block 0 63 0 x",
        "data modify storage x:y a set from block 0 63 0 x",
    ] {
        let e = error(&mut g, line);
        assert_eq!(key_args(&e), (NO_BLOCK_ENTITY, vec![]), "{line}");
    }
    assert!(g.is(0, 63, 0, "stone"));
    assert_eq!(g.storage("x:y"), None);
    // setblock 带的 NBT 放在不是方块实体的方块上：照放，NBT 没处放
    assert_eq!(g.ok("setblock 0 70 0 stone{a:1}"), 1);
    assert_eq!(g.fail("data get block 0 70 0"), NO_BLOCK_ENTITY);
}

/// 能力 commands-entities / 方块的 NBT / 方块条件里的 NBT
#[test]
fn block_predicate_with_nbt() {
    let mut g = CommandGame::new();
    g.ok(CHEST_WITH_STONE);
    let with = |id: &str| format!(r#"execute if block 2 70 2 chest{{Items:[{{id:"minecraft:{id}"}}]}}"#);
    assert_eq!(missing(&g, &with("stone")), Vec::<String>::new());
    assert_eq!(g.ok(&with("stone")), 1);
    assert_eq!(g.fail(&with("dirt")), IF_FAIL);
    // 个数、格子也比
    assert_eq!(g.ok(r#"execute if block 2 70 2 chest{Items:[{Slot:3b,count:2}]}"#), 1);
    assert_eq!(g.fail(r#"execute if block 2 70 2 chest{Items:[{Slot:4b}]}"#), IF_FAIL);
    // 空列表：要箱子也是空的（`compareNbt` 的列表规则）
    assert_eq!(g.fail("execute if block 2 70 2 chest{Items:[]}"), IF_FAIL);
    // 方块不对，NBT 对也不行
    assert_eq!(g.fail(r#"execute if block 2 70 2 barrel{Items:[{id:"minecraft:stone"}]}"#), IF_FAIL);
    // unless、if data block
    assert_eq!(g.ok(r#"execute unless block 2 70 2 chest{Items:[{id:"minecraft:dirt"}]}"#), 1);
    assert_eq!(g.ok(r#"execute if data block 2 70 2 Items[{id:"minecraft:stone"}]"#), 1);
    assert_eq!(g.fail(r#"execute if data block 2 70 2 Items[{id:"minecraft:dirt"}]"#), IF_FAIL);
}

/// 能力 commands-entities / 方块的 NBT / 方块条件里的 NBT（`fill … replace` 的方块条件）
#[test]
fn fill_replace_filter_with_nbt() {
    let mut g = CommandGame::new();
    g.ok(CHEST_WITH_STONE);
    g.ok("setblock 4 70 2 chest");
    assert_eq!(g.ok(r#"fill 2 70 2 4 70 2 dirt replace chest{Items:[{id:"minecraft:stone"}]}"#), 1);
    assert!(g.is(2, 70, 2, "dirt"), "有石头的箱子该换掉");
    assert!(g.is(3, 70, 2, "air"));
    assert!(g.is(4, 70, 2, "chest"), "空箱子不该换掉");
}

/// 能力 commands-entities / 方块的 NBT / 告示牌
#[test]
fn sign_text() {
    let mut g = CommandGame::new();
    // 告示牌要立在东西上
    g.ok("setblock 2 69 2 stone");
    assert_eq!(g.ok(r#"setblock 2 70 2 oak_sign{front_text:{messages:["a","b","",""]}}"#), 1);
    assert!(g.is(2, 70, 2, "oak_sign"));
    let sign = |g: &CommandGame| g.host.game.lv.entities.get(&IVec3::new(2, 70, 2)).and_then(|e| e.sign.clone()).expect("告示牌没有字");
    let s = sign(&g);
    assert_eq!(s.text[0], ["a", "b", "", ""].map(String::from));
    assert_eq!(s.text[1], ["", "", "", ""].map(String::from));

    assert_eq!(g.feedback("data get block 2 70 2 front_text.messages[1]"), block_query(CHEST, "\"b\""));
    assert_eq!(g.ok("data get block 2 70 2 front_text.messages"), 4);
    assert_eq!(g.feedback("data get block 2 70 2 id"), block_query(CHEST, "\"minecraft:sign\""));
    // `SignText` 的别的键和默认值
    assert_eq!(g.feedback("data get block 2 70 2 front_text.color"), block_query(CHEST, "\"black\""));
    assert_eq!(g.feedback("data get block 2 70 2 front_text.has_glowing_text"), block_query(CHEST, "0b"));
    assert_eq!(g.feedback("data get block 2 70 2 is_waxed"), block_query(CHEST, "0b"));
    assert_eq!(g.ok("data get block 2 70 2 back_text.messages"), 4);

    // 改一行
    assert_eq!(g.ok(r#"data modify block 2 70 2 front_text.messages[2] set value "c""#), 1);
    assert_eq!(sign(&g).text[0], ["a", "b", "c", ""].map(String::from));
    assert_eq!(g.ok(r#"data merge block 2 70 2 {is_waxed:1b,back_text:{messages:["x","","",""],color:"red"}}"#), 1);
    let s = sign(&g);
    assert!(s.waxed);
    assert_eq!(s.text[1][0], "x");
    assert_eq!(g.feedback("data get block 2 70 2 back_text.color"), block_query(CHEST, "\"red\""));
    assert_eq!(s.text[0], ["a", "b", "c", ""].map(String::from), "正面不该动");
    // 条件
    assert_eq!(g.ok(r#"execute if block 2 70 2 oak_sign{front_text:{messages:["a","b","c",""]}}"#), 1);
    assert_eq!(g.fail(r#"execute if block 2 70 2 oak_sign{is_waxed:0b}"#), IF_FAIL);
}

/// 能力 commands-entities / 方块的 NBT / 改方块（熔炉、漏斗认得的键：`AbstractFurnaceBlockEntity`、`HopperBlockEntity`）
#[test]
fn furnace_and_hopper_keys() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok("setblock 2 70 2 furnace{lit_time_remaining:100s,lit_total_time:200s,cooking_time_spent:5s,cooking_total_time:200s}"), 1);
    assert_eq!(g.host.game.lv.entities[&IVec3::new(2, 70, 2)].data, [100, 200, 5, 200]);
    assert_eq!(g.feedback("data get block 2 70 2 id"), block_query(CHEST, "\"minecraft:furnace\""));
    assert_eq!(g.ok("data get block 2 70 2 lit_total_time"), 200);
    assert_eq!(g.ok("data modify block 2 70 2 cooking_time_spent set value 7s"), 1);
    assert_eq!(g.host.game.lv.entities[&IVec3::new(2, 70, 2)].data[2], 7);

    assert_eq!(g.ok("setblock 4 70 2 hopper{TransferCooldown:6}"), 1);
    assert_eq!(g.ok("data get block 4 70 2 TransferCooldown"), 6);
    assert_eq!(g.host.game.lv.entities[&IVec3::new(4, 70, 2)].data[0], 6);
    assert_eq!(g.feedback("data get block 4 70 2 id"), ["commands.data.block.query(4, 70, 2, \"minecraft:hopper\")"]);
}

/// 能力 commands-entities / 方块的 NBT / 架子的 `align_items_to_bottom`（`ShelfBlockEntity`）：不写是 0b，改别的键时留着
#[test]
fn shelf_alignment_key() {
    let mut g = CommandGame::new();
    let at = IVec3::new(2, 70, 2);
    assert_eq!(g.ok("setblock 2 70 2 oak_shelf{align_items_to_bottom:1b}"), 1);
    assert_eq!(g.host.game.lv.entities[&at].data, [1, 0, 0, 0]);
    assert_eq!(g.feedback("data get block 2 70 2 align_items_to_bottom"), block_query(CHEST, "1b"));
    assert_eq!(g.ok(r#"data merge block 2 70 2 {Items:[{Slot:1b,id:"minecraft:stone",count:1}]}"#), 1);
    assert_eq!(g.host.game.lv.entities[&at].data[0], 1);
    assert_eq!(g.ok("data remove block 2 70 2 align_items_to_bottom"), 1);
    assert_eq!(g.host.game.lv.entities[&at].data[0], 0);
    assert_eq!(g.feedback("data get block 2 70 2 align_items_to_bottom"), block_query(CHEST, "0b"));
}

/// 能力 commands-entities / 方块的 NBT / 真假照 `ValueInput.getBooleanOr` 看最低的字节，`Codec.BOOL` 的键不等于 0 就是真
#[test]
fn booleans_read_the_low_byte() {
    let mut g = CommandGame::new();
    for (value, on) in [("256", "0b"), ("0.5d", "0b"), ("2", "1b"), ("257", "1b"), ("-1", "1b"), ("3000000000d", "1b")] {
        for (block, key) in [("oak_shelf", "align_items_to_bottom"), ("oak_sign", "is_waxed")] {
            g.ok(&format!("setblock 2 70 2 {block}{{{key}:{value}}}"));
            assert_eq!(g.feedback(&format!("data get block 2 70 2 {key}")), block_query(CHEST, on), "{key}:{value}");
            g.ok("setblock 2 70 2 air");
        }
        g.ok(&format!("summon sheep ~ ~ ~ {{Sheared:{value}}}"));
        assert_eq!(query(&mut g, "@e[type=sheep,limit=1]", "Sheared"), entity_query("entity.minecraft.sheep", on), "Sheared:{value}");
        g.ok("kill @e[type=sheep]");
        g.ok(&format!(r#"summon text_display ~ ~ ~ {{CustomName:"T",see_through:{value}}}"#));
        assert_eq!(query(&mut g, "@e[type=text_display,limit=1]", "see_through"), entity_query("T", on), "see_through:{value}");
        g.ok("kill @e[type=text_display]");
    }
    g.ok(r#"setblock 2 70 2 oak_sign{front_text:{messages:["a","","",""],has_glowing_text:256}}"#);
    assert_eq!(g.feedback("data get block 2 70 2 front_text.has_glowing_text"), block_query(CHEST, "1b"));
}

/// 数据包有表 `t:a`（掉 3 个石头），(2, 70, 2) 放着记了这张表、还没打开的箱子。
fn loot_chest() -> CommandGame {
    let mut g = CommandGame::new();
    g.write(
        "data/t/loot_table/a.json",
        r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stone","modifier":{"type":"minecraft:set_count","count":3}}]}]}"#,
    );
    g.reload();
    assert_eq!(g.ok(r#"setblock 2 70 2 chest{LootTable:"t:a",LootTableSeed:5L}"#), 1);
    g
}

/// 这些格子里一共几个石头；有别的东西就失败。
fn stones(slots: &[sim::item::Slot]) -> u32 {
    assert!(slots.iter().flatten().all(|s| s.name() == "stone"), "不全是石头：{slots:?}");
    slots.iter().flatten().map(|s| s.count as u32).sum()
}

/// 能力 commands-entities / 方块的 NBT / 箱子的战利品表
#[test]
fn chest_loot_table() {
    let mut g = loot_chest();
    // `data get` 不装
    assert_eq!(g.feedback("data get block 2 70 2 LootTable"), block_query(CHEST, "\"t:a\""));
    assert_eq!(g.feedback("data get block 2 70 2 LootTableSeed"), block_query(CHEST, "5L"));
    assert_eq!(stones(&slots(&g, CHEST)), 0, "还没打开就装了");
    assert_eq!(g.feedback("data get block 2 70 2 LootTable"), block_query(CHEST, "\"t:a\""), "读一次就没了");

    let at = IVec3::from_array(CHEST);
    g.commands.unpack_loot(&mut g.host, at);
    assert_eq!(stones(&slots(&g, CHEST)), 3);
    for key in ["LootTable", "LootTableSeed"] {
        assert_eq!(g.fail(&format!("data get block 2 70 2 {key}")), "arguments.nbtpath.nothing_found", "{key}");
    }
    // 只装一次
    g.commands.unpack_loot(&mut g.host, at);
    assert_eq!(stones(&slots(&g, CHEST)), 3);
}

/// 能力 commands-entities / 方块的 NBT / 箱子的战利品表（表不存在：不装东西，键照样去掉，`unpackLootTable` 先清再掷）
#[test]
fn chest_with_unknown_loot_table() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok(r#"setblock 2 70 2 chest{LootTable:"t:nosuch"}"#), 1);
    assert_eq!(g.feedback("data get block 2 70 2 LootTable"), block_query(CHEST, "\"t:nosuch\""));
    g.commands.unpack_loot(&mut g.host, IVec3::from_array(CHEST));
    assert_eq!(stones(&slots(&g, CHEST)), 0);
    assert_eq!(g.fail("data get block 2 70 2 LootTable"), "arguments.nbtpath.nothing_found");
}

/// 能力 commands-entities / 方块的 NBT / 箱子的战利品表（`item`、`loot`、`execute if items` 碰到时先装）
#[test]
fn commands_unpack_chest_loot() {
    let mut g = loot_chest();
    assert_eq!(g.ok("execute if items block 2 70 2 container.* stone"), 3);
    assert_eq!(g.fail("data get block 2 70 2 LootTable"), "arguments.nbtpath.nothing_found");

    let mut g = loot_chest();
    assert_eq!(g.ok("loot insert 2 70 2 loot t:a"), 1);
    assert_eq!(stones(&slots(&g, CHEST)), 6, "箱子自己的 3 个，加上塞进去的 3 个");
    assert_eq!(g.fail("data get block 2 70 2 LootTable"), "arguments.nbtpath.nothing_found");

    let mut g = loot_chest();
    assert_eq!(g.ok("item override block 2 70 2 container.* with stone"), 27);
    assert_eq!(stones(&slots(&g, CHEST)), 1);
    assert_eq!(g.fail("data get block 2 70 2 LootTable"), "arguments.nbtpath.nothing_found", "以后打开不会再装");
}

/// 能力 commands-entities / 方块的 NBT / 箱子的战利品表（没打开就破坏：里面的东西掉出来）
#[test]
fn breaking_unopened_loot_chest() {
    /// 挖掉箱子，让命令引擎走一刻，掉出来几个石头。
    fn broken(g: &mut CommandGame) -> u32 {
        g.events();
        assert!(g.host.game.dig(IVec3::from_array(CHEST)), "挖不掉");
        g.commands.tick(&mut g.host);
        g.host.game.drops().iter().filter(|s| s.name() == "stone").map(|s| s.count as u32).sum()
    }
    let mut g = loot_chest();
    assert_eq!(broken(&mut g), 3);
    assert!(g.is(2, 70, 2, "air"));

    // 对照：打开过的也是这 3 个，不会再掷一次
    let mut g = loot_chest();
    g.commands.unpack_loot(&mut g.host, IVec3::from_array(CHEST));
    assert_eq!(broken(&mut g), 3);
}

/// 能力 commands-entities / 方块的 NBT / 换掉带东西的方块（`Block.UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS`；`destroy` 是 `Level.destroyBlock`）
#[test]
fn setblock_over_chest_drops_nothing() {
    /// 执行一行，让命令引擎走一刻，掉出来几个石头。
    fn dropped(g: &mut CommandGame, line: &str) -> u32 {
        g.events();
        g.ok(line);
        g.commands.tick(&mut g.host);
        g.host.game.drops().iter().filter(|s| s.name() == "stone").map(|s| s.count as u32).sum()
    }
    for fresh in [loot_chest, || {
        let mut g = loot_chest();
        g.commands.unpack_loot(&mut g.host, IVec3::from_array(CHEST));
        g
    }] {
        assert_eq!(dropped(&mut fresh(), "setblock 2 70 2 dirt"), 0);
        assert_eq!(dropped(&mut fresh(), "fill 2 70 2 2 70 2 air"), 0);
        assert_eq!(dropped(&mut fresh(), "setblock 2 70 2 dirt destroy"), 3);
        assert_eq!(dropped(&mut fresh(), "fill 2 70 2 2 70 2 air destroy"), 3);
    }
    // 同一种方块换个状态，里面的东西还在
    let mut g = loot_chest();
    g.commands.unpack_loot(&mut g.host, IVec3::from_array(CHEST));
    g.ok("setblock 2 70 2 chest[facing=east]");
    assert_eq!(stones(&slots(&g, CHEST)), 3);
}

/// 能力 commands-entities / 方块的 NBT / 箱子的战利品表（漏斗从下面吸之前先装好）
#[test]
fn hopper_unpacks_loot_chest() {
    let mut g = loot_chest();
    const HOPPER: [i32; 3] = [2, 69, 2];
    assert_eq!(g.ok("setblock 2 69 2 hopper"), 1);
    assert_eq!(stones(&slots(&g, HOPPER)), 0);
    // 一次一个，每次隔 8 刻
    g.tick(60);
    assert_eq!(stones(&slots(&g, HOPPER)), 3);
    assert_eq!(stones(&slots(&g, CHEST)), 0);
    assert_eq!(g.fail("data get block 2 70 2 LootTable"), "arguments.nbtpath.nothing_found");
}

// ---------------- execute on ----------------

/// 能力 commands-entities / execute on / 主人
#[test]
fn on_owner() {
    let mut g = CommandGame::new();
    let wolf = g.mob(Kind::Wolf, DVec3::new(5.5, 64.0, 5.5));
    // 还没驯服：没有主人，后面的不跑
    let o = g.run("execute as @e[type=wolf] on owner run tag @s add o");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert!(o.results.is_empty(), "{:?}", o.results);
    assert!(!has_tag(&g, ME, "o"));
    assert_eq!(g.fail("data get entity @e[type=wolf,limit=1] Owner"), "arguments.nbtpath.nothing_found");

    g.host.game.mobs.list.iter_mut().find(|m| m.id == wolf).unwrap().set(flag::TAME, true);
    assert_eq!(g.ok("execute as @e[type=wolf] on owner run tag @s add o"), 1);
    assert!(has_tag(&g, ME, "o"));
    assert!(!has_tag(&g, EntityId::Mob(wolf), "o"), "标签加到了狼身上");
    // `TamableAnimal` 的 Owner 是主人的 UUID
    assert_eq!(query(&mut g, "@e[type=wolf,limit=1]", "Owner"), entity_query("entity.minecraft.wolf", &ints(PLAYER_UUID_INTS)));

    // 位置不变：执行者换成了玩家，`at @s` 定下的位置还是狼的
    assert_eq!(g.ok("execute as @e[type=wolf] at @s on owner run setblock ~ ~3 ~ stone"), 1);
    assert!(g.is(5, 67, 5, "stone"));
    assert!(g.is(0, 67, 0, "air"));

    // 不是能认主人的生物
    g.mob(Kind::Pig, DVec3::new(-3.5, 64.0, 0.5));
    let o = g.run("execute as @e[type=pig] on owner run tag @s add p");
    assert!(o.error.is_none() && o.results.is_empty(), "{o:?}");
    assert!(!has_tag(&g, ME, "p"));
}

/// 能力 commands-entities / execute on / 骑着
#[test]
fn on_vehicle_passengers_controller() {
    let mut g = CommandGame::new();
    let pig = g.mob(Kind::Pig, DVec3::new(0.5, 64.0, 0.5));
    let other = g.mob(Kind::Pig, DVec3::new(6.5, 64.0, 0.5));
    // `Pig.getControllingPassenger`：背着鞍，骑它的玩家手里拿着胡萝卜钓竿
    g.host.game.mobs.list.iter_mut().find(|m| m.id == pig).unwrap().set(flag::SADDLE, true);
    g.host.riding = Some(pig);
    g.host.items[0] = Some(stack("carrot_on_a_stick", 1));
    g.host.game.held = g.host.items[0].clone();

    assert_eq!(g.ok("execute on vehicle run tag @s add v"), 1);
    assert!(has_tag(&g, EntityId::Mob(pig), "v"));
    assert!(!has_tag(&g, EntityId::Mob(other), "v") && !has_tag(&g, ME, "v"));

    assert_eq!(g.ok("execute as @e[type=pig] on passengers run tag @s add p"), 1);
    assert!(has_tag(&g, ME, "p"));
    assert_eq!(g.ok("execute as @e[type=pig] on controller run tag @s add c"), 1);
    assert!(has_tag(&g, ME, "c"));
    for pig in [pig, other] {
        assert!(!has_tag(&g, EntityId::Mob(pig), "p") && !has_tag(&g, EntityId::Mob(pig), "c"));
    }

    // 手里没有胡萝卜钓竿：骑着，但不是它的控制者
    g.host.items[0] = None;
    g.host.game.held = None;
    let o = g.run("execute as @e[type=pig] on controller run tag @s add c2");
    assert!(o.error.is_none() && o.results.is_empty(), "{o:?}");
    assert!(!has_tag(&g, ME, "c2"));
    assert_eq!(g.ok("execute as @e[type=pig] on passengers run tag @s add p2"), 1);

    // 下来以后都没有了
    g.host.riding = None;
    for line in ["execute on vehicle run tag @s add x", "execute as @e[type=pig] on passengers run tag @s add x"] {
        let o = g.run(line);
        assert!(o.error.is_none() && o.results.is_empty(), "{line}：{o:?}");
    }
    assert!(g.commands.tags(ME).is_some_and(|t| !t.contains("x")));
}

/// 能力 commands-entities / execute on / 没有这个关系
#[test]
fn on_without_relation() {
    let mut g = CommandGame::new();
    g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    // 对照：不带 on 时 say 说得出话
    g.ok("execute as @e[type=pig] run say x");
    assert_eq!(chat(&g).len(), 1, "{:?}", chat(&g));

    for line in [
        "execute on vehicle run say x",
        "execute as @e[type=pig] on origin run say x",
        "execute as @e[type=pig] on vehicle run say x",
        "execute as @e[type=pig] on passengers run say x",
        "execute as @e[type=pig] on controller run say x",
        "execute as @e[type=pig] on owner run say x",
        "execute as @e[type=pig] on leasher run say x",
        "execute as @e[type=pig] on target run say x",
        "execute as @e[type=pig] on attacker run say x",
        "execute on owner run say x",
        "execute on passengers run say x",
    ] {
        assert_eq!(missing(&g, line), Vec::<String>::new(), "{line} 不该列为缺");
        let o = g.run(line);
        assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
        assert!(o.results.is_empty(), "{line} 还是执行了：{:?}", o.results);
        assert_eq!(chat(&g).len(), 1, "{line} 以后聊天栏多了话：{:?}", chat(&g));
    }
    // 没有这种关系的名字
    let e = g.commands.parse("execute on friend run say x", PermissionLevel::Gamemasters).err().expect("解析过了");
    assert_eq!(e.key(), Some("command.unknown.argument"));
}

/// 能力 commands-entities / execute on / 主人（另外两种关系：拴绳的另一头、在打谁）
#[test]
fn on_leasher_and_target() {
    let mut g = CommandGame::new();
    let cow = g.mob(Kind::Cow, DVec3::new(3.5, 64.0, 0.5));
    let wolf = g.mob(Kind::Wolf, DVec3::new(-3.5, 64.0, 0.5));
    g.host.game.mobs.list.iter_mut().find(|m| m.id == cow).unwrap().leash = Some(sim::mob::Tie::Player);
    assert_eq!(g.ok("execute as @e[type=cow] on leasher run tag @s add l"), 1);
    assert!(has_tag(&g, ME, "l"));

    g.host.game.mobs.list.iter_mut().find(|m| m.id == wolf).unwrap().target = cow;
    assert_eq!(g.ok("execute as @e[type=wolf] on target run tag @s add t"), 1);
    assert!(has_tag(&g, EntityId::Mob(cow), "t"));
    assert!(!has_tag(&g, ME, "t") && !has_tag(&g, EntityId::Mob(wolf), "t"));
    g.host.game.mobs.list.iter_mut().find(|m| m.id == wolf).unwrap().target = sim::mob::PLAYER;
    assert_eq!(g.ok("execute as @e[type=wolf] on target run tag @s add t2"), 1);
    assert!(has_tag(&g, ME, "t2"));
}

// ---------------- 原版的实体类型标签 ----------------

/// 能力 commands-entities / 原版的实体类型标签 / 用原版的标签
#[test]
fn vanilla_entity_type_tag() {
    let mut g = CommandGame::new();
    let line = "execute if entity @e[type=#minecraft:followable_friendly_mobs]";
    assert_eq!(missing(&g, line), Vec::<String>::new());
    assert_eq!(g.fail(line), IF_FAIL, "还没有生物时一个都选不到（玩家不在这个标签里）");
    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    let sheep = g.mob(Kind::Sheep, DVec3::new(6.5, 64.0, 0.5));
    g.ok("summon marker ~ ~ ~");
    g.drop_item("stone", 1, DVec3::new(2.5, 64.0, 0.5));
    assert_eq!(g.ok(line), 2);
    assert_eq!(g.ok("tag @e[type=#minecraft:followable_friendly_mobs] add f"), 2);
    assert!(has_tag(&g, EntityId::Mob(pig), "f") && has_tag(&g, EntityId::Mob(sheep), "f"));
    // 不写命名空间也是 minecraft
    assert_eq!(g.ok("execute if entity @e[type=#followable_friendly_mobs]"), 2);
    // 取反：玩家、marker、掉落物
    assert_eq!(g.ok("execute if entity @e[type=!#minecraft:followable_friendly_mobs]"), 3);
}

/// 能力 commands-entities / 原版的实体类型标签 / 没有成员的标签
#[test]
fn vanilla_tag_without_members() {
    let mut g = CommandGame::new();
    g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    let line = "execute if entity @e[type=#minecraft:skeletons]";
    assert_eq!(missing(&g, line), Vec::<String>::new(), "不该列为缺");
    let e = error(&mut g, line);
    assert_eq!(key_args(&e), (IF_FAIL, vec![]));
    assert_eq!(g.fail("kill @e[type=#minecraft:skeletons]"), NOT_FOUND);
    // 取反就是全部：玩家和猪
    assert_eq!(g.ok("execute if entity @e[type=!#minecraft:skeletons]"), 2);
}

/// 能力 commands-entities / 原版的实体类型标签 / 用原版的标签（数据包里同名的标签：合并；`replace` 为真时替换）
#[test]
fn datapack_tag_merges_with_vanilla() {
    let mut g = CommandGame::new();
    g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    g.mob(Kind::Sheep, DVec3::new(6.5, 64.0, 0.5));
    g.ok("summon marker ~ ~ ~");
    let line = "execute if entity @e[type=#minecraft:followable_friendly_mobs]";

    g.write("data/minecraft/tags/entity_type/followable_friendly_mobs.json", r#"{"values":["minecraft:marker"]}"#);
    g.write("data/minecraft/tags/entity_type/skeletons.json", r#"{"values":["minecraft:pig"]}"#);
    g.reload();
    assert_eq!(g.ok(line), 3, "合并：原版的猪、羊加上数据包的 marker");
    assert_eq!(g.ok("execute if entity @e[type=#minecraft:skeletons]"), 1);

    g.write("data/minecraft/tags/entity_type/followable_friendly_mobs.json", r#"{"replace":true,"values":["minecraft:marker"]}"#);
    g.reload();
    assert_eq!(g.ok(line), 1, "替换：只剩 marker");
}
