//! 场景测试：装上 vanilla-extra 就有村庄（openspec 变更 vanilla-extra-villages，specs/vanilla-extra-villages/spec.md）。
//!
//! - 生成器从装了 `vanilla_extra` 的登记处（`world::generator::installed`）建，预设 `minecraft:normal`、种子 12345。
//! - 村庄的每一片用哪个模板、放在哪、怎么转从起点来，模板的方块从官方 jar 来，和生成的列逐格比。
//! - 找不到官方 26.3 jar 就失败。「和原版的区块一样」在 `mods/vanilla_extra/tests/scenario/jar_villages.rs`，
//!   「老世界装上」在 `crates/world/tests/scenario/vanilla_structures_data.rs`。

use crate::vanilla_extra::setup;
use modapi::DVec3;
use modtest::commandhost::{CommandGame, text};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use world::generated::Generated;
use world::generator::{GeneratorContext, Registry, installed};
use world::height::uncell;
use world::terrain_gen::Terrain;
use world::{BiomeKey, reg};

type P = (i32, i32, i32);
type Chunk = (i32, i32);

pub static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

pub fn build(r: &Registry) -> Arc<Terrain> {
    build_with(r, &[])
}

/// 同 [`build`]，再装上这几个数据包。
pub fn build_with(r: &Registry, packs: &[PathBuf]) -> Arc<Terrain> {
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let generated = Generated::default();
    let ctx = GeneratorContext {
        seed: 12345,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(&JAR),
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &packs.iter().cloned().map(world::PackAt::Path).collect::<Vec<_>>(),
    };
    Arc::new(r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}")))
}

/// 装了 `vanilla_extra` 的世界，各个测试共用（`exploration_maps_jar.rs` 也用）。
pub static WITH: LazyLock<Arc<Terrain>> = LazyLock::new(|| {
    setup();
    build(&installed())
});

/// 核对启用的结构集，顺序不影响比较。
#[track_caller]
pub(crate) fn assert_five_structure_sets(terrain: &Terrain) {
    let mut sets = terrain.structure_sets();
    sets.sort();
    assert_eq!(sets, ["minecraft:abandoned_camp", "minecraft:ancient_cities", "minecraft:buried_treasures", "minecraft:shipwrecks", "minecraft:villages"]);
}

/// 五种村庄的结构标识。
pub(crate) fn is_village(id: &str) -> bool {
    matches!(id, "minecraft:village_desert" | "minecraft:village_plains" | "minecraft:village_savanna" | "minecraft:village_snowy" | "minecraft:village_taiga")
}

/// 只用来执行 `/place template` 的那一份：没放的方块记在生成器上，和 [`WITH`] 分开，不碍着数它的测试。
static PLACE: LazyLock<Arc<Terrain>> = LazyLock::new(|| {
    setup();
    build(&installed())
});

/// 八个线程分着算，结果的次序同 `list`。
pub fn spread<T: Sync, R: Send>(list: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let f = &f;
    std::thread::scope(|s| {
        let threads: Vec<_> = list.chunks(list.len().div_ceil(8).max(1)).map(|part| s.spawn(move || part.iter().map(f).collect::<Vec<R>>())).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

/// 村庄的一片模板：哪个模板、每一格的世界坐标（处理器改高度以前的）和模板里写的方块名。
struct Piece {
    template: String,
    cells: Vec<(P, String)>,
}

/// 一个生成好的村庄。
struct Village {
    kind: String,
    /// 第一片是村中心。
    pieces: Vec<Piece>,
    /// 结构动过的格子现在是什么方块。
    changed: HashMap<P, &'static str>,
    columns: HashMap<Chunk, Arc<world::Column>>,
}

impl Village {
    /// 起点在区块 `c` 的那个村庄：生成它碰到的全部列。
    fn at(c: Chunk) -> Village {
        let starts: Vec<_> = WITH.structure_starts(c.0, c.1).into_iter().filter(|s| is_village(&s.structure)).collect();
        assert_eq!(starts.len(), 1, "前提：区块 {c:?} 正好有一个村庄起点");
        let (s, data) = (&starts[0], WITH.structure_data().expect("装了就有结构数据"));
        let mut pieces = Vec::new();
        for piece in &s.pieces {
            // `legacy:<模板>`、`single:<模板>`、`feature:<地物>`、`empty`
            let element = piece.element.text();
            let Some((how, id)) = element.split_once(':') else { continue };
            if how != "legacy" && how != "single" {
                continue;
            }
            let template = data.template(id).unwrap_or_else(|| panic!("读不到模板 {id}"));
            let cells = template.palettes[0].iter().map(|b| {
                let p = b.pos.rotate(piece.rotation).add(piece.position);
                ((p.x, p.y, p.z), data.blocks().block_name(data.blocks().block_of(b.state)).to_string())
            });
            pieces.push(Piece { template: id.to_string(), cells: cells.collect() });
        }
        let b = s.bounding_box;
        let list: Vec<Chunk> = (b.min.z >> 4..=b.max.z >> 4).flat_map(|z| (b.min.x >> 4..=b.max.x >> 4).map(move |x| (x, z))).collect();
        let made = spread(&list, |&(cx, cz)| (WITH.column(cx, cz, 0).expect("原版地形不用等数据"), WITH.structures(cx, cz).unwrap_or_default().blocks));
        let (mut changed, mut columns) = (HashMap::new(), HashMap::new());
        for (&(cx, cz), (col, blocks)) in list.iter().zip(made) {
            for (k, id) in blocks {
                let (x, y, z) = uncell(k);
                changed.insert((cx * 16 + x as i32, y, cz * 16 + z as i32), reg().block_ident(id).as_str());
            }
            columns.insert((cx, cz), col);
        }
        Village { kind: s.structure.to_string(), pieces, changed, columns }
    }

    /// 生成的列里这一格是什么方块。
    fn block(&self, (x, y, z): P) -> &'static str {
        self.changed.get(&(x, y, z)).copied().unwrap_or_else(|| {
            let col = self.columns.get(&(x >> 4, z >> 4)).unwrap_or_else(|| panic!("没生成 ({x}, {z}) 所在的列"));
            reg().block_ident(col.get((x & 15) as usize, y, (z & 15) as usize)).as_str()
        })
    }

    /// 结构写的方块里有多少个是 `which`。
    fn count(&self, which: fn(&str) -> bool) -> usize {
        self.changed.values().filter(|b| which(b)).count()
    }

    /// 各片的模板里写着多少个 `which`。
    fn written(&self, which: fn(&str) -> bool) -> usize {
        self.pieces.iter().flat_map(|p| &p.cells).filter(|(_, b)| which(b)).count()
    }
}

fn is_door(b: &str) -> bool {
    b.ends_with("_door")
}

fn is_torch(b: &str) -> bool {
    matches!(b, "minecraft:torch" | "minecraft:wall_torch")
}

fn is_web(b: &str) -> bool {
    b == "minecraft:cobweb"
}

/// 起始片用的模板。
fn center_of(c: Chunk) -> String {
    WITH.structure_starts(c.0, c.1).into_iter().find(|s| is_village(&s.structure)).expect("前提：这里有村庄起点").pieces[0].element.text()
}

// vanilla-extra-villages / 装上就有村庄 / 装和不装
#[test]
fn with_and_without() {
    assert_five_structure_sets(&WITH);
    assert!(WITH.structure_data().is_some());

    let without = build(&Registry::builtin());
    assert!(without.structure_sets().is_empty(), "不装时不该启用：{:?}", without.structure_sets());
    assert!(without.structure_data().is_none(), "不装时不该读结构数据");
}

/// 在 `kind` 的群系里执行 `/locate structure`，返回找到的起点区块。抽到僵尸样子的（约 2%，另有一个场景）就换远一点的地方再找。
fn locate(kind: &str, biome: &str) -> Chunk {
    let mut g = CommandGame::new();
    g.host.terrain = Some(WITH.clone());
    let wanted = BiomeKey::of(biome);
    for far in [0, 3000, 6000] {
        let (_, at) = WITH.generator().locate_biome(&|b| b == wanted, [far, 64, 0]).unwrap_or_else(|| panic!("前提：({far}, 0) 附近有群系 {biome}"));
        g.host.game.player.pos = DVec3::new(at[0] as f64 + 0.5, at[1] as f64, at[2] as f64 + 0.5);
        let line = format!("locate structure minecraft:{kind}");
        let done = g.run(&line);
        assert!(done.error.is_none() && done.results.iter().any(|r| r.0), "{line} 没有成功：{done:?}");
        // commands.locate.structure.success(minecraft:village_plains, [x, ~, z], 距离)
        let said = text(done.feedback.first().expect("找到了要有一句话"));
        let place = said.strip_prefix(&format!("commands.locate.structure.success(minecraft:{kind}, [")).and_then(|s| s.split_once(']')).unwrap_or_else(|| panic!("看不懂的反馈：{said}")).0;
        let xyz: Vec<&str> = place.split(", ").collect();
        let number = |s: &str| s.parse::<i32>().unwrap_or_else(|_| panic!("看不懂的反馈：{said}"));
        let c = (number(xyz[0]) >> 4, number(xyz[2]) >> 4);
        if !center_of(c).contains("/zombie/") {
            return c;
        }
    }
    panic!("前提不成立：三处找到的 {kind} 都是僵尸村庄")
}

/// `minecraft:villager` 的一只：职业、衣服、年龄。
fn villager(m: &modapi::Mob) -> Option<(&'static str, u8, i32)> {
    m.data::<vanilla_extra::villager::Villager>().map(|d| (d.profession_name(), d.ty, m.age))
}

// vanilla-structures / 结构里的生物 / 照模板里写的
#[test]
fn template_villagers() {
    let at = [40, 70, 40];
    // 模板里写的：FoodLevel 这些都是 0，只有下面几样不同
    for (name, profession, age, yaw) in [("unemployed", "none", 0, 48.821_632), ("nitwit", "nitwit", 0, 48.821_632), ("baby", "none", -21359, 0.0f32)] {
        // (镜像, 转几个 90°, 朝向)
        for (mirror, turn, want) in [(0, 0, yaw), (0, 1, yaw + 90.0), (1, 0, 180.0 - yaw), (2, 0, -yaw)] {
            let placed = PLACE.generator().place_template(&format!("minecraft:village/plains/villagers/{name}"), at, mirror, turn, 1.0, 0).expect("有这个模板");
            assert_eq!(placed.mobs.len(), 1, "前提：{name} 里有一个村民");
            assert!(!placed.mobs[0].finalize, "`/place template` 的不做 finalizeSpawn");
            for finalize in [false, true] {
                let mut g = CommandGame::new();
                let m = world::generator::Mob { finalize, ..placed.mobs[0].clone() };
                assert!(g.commands.load_structure_mob(&mut g.host, &m));
                let [v] = &g.host.game.mobs.list[..] else { panic!("该正好有一只") };
                assert_eq!(villager(v), Some((profession, vanilla_extra::zombie_villager::PLAINS, age)), "{name}，finalize {finalize}");
                let off = (v.yaw - want).rem_euclid(360.0);
                assert!(off.min(360.0 - off) < 1e-3, "{name} 镜像 {mirror} 转 {turn}：朝 {}，该朝 {want}", v.yaw);
                assert_eq!(v.pos.to_array(), m.pos);
                assert!(v.has(modapi::mob_flag::KEEP), "走远不消失");
            }
        }
    }
}

/// 官方模板 `id` 里的头一只，不转不翻，照 `finalize` 往一个空世界里放 `n` 次。
fn many(id: &str, finalize: bool, n: usize) -> (CommandGame, world::generator::Mob) {
    let placed = PLACE.generator().place_template(id, [40, 70, 40], 0, 0, 1.0, 0).expect("有这个模板");
    let m = world::generator::Mob { finalize, ..placed.mobs[0].clone() };
    let mut g = CommandGame::new();
    for _ in 0..n {
        assert!(g.commands.load_structure_mob(&mut g.host, &m), "引擎有 {}", m.id);
    }
    assert_eq!(g.host.game.mobs.list.len(), n);
    (g, m)
}

// vanilla-structures / 结构里的生物 / 照模板里写的（僵尸村民、羊、猫）
#[test]
fn template_others() {
    use vanilla_extra::zombie_villager::{PROFESSIONS, TYPES};
    let (g, _) = many("minecraft:village/desert/zombie/villagers/nitwit", true, 1);
    let v = g.host.game.mobs.list[0].data::<vanilla_extra::zombie::ZombieData>().expect("僵尸村民登记了字段").villager;
    assert!(v.finalized, "样子定了，不再照群系换");
    assert_eq!((TYPES[v.ty as usize].0, v.profession.map(|p| PROFESSIONS[p as usize])), ("desert", Some("nitwit")));

    // 羊：`/place template` 照模板里写的颜色；拼图的片重新挑，200 只不会全是那一种
    for finalize in [false, true] {
        let (g, m) = many("minecraft:village/common/animals/sheep_1", finalize, 200);
        let want = m.nbt.get("Color").and_then(|c| c.as_int()).expect("前提：模板里写着颜色") as u8;
        let same = g.host.game.mobs.list.iter().filter(|m| m.color == want).count();
        assert_eq!(same == 200, !finalize, "finalize {finalize}：200 只里 {same} 只是 {want} 号颜色");
    }

    // 猫：引擎不认的键不留着，`/data get` 不会查到假的样子
    let (mut g, m) = many("minecraft:village/common/animals/cat_black", true, 1);
    for key in ["HandItems", "variant"] {
        assert!(m.nbt.contains_key(key), "前提：模板里写着 {key}");
        g.fail(&format!("data get entity @e[type=cat,limit=1] {key}"));
    }
    // 自己的战利品表留着，`/loot … kill` 要看
    let mut m = m;
    Arc::make_mut(&mut m.nbt).insert("DeathLootTable".into(), world::generator::NbtTag::String("minecraft:entities/cow".into()));
    let mut g = CommandGame::new();
    assert!(g.commands.load_structure_mob(&mut g.host, &m));
    g.ok("data get entity @e[type=cat,limit=1] DeathLootTable");
}

// vanilla-structures / 结构里的生物 / 生成出来的村庄里有村民
#[test]
fn village_has_villagers() {
    let c = locate("village_plains", "minecraft:plains");
    let b = WITH.structure_starts(c.0, c.1).into_iter().find(|s| &*s.structure == "minecraft:village_plains").expect("前提：这里有平原村庄起点").bounding_box;
    let mut g = CommandGame::new();
    let mut absent = Vec::new();
    for (x, z) in (b.min.z >> 4..=b.max.z >> 4).flat_map(|z| (b.min.x >> 4..=b.max.x >> 4).map(move |x| (x, z))) {
        for m in WITH.structures(x, z).map(|b| b.mobs).unwrap_or_default() {
            assert!(m.finalize, "拼图的片带的要做 finalizeSpawn：{}", m.id);
            if !g.commands.load_structure_mob(&mut g.host, &m) {
                absent.push(m.id);
            }
        }
    }
    let all: Vec<_> = g.host.game.mobs.list.iter().filter_map(villager).collect();
    assert!(!all.is_empty(), "村庄 {c:?} 里没有村民");
    assert!(all.iter().all(|v| ["none", "nitwit"].contains(&v.0) && v.1 == vanilla_extra::zombie_villager::PLAINS), "{all:?}");
    assert!(!absent.iter().any(|i| i == "minecraft:villager"), "{absent:?}");
}

// vanilla-extra-villages / 装上就有村庄 / 五种都找得到
#[test]
fn five_kinds_found() {
    // 种类、它长在哪个群系、路用什么方块
    let kinds = [
        ("village_plains", "minecraft:plains", "minecraft:dirt_path"),
        ("village_desert", "minecraft:desert", "minecraft:smooth_sandstone"),
        ("village_savanna", "minecraft:savanna", "minecraft:dirt_path"),
        ("village_snowy", "minecraft:snowy_plains", "minecraft:dirt_path"),
        ("village_taiga", "minecraft:taiga", "minecraft:dirt_path"),
    ];
    for (kind, biome, road) in kinds {
        let v = Village::at(locate(kind, biome));
        assert_eq!(v.kind, format!("minecraft:{kind}"));
        // 每一片的模板都是这一种的（`common/` 是五种共用的）。例外只有路的尽头：官方 jar 的
        // `data/minecraft/worldgen/template_pool/village/{savanna,snowy,taiga}/terminators.json` 里写的就是平原的这四个模板
        let style = kind.strip_prefix("village_").unwrap();
        let borrows = matches!(style, "savanna" | "snowy" | "taiga");
        let plains_ends = [1, 2, 3, 4].map(|i| format!("minecraft:village/plains/terminators/terminator_0{i}"));
        for p in &v.pieces {
            let own = p.template.starts_with(&format!("minecraft:village/{style}/")) || p.template.starts_with("minecraft:village/common/");
            assert!(own || borrows && plains_ends.contains(&p.template), "{kind} 里有 {}", p.template);
        }

        // 钟：村中心的模板里写的每一口都在
        let bells: Vec<P> = v.pieces[0].cells.iter().filter(|(_, b)| b == "minecraft:bell").map(|(p, _)| *p).collect();
        assert!(!bells.is_empty(), "前提：{} 里有钟", v.pieces[0].template);
        for p in bells {
            assert_eq!(v.block(p), "minecraft:bell", "{kind} 的钟（{p:?}）");
        }

        // 路：街道的模板贴着地面放，高度不照模板，所以按 (x, z) 找。处理器把一到两成换成草、水上的换成木板，
        // 所以不要求每一格都是，但一大半要是
        let paved: std::collections::HashSet<(i32, i32)> = v.changed.iter().filter(|(_, b)| **b == road).map(|(p, _)| (p.0, p.2)).collect();
        let streets = v.pieces.iter().filter(|p| p.template.contains("/streets/"));
        let wanted: Vec<(i32, i32)> = streets.flat_map(|p| &p.cells).filter(|(_, b)| b == road).map(|(p, _)| (p.0, p.2)).collect();
        assert!(!wanted.is_empty(), "前提：{kind} 的街道模板里有 {road}");
        let laid = wanted.iter().filter(|p| paved.contains(p)).count();
        assert!(laid * 2 > wanted.len(), "{kind} 的路 {} 格里只有 {laid} 格是 {road}", wanted.len());

        // 房子：至少一座和模板逐格同名。处理器会随机换的（圆石长苔、小麦换别的）和不写的（空气、拼图、结构空位）不比
        let compared = |b: &str| !matches!(b, "minecraft:air" | "minecraft:cave_air" | "minecraft:jigsaw" | "minecraft:structure_void" | "minecraft:cobblestone" | "minecraft:wheat");
        let houses: Vec<&Piece> = v.pieces.iter().filter(|p| p.template.contains("/houses/")).collect();
        assert!(!houses.is_empty(), "前提：{kind} 拼出了房子");
        let whole = houses.iter().filter(|h| {
            let cells: Vec<_> = h.cells.iter().filter(|(_, b)| compared(b)).collect();
            cells.len() >= 20 && cells.iter().all(|(p, b)| v.block(*p) == b)
        });
        assert!(whole.count() >= 1, "{kind} 的 {} 座房子没有一座是完整的", houses.len());
    }
    // 计数里有东西 = 有方块或地物因为引擎没有而没放（计数本身会数，在 world 的「地物片」「引擎没有的方块」里查）
    assert_eq!(WITH.structure_skipped(), Vec::<(String, u64)>::new(), "五个村庄里有没放的东西");
}

// vanilla-extra-villages / 装上就有村庄 / 僵尸村庄
//
// 只挑沙漠、热带草原、针叶林的：官方数据里平原的僵尸村庄会接到普通平原的房子，雪原的 `snowy_meeting_point_2`
// 没有处理器，这两种照原版本来就可能留着门和火把。
#[test]
fn zombie_village() {
    let kinds = ["minecraft:village_desert", "minecraft:village_savanna", "minecraft:village_taiga"];
    // 从原点往外一圈圈（一块 34×34 个区块，村庄的一片）找：一个僵尸的，和同一种的一个普通的
    let mut normal: HashMap<String, Chunk> = HashMap::new();
    let mut zombie: Option<(String, Chunk)> = None;
    for r in 0..24i32 {
        let ring: Vec<Chunk> = (-r..=r).flat_map(|z| (-r..=r).map(move |x| (x, z))).filter(|(x, z)| x.abs().max(z.abs()) == r).collect();
        let found = spread(&ring, |&(bx, bz)| {
            let chunks = (0..34).flat_map(|z| (0..34).map(move |x| (bx * 34 + x, bz * 34 + z)));
            chunks
                .flat_map(|(x, z)| WITH.structure_starts(x, z))
                .filter(|s| kinds.contains(&s.structure.as_ref()))
                .map(|s| (s.structure.to_string(), (s.chunk.x, s.chunk.z), s.pieces[0].element.text()))
                .collect::<Vec<_>>()
        });
        for (kind, c, center) in found.into_iter().flatten() {
            if !center.contains("/zombie/") {
                normal.entry(kind).or_insert(c);
            } else if zombie.is_none() {
                zombie = Some((kind, c));
            }
        }
        if zombie.as_ref().is_some_and(|(k, _)| normal.contains_key(k)) {
            break;
        }
    }
    let (kind, c) = zombie.expect("前提：800 个区块以内有沙漠、热带草原或针叶林的僵尸村庄");
    let v = Village::at(c);
    assert_eq!(v.kind, kind);
    assert!(v.pieces[0].template.contains("/zombie/town_centers/"), "前提：起始片是僵尸样子的，实际 {}", v.pieces[0].template);
    assert!(v.written(is_door) > 0 && v.written(is_torch) > 0, "前提：这些片的模板里本来写着门和火把");
    assert!(v.count(is_web) > 0, "{kind} 的僵尸村庄（{c:?}）里没有蜘蛛网");
    assert_eq!((v.count(is_door), v.count(is_torch)), (0, 0), "{kind} 的僵尸村庄（{c:?}）里还有门、火把");

    // 对照：同一种的普通村庄，同样的数法，有门有火把、没有蜘蛛网
    let v = Village::at(normal[&kind]);
    assert!(v.count(is_door) > 0 && v.count(is_torch) > 0, "普通村庄该有门和火把");
    assert_eq!(v.count(is_web), 0, "普通村庄不该有蜘蛛网");
}
