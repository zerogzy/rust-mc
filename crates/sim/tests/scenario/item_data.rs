//! 场景测试：item-data（openspec 变更 item-data-accessors、item-data-ownership，specs/item-data/spec.md）。

use glam::IVec3;
use modtest::commandhost::CommandGame;
use modtest::{Game, RulesDir, block, stack};
use sim::anvil::forge;
use sim::commands::nbt::Tag;
use sim::commands::snbt;
use sim::components::{Comps, Patch, get, load, patch};
use sim::item::{Burst, Firework, Live, Name, Stack, live_data, put};
use sim::place::Edits;
use sim::tech::ItemData;
use sim::trading::{read_stack, write_stack};
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Barrier, Mutex, mpsc};
use std::time::{Duration, Instant};

fn check_helmet(s: &Stack, enchantable: i32) {
    assert_eq!(s.name(), "rmc_test_a:alloy_helmet");
    assert_eq!(get(s, "minecraft:enchantable"), Some(snbt::parse(&format!("{{value:{enchantable}}}")).unwrap()));
    assert_eq!(get(s, "minecraft:damage_resistant"), Some(snbt::parse(r##"{types:"#minecraft:is_fire"}"##).unwrap()));
    assert_eq!(get(s, "minecraft:repairable"), Some(snbt::parse(r#"{items:"rmc_test_a:alloy_ingot"}"#).unwrap()));
}

// item-data / 物品自己的组件盖过默认的 / 盖过和去掉
#[test]
fn 盖过和去掉() {
    modtest::install_test_mods();
    let mut g = CommandGame::new();
    g.ok("give @s rmc_test_a:alloy_helmet[enchantable={value:3}]");
    g.ok("give @s rmc_test_a:alloy_helmet[!repairable]");
    g.ok(r##"give @s stick[damage_resistant={types:"#minecraft:is_fire"}]"##);
    check_helmet(g.host.items[0].as_ref().unwrap(), 3);
    let removed = g.host.items[1].as_ref().unwrap();
    assert_eq!(removed.name(), "rmc_test_a:alloy_helmet");
    assert_eq!(get(removed, "minecraft:repairable"), None);
    let stick = g.host.items[2].as_ref().unwrap();
    assert_eq!(stick.name(), "stick");
    assert_eq!(get(stick, "minecraft:damage_resistant"), Some(snbt::parse(r##"{types:"#minecraft:is_fire"}"##).unwrap()));
}

// item-data / 物品自己的组件盖过默认的 / 默认的不进存档
#[test]
fn 默认的不进存档() {
    modtest::install_test_mods();
    let helmet = stack("rmc_test_a:alloy_helmet", 1);
    check_helmet(&helmet, 15);
    let saved = write_stack(&helmet);
    let text = saved.to_string();
    for key in ["damage_resistant", "enchantable", "repairable"] {
        assert!(!text.contains(key), "存档里不该有 {key}：{text}");
    }
    check_helmet(&read_stack(&saved).expect("读回头盔"), 15);
}

fn worn(name: &str, damage: u16) -> Stack {
    Stack { damage, ..stack(name, 1) }
}

fn given(item: &str) -> Stack {
    modtest::install_test_mods();
    let mut g = CommandGame::new();
    g.ok(&format!("give @s {item}"));
    g.host.items[0].take().expect("命令给了物品")
}

// item-data / 铁砧的修理材料看组件 / 用登记的物品修
#[test]
fn 用登记的物品修() {
    let helmet = worn("rmc_test_a:alloy_helmet", 60);
    assert_eq!(helmet.durability(), 100);
    for (count, damage, used) in [(1, 35, 1), (3, 0, 3), (64, 0, 3)] {
        let got = forge(Some(helmet.clone()), Some(stack("rmc_test_a:alloy_ingot", count)), "", "");
        assert_eq!(got, (Some(Stack { damage, ..helmet.clone() }), used), "放 {count} 个锭");
    }
}

// item-data / 铁砧的修理材料看组件 / 用标签里的物品修
#[test]
fn 用标签里的物品修() {
    let blade = worn("rmc_test_a:plank_blade", 30);
    assert_eq!(blade.durability(), 100);
    for plank in ["oak_planks", "birch_planks"] {
        let got = forge(Some(blade.clone()), Some(stack(plank, 1)), "", "");
        assert_eq!(got, (Some(Stack { damage: 5, ..blade.clone() }), 1), "{plank}");
    }
}

// item-data / 铁砧的修理材料看组件 / 不是材料的修不了
#[test]
fn 不是材料的修不了() {
    assert_eq!(forge(Some(worn("iron_sword", 30)), Some(stack("iron_ingot", 1)), "", ""), (Some(stack("iron_sword", 1)), 1));
    for (item, damage, material) in [
        ("rmc_test_a:plain_blade", 30, "rmc_test_a:alloy_ingot"),
        ("rmc_test_a:plank_blade", 30, "iron_ingot"),
        ("rmc_test_a:plank_blade", 0, "oak_planks"),
    ] {
        assert_eq!(forge(Some(worn(item, damage)), Some(stack(material, 1)), "", ""), (None, 0), "{item} 配 {material}");
    }
}

// item-data / 铁砧的修理材料看组件 / 命令改过的修理材料
#[test]
fn 命令改过的修理材料() {
    let removed = given("iron_sword[damage=100,!repairable]");
    let single = given(r#"iron_sword[damage=100,repairable={items:"minecraft:stick"}]"#);
    let list = given(r#"iron_sword[damage=100,repairable={items:["minecraft:stick","minecraft:diamond"]}]"#);
    for (s, material, valid) in [(&removed, "iron_ingot", false), (&single, "stick", true), (&single, "iron_ingot", false), (&list, "diamond", true)] {
        assert_eq!(s.damage, 100);
        let got = forge(Some(s.clone()), Some(stack(material, 1)), "", "");
        let want = if valid { (Some(Stack { damage: 38, ..s.clone() }), 1) } else { (None, 0) };
        assert_eq!(got, want, "{s:?} 配 {material}");
    }
}

// item-data / 铁砧的修理材料看组件 / 四分之一不到一点
#[test]
fn 四分之一不到一点() {
    let blade = given("rmc_test_a:plank_blade[max_damage=3,damage=2]");
    assert_eq!((blade.durability(), blade.damage), (3, 2));
    assert_eq!(forge(Some(blade), Some(stack("oak_planks", 5)), "", ""), (None, 0));
}

// item-data / 铁砧的修理材料看组件 / 材料先于合起来
#[test]
fn 材料先于合起来() {
    let patched = given(r#"iron_sword[damage=100,repairable={items:"minecraft:iron_sword"}]"#);
    for (s, damage) in [(patched, 38), (worn("iron_sword", 100), 0)] {
        assert_eq!(s.damage, 100);
        assert_eq!(forge(Some(s.clone()), Some(stack("iron_sword", 1)), "", ""), (Some(Stack { damage, ..s }), 1));
    }
}

// item-data / 读写物品的数据走方法 / 写进去读出来一样
#[test]
fn 写进去读出来一样() {
    modtest::install_test_mods();
    let more = Patch::from([("minecraft:max_stack_size".to_string(), Some(Tag::Int(7)))]);
    let stick = stack("stick", 1).with_title(Name::new("甲")).with_comps(Comps::new(more.clone()));
    assert_eq!((stick.title().as_str(), patch(stick.comps()), stick.max()), ("甲", &more, 7));
    let plain = stick.clone().with_title(Name::new(""));
    assert!(!stick.title().is_empty() && plain.title().is_empty());
    assert_eq!((plain.title().as_str(), plain.title()), ("", &Name::default()));

    let star = |c| Burst { shape: 1, colors: vec![c], fade: vec![], trail: true, twinkle: false };
    let f = Firework { flight: 2, bursts: vec![star(0xFF0000), star(0x00FF00)] };
    let rocket = stack("firework_rocket", 3).with_firework(&f);
    assert_eq!((rocket.count, rocket.firework(), rocket.firework_ref().get()), (3, &f, &f));

    let tablet = stack("energy_tablet", 1).with_tech(ItemData::Joules(1234));
    assert_eq!(tablet.tech(), Some(&ItemData::Joules(1234)));
    assert_eq!(tablet.without_tech().tech(), None);
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("列不了 {}：{e}", dir.display())) {
        let p = e.expect("列目录").path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// 这一行叫了（或定义了）直接拿编号的哪一个函数。名字拆开写，免得查到这个文件自己。
fn raw(line: &str) -> Option<String> {
    let names = [("title", "id"), ("title", "text"), ("patch", "id"), ("firework", "id"), ("data", "tag"), ("item", "data")];
    names.iter().map(|(a, b)| format!("{a}_{b}(")).find(|n| line.match_indices(n.as_str()).any(|(i, _)| !line[..i].ends_with(|c: char| c == '_' || c.is_alphanumeric())))
}

// item-data / 读写物品的数据走方法 / 搜代码
#[test]
fn 别处不碰编号() {
    let call = |a: &str, b: &str| format!("let x = sim::item::{a}_{b}(y);");
    assert!(raw(&call("title", "id")).is_some() && raw(&call("item", "data")).is_some(), "前提：认得出来");
    assert_eq!(raw(&call("sub_title", "text")), None, "别的名字的一截不算");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("在 crates 下");
    let mut files = Vec::new();
    ["crates", "mods"].iter().for_each(|d| rs_files(&root.join(d), &mut files));
    assert!(files.len() > 1000, "前提：找到了源码，只有 {} 个文件", files.len());
    let mut found = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_else(|e| panic!("读不了 {}：{e}", f.display()));
        found.extend(text.lines().enumerate().filter_map(|(i, l)| Some(format!("{}:{} {}", f.display(), i + 1, raw(l)?))));
    }
    assert!(found.is_empty(), "用 Stack 的方法和 Name、Comps、FireworkRef：{found:#?}");
}

// ---------------- 物品自己带着数据（openspec 变更 item-data-ownership） ----------------

/// 子进程的标记，值是要跑的测试名。
const CHILD: &str = "RMC_TEST_ITEM_DATA_CHILD";
/// 子进程最多跑多久；超过就当卡死了。
const CHILD_LIMIT: Duration = Duration::from_secs(120);

/// 在只跑 `test` 这一个测试的子进程里跑 `body`：活着的数据是整个进程一起数的，别的测试也在造。
/// 超过 [`CHILD_LIMIT`] 没结束就结束它（只结束自己启动的这一个），算失败。
fn alone(test: &str, body: fn()) {
    if std::env::var(CHILD).as_deref() == Ok(test) {
        return body();
    }
    let module = module_path!().split_once("::").expect("在测试程序的模块里").1;
    let mut child = Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([format!("{module}::{test}").as_str(), "--exact", "--nocapture"])
        .env(CHILD, test)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("跑不起子进程");
    // 边跑边读，管道满了子进程会停住；两根管道都读到底就是它结束了
    let (tx, rx) = mpsc::channel();
    let pipes: [Box<dyn Read + Send>; 2] = [Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
    for (k, mut p) in pipes.into_iter().enumerate() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = p.read_to_end(&mut b);
            let _ = tx.send((k, String::from_utf8_lossy(&b).into_owned()));
        });
    }
    let end = Instant::now() + CHILD_LIMIT;
    let (mut text, mut hung) = ([String::new(), String::new()], false);
    for _ in 0..2 {
        let got = rx.recv_timeout(end.saturating_duration_since(Instant::now())).or_else(|_| {
            hung = true;
            let _ = child.kill();
            rx.recv()
        });
        let (k, s) = got.expect("读子进程输出的线程断了");
        text[k] = s;
    }
    let status = child.wait().expect("等子进程");
    let [out, err] = text;
    let text = format!("---- 子进程 stdout ----\n{out}\n---- 子进程 stderr ----\n{err}");
    assert!(!hung, "测试 {test} 的子进程超过 {} 秒没结束，当作卡死，已结束它\n{text}", CHILD_LIMIT.as_secs());
    assert!(status.success(), "测试 {test} 在子进程里失败了\n{text}");
    // 名字写错时一个测试也不跑，退出码也是 0
    assert!(out.contains("1 passed"), "子进程里没有跑到测试 {test}\n{text}");
}

/// 比 `b` 多 `data` 份数据，名字、补丁、烟花、科技数据、装着的东西各多 `parts` 份。
fn plus(b: Live, data: usize, parts: [usize; 5]) -> Live {
    let [names, patches, fireworks, tech, contents] = parts;
    Live { data: b.data + data, names: b.names + names, patches: b.patches + patches, fireworks: b.fireworks + fireworks, tech: b.tech + tech, contents: b.contents + contents }
}

fn nth_name(i: usize) -> Name {
    Name::new(&format!("名字{i}"))
}

fn nth_patch(i: usize) -> Comps {
    load(&format!("{{\"minecraft:custom_data\":{{rmc_test:{i}}}}}"))
}

fn nth_firework(i: usize) -> Firework {
    Firework { flight: 1, bursts: vec![Burst { colors: vec![i as u32], ..Default::default() }] }
}

fn named(i: usize) -> Stack {
    stack("stick", 1).with_title(nth_name(i))
}

fn patched(i: usize) -> Stack {
    stack("stick", 1).with_comps(nth_patch(i))
}

fn rocket(i: usize) -> Stack {
    stack("firework_rocket", 1).with_firework(&nth_firework(i))
}

fn charged(i: usize) -> Stack {
    stack("energy_tablet", 1).with_tech(ItemData::Joules(i as i64 + 1))
}

/// 装着一格不带数据的东西，数量和格子各不相同。
fn boxed(i: usize) -> Stack {
    let mut items = vec![None; i / 64 + 1];
    items[i / 64] = Some(stack("dirt", (i % 64) as u8 + 1));
    stack("shulker_box", 1).with_contents(items)
}

/// 除了装着的东西，四样都带。
fn full(i: usize) -> Stack {
    charged(i).with_title(nth_name(i)).with_comps(nth_patch(i)).with_firework(&nth_firework(i))
}

// item-data / 物品的数据跟着物品 / 一样的内容叠得到一起
#[test]
fn 一样的内容叠得到一起() {
    alone("一样的内容叠得到一起", || {
        // 先造一份别的：第一次用到时登记的东西不算在后面
        drop(full(0));
        let base = live_data();
        let a = stack("stick", 3).with_title(nth_name(1)).with_comps(nth_patch(1));
        // 第二次换个先后，内容还是一样
        let b = stack("stick", 3).with_comps(nth_patch(1)).with_title(nth_name(1));
        assert_eq!(a, b);
        let mut slot = None;
        assert_eq!((put(&mut slot, a), put(&mut slot, b)), (0, 0), "都放得下");
        let s = slot.as_ref().expect("格子里有东西");
        assert_eq!((s.count, s.title(), s.comps()), (6, &nth_name(1), &nth_patch(1)));
        assert_eq!(live_data(), plus(base, 1, [1, 1, 0, 0, 0]), "两叠只存一份");
    });
}

// item-data / 物品的数据跟着物品 / 不一样的叠不到一起
#[test]
fn 不一样的叠不到一起() {
    let of = |i| stack("stick", 3).with_title(nth_name(i)).with_comps(nth_patch(1));
    let (a, b) = (of(1), of(2));
    assert_eq!((a.id, a.comps()), (b.id, b.comps()), "前提：只有名字不同");
    assert_ne!(a, b);
    let mut slot = Some(a.clone());
    assert_eq!(put(&mut slot, b), 3, "整叠都放不下");
    assert_eq!(slot, Some(a), "格子里的没动");
}

// item-data / 物品的数据跟着物品 / 普通物品
#[test]
fn 普通物品() {
    alone("普通物品", || {
        // 先造一份：第一次用到时登记的东西不算在后面
        drop(full(0));
        let base = live_data();
        let other = named(1);
        assert_eq!(live_data(), plus(base, 1, [1, 0, 0, 0, 0]), "前提：带数据的数得到");
        drop(other);

        let stone = stack("stone", 64);
        let copies = vec![stone.clone(); 100];
        assert_eq!(live_data(), base);
        assert!(copies.iter().all(|s| *s == stone));
    });
}

/// 造 `ids` 这些放进箱子，把箱子挖掉、里面的都成了掉落物，再清掉；每一步以后叫一次 `seen`。
fn box_drop_clear(g: &mut Game, make: fn(usize) -> Stack, ids: Range<usize>, mut seen: impl FnMut(&str, Live)) {
    let (n, chest) = (ids.len(), block("chest"));
    // 隔一格放一个，不连成大箱子
    let at: Vec<IVec3> = (0..n.div_ceil(27)).map(|k| IVec3::new(2 * k as i32, 70, 0)).collect();
    let mut e = Edits::new(&g.world, &mut g.lv);
    at.iter().for_each(|&p| e.set(p, chest));
    for (k, i) in ids.enumerate() {
        e.entity(at[k / 27]).items[k % 27] = Some(make(i));
    }
    e.flush();
    let l = e.finish();
    drop(e);
    l.into_iter().for_each(|(q, b)| g.world.set(IVec3::from(q), b));
    seen("在箱子里", live_data());

    g.lv.events.clear();
    for &p in &at {
        assert!(g.dig(p), "挖不掉 {p} 的箱子");
        assert!(!g.lv.entities.contains_key(&p), "前提：{p} 的箱子没了");
    }
    assert_eq!(g.drops().iter().filter(|s| s.name() != "chest").count(), n, "前提：里面的都掉出来了");
    seen("成了掉落物", live_data());

    g.lv.events.clear();
    seen("清掉以后", live_data());
}

/// 哪一样、怎么造第几件、每件带着的名字、补丁、烟花、科技数据、装着的东西各几份。
type Row = (&'static str, fn(usize) -> Stack, [usize; 5]);

// item-data / 没有物品拿着就释放 / 造了又丢
#[test]
fn 造了又丢() {
    const KINDS: [Row; 6] = [
        ("名字", named, [1, 0, 0, 0, 0]),
        ("补丁", patched, [0, 1, 0, 0, 0]),
        ("烟花", rocket, [0, 0, 1, 0, 0]),
        ("科技数据", charged, [0, 0, 0, 1, 0]),
        ("四样都带", full, [1, 1, 1, 1, 0]),
        ("装着的东西", boxed, [0, 0, 0, 0, 1]),
    ];
    const N: usize = 1000;
    alone("造了又丢", || {
        let rules = RulesDir::new();
        let mut g = Game::new(&[], rules.path()).unwrap_or_else(|e| panic!("应通过启动检查：{e}"));
        // 先各走一遍，用后面不用的第 0 件：规则表这类第一次用到时才登记、一直留着的不算在后面
        for (_, make, _) in KINDS {
            box_drop_clear(&mut g, make, 0..1, |_, _| {});
        }
        let base = live_data();
        for (what, make, parts) in KINDS {
            box_drop_clear(&mut g, make, 1..N + 1, |step, now| {
                let want = if step == "清掉以后" { base } else { plus(base, N, parts.map(|k| k * N)) };
                assert_eq!(now, want, "{what}：{step}");
            });
        }
    });
}

/// 16 份内容里的第 `i` 份：单带一样的，和四样都带的，互相共用名字、补丁、烟花。
fn one_of(i: usize) -> Stack {
    let make = [named, patched, rocket, full][i % 4];
    make(i / 4)
}

// item-data / 没有物品拿着就释放 / 几个线程同时造和丢
#[test]
fn 几个线程同时造和丢() {
    const THREADS: usize = 8;
    const KINDS: usize = 16;
    const ROUNDS: usize = 8000;
    // 卡死由父进程看着，见 `alone`
    alone("几个线程同时造和丢", || {
        // 先造一遍别的 16 份：第一次用到时登记的东西不算在后面
        drop((KINDS..2 * KINDS).map(one_of).collect::<Vec<_>>());
        let base = live_data();
        let all = plus(base, KINDS, [4, 4, 4, 4, 0]);
        let start = Barrier::new(THREADS);
        // 各线程在这里换着拿：比的是别的线程造的
        let table: [Mutex<Option<Stack>>; KINDS] = std::array::from_fn(|_| Mutex::new(None));
        let work = || {
            start.wait();
            for r in 0..ROUNDS {
                let i = r % KINDS;
                let (a, b) = (one_of(i), one_of(i));
                assert_eq!(a, b, "第 {r} 轮：同一个线程造的两叠");
                assert!(live_data().data > base.data, "第 {r} 轮：手里拿着的应数得到");
                // 一半的轮次不留在桌上，让最后一份常常正在释放
                if r / KINDS % 2 == 1 {
                    let old = if r % 3 == 0 { table[i].lock().unwrap().take() } else { table[i].lock().unwrap().replace(b) };
                    if let Some(old) = old {
                        assert_eq!(old, a, "第 {r} 轮：别的线程放下的");
                    }
                }
            }
            (0..KINDS).map(one_of).collect::<Vec<_>>()
        };
        let sets: Vec<Vec<Stack>> = std::thread::scope(|s| {
            let running: Vec<_> = (0..THREADS).map(|_| s.spawn(work)).collect();
            running.into_iter().map(|h| h.join().expect("有个线程断了")).collect()
        });
        assert!(sets.iter().all(|s| *s == sets[0]), "各线程最后造的应都相等");
        assert_eq!(live_data(), all, "8 个线程拿着同样的 16 份，只存 16 份");
        drop((sets, table));
        assert_eq!(live_data(), base, "全部丢掉以后");
    });
}

// item-data / 容器里的东西存在物品上：潜影盒和通用机械的机器挖下来带着里面的东西，再放下去每一格都在原来的位置
#[test]
fn 挖下来再放下去() {
    let p = IVec3::new(0, 70, 0);
    for name in ["shulker_box", "ultimate_energy_cube"] {
        let mut g = Game::new(&[], RulesDir::new().path()).expect("空的规则");
        let id = block(name);
        let mut e = Edits::new(&g.world, &mut g.lv);
        e.set(p, id);
        e.unpack(p, stack(name, 1));
        let items = &mut e.entity(p).items;
        let last = items.len() - 1;
        assert!(last > 0, "前提：{name} 不止一格");
        items[last] = Some(named(1));
        let put_in = items.clone();
        let drops = e.drops(p, id, None);
        assert_eq!(drops.len(), 1, "{name}：东西在物品里，不另外撒出来");
        assert_eq!((drops[0].name(), drops[0].contents()), (name, &put_in[..]));
        e.set(p, world::AIR);
        e.set(p, id);
        e.unpack(p, drops[0].clone());
        assert_eq!(e.entity(p).items, put_in, "{name}：放下去以后");
    }
}

// item-data / 容器里的东西存在物品上 / 按格数取出容器内容（补充回归）
#[test]
fn 只取前二十七格且原物品不变() {
    let mut slots = vec![None; 28];
    slots[0] = Some(named(1));
    slots[13] = Some(named(2));
    slots[26] = Some(named(3));
    slots[27] = Some(named(4));
    let source = stack("shulker_box", 1).with_contents(slots.clone());

    assert_eq!(source.contents(), slots.as_slice(), "前提：原物品第 28 格有东西");
    assert_eq!(source.contents_sized(27).as_slice(), &slots[..27], "只取前 27 格，空格照留");
    assert_eq!(source.contents(), slots.as_slice(), "取出内容后原物品的 28 格都应保留");
}

// item-data / 容器里的东西存在物品上 / 挖下来再放下去（通用机械的物品栏独立于科技数据）
#[test]
fn 能量立方有无能量数据都还原物品栏() {
    let p = IVec3::new(0, 70, 0);
    let name = "ultimate_energy_cube";
    let id = block(name);
    for joules in [None, Some(1234)] {
        let mut g = Game::new(&[], RulesDir::new().path()).expect("空的规则");
        let mut e = Edits::new(&g.world, &mut g.lv);
        e.set(p, id);
        e.unpack(p, stack(name, 1));
        let mut slots = e.entity(p).items.clone();
        assert!(slots.len() > 1 && slots.iter().all(Option::is_none), "前提：有至少两格空槽");
        *slots.last_mut().expect("有最后一格") = Some(named(1));
        let mut source = stack(name, 1).with_contents(slots.clone());
        if let Some(joules) = joules {
            source = source.with_tech(ItemData::Joules(joules));
        }
        assert_eq!(source.tech(), joules.map(ItemData::Joules).as_ref(), "前提：物品带着指定的科技数据");
        assert_eq!(source.contents(), slots.as_slice(), "前提：物品带着独立的物品栏");

        e.set(p, world::AIR);
        e.set(p, id);
        e.unpack(p, source.clone());
        assert_eq!(e.entity(p).items, slots, "科技数据 {joules:?}：每一格都应还原");
        assert_eq!(e.mek(p).energy, joules.unwrap_or(0), "科技数据 {joules:?}：还原能量");
        *e.entity(p).items.last_mut().expect("有最后一格") = None;
        assert_eq!(source.contents(), slots.as_slice(), "改方块实体的物品栏以后，原物品内容不变");
    }
}
