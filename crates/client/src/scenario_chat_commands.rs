//! 场景测试：聊天栏里的 `/help`、停用的数据包里的结构（openspec 变更 commands-chat，`specs/commands-chat/spec.md`
//! 的「help 命令」「数据包的启用和停用」）。这两条需求的其他场景在 `crates/sim/tests/`。
//!
//! 约定：
//! - `/help` 从聊天栏发一行走 `commands::say`，测试模组和假翻译同 `scenario_mod_commands.rs`；
//! - 结构那条打开、关闭世界走 `save::open` → `session::open` / `session::close`，和游戏里同一条路；数据包是
//!   `crates/world/tests/data/structures-pack`（见里面的 `说明.md`），复制进临时世界的 `datapacks/`；
//! - 存档在系统临时目录的 `rmc-test-*` 里，由 [`Rig`] 丢掉时（断言失败也算）删掉；
//! - 要读官方 jar 的名字以 `jar_` 开头，找不到 jar 就失败。

use crate::camera::Controller;
use crate::commands::{Reply, say};
use crate::gui::chat::{RED, WHITE};
use crate::interact::EditWorld;
use crate::testkit::Flat;
use glam::DVec3;
use sim::hooks::command::{ArgumentType, PermissionLevel, argument, literal};
use sim::hooks::{Env, ModDef, Registrar, build};
use sim::player::GameMode;
use std::sync::Arc;

// ---------------- 测试模组 ----------------

/// `/rmctest <a>` 谁都能用，`/rmcadmin` 要 2 级。
fn init(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("rmctest").then(argument("a", ArgumentType::INTEGER).executes(|_| Ok(1))));
        d.register(literal("rmcadmin").requires(|s| s.has_permission(PermissionLevel::Gamemasters)).executes(|_| Ok(1)));
    });
}

static MOD: ModDef = ModDef { id: "rmc_test_a", deps: &[], init };

// ---------------- 辅助 ----------------

/// 假翻译：没有参数时 `<键>`，有参数时 `<键:参数,参数>`。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { format!("<{key}>") } else { format!("<{key}:{}>", args.join(",")) }
}

/// 装着这些模组的玩家控制器（生存模式），`cheats` = 世界允不允许作弊。
fn controller(mods: &[&ModDef], cheats: bool) -> Controller {
    let hooks = build(mods, &Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"));
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    c.game.allow_commands = cheats;
    c.game.lv.set_hooks(Arc::new(hooks));
    c
}

/// 发一行，返回聊天栏多出来的几行。
fn lines(c: &mut Controller, w: &mut impl EditWorld, line: &str) -> Vec<(String, u32)> {
    match say(line, c, w, &tr) {
        Reply::Lines(l) => l,
        Reply::Builtin => panic!("`{line}` 应当直接给出聊天栏的行，实际交回给了 App"),
    }
}

/// 发 `/help`：每行都应是白的、以 `/` 开头。
fn help(c: &mut Controller) -> Vec<String> {
    let out = lines(c, &mut Flat::default(), "/help");
    for (s, color) in &out {
        assert!(s.starts_with('/') && !s.contains('\n'), "应一行一条命令、前面有 `/`，实际有一行 {s:?}");
        assert_eq!(*color, WHITE, "`{s}` 应是白色");
    }
    out.into_iter().map(|l| l.0).collect()
}

/// 命令 `name` 在第几行；没有是 None，多于一行就失败。
fn find(help: &[String], name: &str) -> Option<usize> {
    let mut at = help.iter().enumerate().filter(|(_, l)| l[1..].split(' ').next() == Some(name)).map(|(i, _)| i);
    let first = at.next();
    assert_eq!(at.next(), None, "/{name} 不应列两次：{help:?}");
    first
}

fn line_of(help: &[String], name: &str) -> usize {
    find(help, name).unwrap_or_else(|| panic!("/help 里应有 /{name}，实际是 {help:?}"))
}

// ---------------- help 命令 ----------------

// commands-chat / help 命令 / 聊天栏里有 FTB 和模组的
#[test]
fn help_lists_vanilla_then_ftb_then_mods() {
    let mut c = controller(&[&MOD], true);
    let h = help(&mut c);
    let (setblock, heal, ours) = (line_of(&h, "setblock"), line_of(&h, "heal"), line_of(&h, "rmctest"));
    assert!(setblock < heal && heal < ours, "应依次是 /setblock、/heal、/rmctest，实际在第 {setblock}、{heal}、{ours} 行：{h:?}");
    assert_eq!(h[ours], "/rmctest <a>", "模组指令也写用法");

    // 三段不混在一起：FTB 的全在原版的后面、模组的前面
    let ftb: Vec<usize> = crate::essentials::COMMANDS.iter().map(|n| line_of(&h, n)).collect();
    let (first, last) = (*ftb.iter().min().unwrap(), *ftb.iter().max().unwrap());
    for n in ["help", "list", "version", "gamemode", "datapack"] {
        assert!(line_of(&h, n) < first, "原版的 /{n} 应在 FTB 的前面：{h:?}");
    }
    assert!(last < line_of(&h, "rmcadmin").min(ours), "模组的应在 FTB 的后面：{h:?}");
}

// commands-chat / help 命令 / 不允许作弊时
#[test]
fn help_without_cheats() {
    let mut c = controller(&[], false);
    let h = help(&mut c);
    line_of(&h, "help");
    line_of(&h, "home");
    assert_eq!(find(&h, "setblock"), None, "不允许作弊时不应有 /setblock：{h:?}");

    // 对照：同样的写法，允许作弊时找得到
    line_of(&help(&mut controller(&[], true)), "setblock");
}

// commands-chat / help 命令（需求正文：只给执行者有权限的）/ 模组里要 2 级的指令
#[test]
fn help_hides_mod_commands_without_permission() {
    let mut c = controller(&[&MOD], false);
    let h = help(&mut c);
    line_of(&h, "rmctest");
    assert_eq!(find(&h, "rmcadmin"), None, "不允许作弊时不应有要 2 级的 /rmcadmin：{h:?}");
    let out = lines(&mut c, &mut Flat::default(), "/help rmcadmin");
    assert_eq!(out, [(tr("commands.help.failed", &[]), RED)], "没有权限的指令，`/help` 它应报错");

    let mut c = controller(&[&MOD], true);
    line_of(&help(&mut c), "rmcadmin");
    let out = lines(&mut c, &mut Flat::default(), "/help rmcadmin");
    assert!(!out.is_empty() && out.iter().all(|l| l.1 == WHITE), "允许作弊时 `/help rmcadmin` 不应报错：{out:?}");
}

// ---------------- 数据包的启用和停用 ----------------

mod structures {
    use super::*;
    use crate::gui::menu::NewWorld;
    use crate::options::Options;
    use crate::save::{self, testkit::temp_root};
    use crate::session::{self, Config, Info, Opened};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};
    use world::generated::Generated;
    use world::vanilla::{STRUCTURE_SET, block_for};
    use world::{BlockId, Column, STONE};

    type Col = (i32, i32);

    /// 世界的目录名。
    const WORLD: &str = "rmc-test-world";
    /// 数据包在 `datapacks/` 里的目录名、在名单里的名字。
    const PACK: &str = "rmc-test-pack";
    const PACK_ID: &str = "file/rmc-test-pack";
    /// `structures-pack` 的说明照这个种子写的。
    const SEED: i64 = 12345;
    /// 等区块生成的上限。
    const LIMIT: Duration = Duration::from_secs(300);

    fn planks() -> BlockId {
        let id = block_for("minecraft:oak_planks");
        assert_ne!(id, STONE, "前提：引擎里有橡木木板");
        id
    }

    /// 一列里的橡木木板数。原版地形和地物里没有木板，只有包里的小屋有。
    fn count(col: &Column) -> usize {
        let id = planks();
        col.height.ys().map(|y| (0..256).filter(|k| col.get(k & 15, y, k >> 4) == id).count()).sum()
    }

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).expect("建目录");
        for e in std::fs::read_dir(from).unwrap_or_else(|e| panic!("读不了 {}：{e}", from.display())) {
            let e = e.expect("读目录");
            let to = to.join(e.file_name());
            if e.path().is_dir() { copy_dir(&e.path(), &to) } else { std::fs::copy(e.path(), to).map(|_| ()).expect("复制文件") }
        }
    }

    /// 临时存档里的一个原版世界，没有模组，`datapacks/` 里放着带结构的包。
    /// 丢掉时先等存档线程写完，再删掉整个根目录；断言失败时也删。
    struct Rig {
        o: Option<Opened>,
        hooks: Arc<sim::hooks::Hooks>,
        pools: Arc<jobs::Pools>,
        options: Options,
        root: PathBuf,
    }

    impl Rig {
        fn new(tag: &str) -> Self {
            assert!(crate::paths::jar().is_some(), "找不到原版 26.3 的官方 jar，这个测试要用它");
            let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
            let r = Self {
                o: None,
                hooks: Arc::new(build(&[], &Env::default()).expect("没有模组的事件总线应建得起来")),
                pools: Arc::new(jobs::build_pools(&topo)),
                options: Options::default(),
                root: temp_root(tag),
            };
            let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../world/tests/data/structures-pack");
            copy_dir(&from, &r.root.join(WORLD).join("datapacks").join(PACK));
            r
        }

        fn open(&mut self, new: Option<&NewWorld>) {
            assert!(self.o.is_none(), "已经有打开的世界");
            let l = save::open(&self.root, WORLD).unwrap_or_else(|e| panic!("打不开存档：{e}"));
            assert_eq!(l.world.is_none(), new.is_some(), "前提：只有新世界还没有 world.json");
            let cfg = Config {
                root: &self.root,
                view: 2,
                lod_levels: 1,
                pools: self.pools.clone(),
                options: &self.options,
                seed: 999,
                preset: "minecraft:flat",
                settings: None,
                bench: false,
                eye: 0.0,
                start: None,
                time: None,
                hooks: self.hooks.clone(),
            };
            let o = session::open(&cfg, Some(l), new, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
            assert_eq!(o.terrain.preset().as_str(), "minecraft:normal", "前提：打开的是原版世界");
            self.o = Some(o);
        }

        /// 新建原版世界并打开（允许作弊）。
        fn create(&mut self) {
            self.open(Some(&NewWorld { name: WORLD.into(), seed: SEED, creative: true, allow_commands: true, preset: "minecraft:normal".into(), settings: None }));
        }

        /// 保存关闭（等写盘线程写完），再读档打开。
        fn reopen(&mut self) {
            let mut o = self.o.take().expect("世界没打开");
            session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
            drop(o);
            self.open(None);
        }

        fn opened(&mut self) -> &mut Opened {
            self.o.as_mut().expect("世界没打开")
        }

        /// 现在的地形里有没有包里的结构集。
        fn has_sets(&mut self) -> bool {
            self.opened().terrain.feature_set().iter().any(|s| s.starts_with(&format!("{STRUCTURE_SET}ws:")))
        }

        /// 小屋的木板落在哪一列：第一个离出生点够远、差别里有木板的 `ws:thin` 起点。
        fn hut(&mut self) -> Col {
            let t = self.opened().terrain.clone();
            let id = planks();
            (16..64)
                .flat_map(|z| (16..64).map(move |x| (x, z)))
                .flat_map(|(x, z)| t.structure_starts(x, z))
                .filter(|s| &*s.structure == "ws:thin")
                .map(|s| {
                    let c = s.pieces[0].bounding_box.center();
                    (c.x >> 4, c.z >> 4)
                })
                .find(|c| t.structures(c.0, c.1).is_some_and(|d| d.blocks.iter().any(|b| b.1 == id)))
                .expect("前提：这一片里应有 ws:thin 的小屋")
        }

        /// 这一列还没生成过。
        fn assert_unvisited(&mut self, c: Col) {
            let s = &self.opened().streamer;
            assert!(s.column(c.0, c.1).is_none() && s.store.generated.set_of(c).is_none(), "前提：列 {c:?} 没生成过");
        }

        /// 镜头放在这一列，等它生成好。
        fn load(&mut self, c: Col) -> Arc<Column> {
            let s = &mut self.opened().streamer;
            let start = Instant::now();
            loop {
                s.update(c, (0.0, 0.0));
                if let Some(col) = s.column(c.0, c.1) {
                    return col;
                }
                assert!(start.elapsed() < LIMIT, "等了 {LIMIT:?}，列 {c:?} 还没生成好");
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        /// 存档里 `world.json` 的数据包名单。
        fn saved_packs(&self) -> serde_json::Value {
            let b = std::fs::read(self.root.join(WORLD).join("world.json")).expect("应有 world.json");
            let v: serde_json::Value = serde_json::from_slice(&b).expect("world.json 应是 JSON");
            v["commands"]["datapacks"].clone()
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            if let Some(mut o) = self.o.take()
                && let Some(mut s) = o.save.take()
            {
                s.finish();
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn listed(v: &serde_json::Value, list: &str) -> bool {
        v[list].as_array().unwrap_or_else(|| panic!("名单里应有 {list}：{v}")).iter().any(|s| s == PACK_ID)
    }

    /// 生成记录里这一列的名单有没有包里的结构集。
    fn recorded(g: &Generated, c: Col) -> bool {
        g.set_of(c).unwrap_or_else(|| panic!("列 {c:?} 应记进生成记录")).iter().any(|s| s.starts_with(STRUCTURE_SET))
    }

    // commands-chat / 数据包的启用和停用 / 停用的包里的结构
    #[test]
    fn jar_disabled_pack_has_no_structures() {
        // 前提：没停用时，存了再开，新生成的地形里有小屋
        let mut g = Rig::new("chat-structures-on");
        g.create();
        assert!(g.has_sets(), "前提：新包自动启用，地形里有它的结构集");
        let hut = g.hut();
        g.assert_unvisited(hut);
        g.reopen();
        assert!(listed(&g.saved_packs(), "enabled"), "前提：存档里包是启用的：{}", g.saved_packs());
        g.assert_unvisited(hut);
        let col = g.load(hut);
        assert!(count(&col) > 0, "前提：没停用时列 {hut:?} 应有小屋的木板");
        assert!(recorded(&g.opened().streamer.store.generated, hut), "前提：没停用时列 {hut:?} 的名单里有结构集");
        drop(g);

        // 同样的世界，停用以后存了再开
        let mut g = Rig::new("chat-structures-off");
        g.create();
        assert!(g.has_sets(), "前提：停用以前地形里有它的结构集");
        let o = g.opened();
        let out = lines(&mut o.camera, &mut crate::WorldEdit(&mut o.streamer, &o.lod), &format!("/datapack disable \"{PACK_ID}\""));
        assert!(out.iter().all(|l| l.1 != RED), "停用应当成功：{out:?}");
        g.assert_unvisited(hut);
        g.reopen();
        let saved = g.saved_packs();
        assert!(listed(&saved, "disabled") && !listed(&saved, "enabled"), "存档里包应是停用的：{saved}");

        assert!(!g.has_sets(), "停用以后地形里不应有它的结构集：{:?}", g.opened().terrain.feature_set());
        g.assert_unvisited(hut);
        let col = g.load(hut);
        assert_eq!(count(&col), 0, "停用以后新生成的列 {hut:?} 里不应有小屋的木板");
        assert!(!recorded(&g.opened().streamer.store.generated, hut), "停用以后新生成的列 {hut:?} 的名单里不应有结构集");
    }
}
