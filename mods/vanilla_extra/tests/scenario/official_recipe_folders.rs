//! 场景测试：官方 jar 里一个目录的配方（openspec 变更 vanilla-extra-brewing，specs/official-recipe-folders/spec.md）。
//!
//! 官方 jar 的路径、注册表、规则表一个进程只有一份，这里每个测试要的都不一样，所以都在子进程里跑。

use glam::IVec3;
use modapi::{ModDef, Recipe, RecipeType, Registrar};
use modtest::sim;
use modtest::{Game, RulesDir, stack};
use serde_json::Value;
use sim::item::Slot;
use sim::place::Edits;
use sim::rules::rules;
use std::collections::BTreeSet;
use std::sync::OnceLock;
use world::reg;

/// 子进程的标记。
const CHILD: &str = "RMC_TEST_RECIPE_FOLDER_CHILD";

/// [`fresh_in`]，`test` 是这个文件里调它的测试函数的名字。
fn fresh(test: &str, body: fn()) {
    fresh_in(&format!("official_recipe_folders::{test}"), body);
}

/// 在一个什么都还没装的进程里跑 `body`；`test` 是调它的测试函数，带着模块名。
pub(crate) fn fresh_in(test: &str, body: fn()) {
    if std::env::var_os(CHILD).is_some() {
        return body();
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("跑不起子进程");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    print!("{stdout}");
    eprint!("{stderr}");
    assert!(stdout.contains("1 passed") || stdout.contains("1 failed"), "子进程里没有跑到测试 {test}");
    assert!(out.status.success(), "测试 {test} 在子进程里失败了（输出见上）");
}

/// 只把 json 记下来的配方。`vanilla_extra` 的配方类型不对外，数条数、看 id 用它。
struct Seen(Value);

impl Recipe for Seen {
    fn matches(&self, _: &[Slot]) -> bool {
        false
    }
    fn assemble(&self, _: &[Slot]) -> Slot {
        None
    }
}

static TYPE: OnceLock<RecipeType<Seen>> = OnceLock::new();

/// 登记 `minecraft:brewing`；`folder` 时要官方 jar 里的那个目录。
fn listen(r: &mut Registrar, folder: bool) {
    r.in_namespace("minecraft", |r| {
        let ty = r.recipe_type::<Seen>("brewing");
        r.recipe_serializer("brewing", ty, |v, _| Ok(Seen(v.clone())));
        if folder {
            r.official_recipes("brewing");
        }
        let _ = TYPE.set(ty);
    });
}

static WITH_FOLDER: ModDef = ModDef { id: "rmc_test_folder", deps: &[], init: |r| listen(r, true) };
static WITHOUT_FOLDER: ModDef = ModDef { id: "rmc_test_folder", deps: &[], init: |r| listen(r, false) };

fn jar() -> std::path::PathBuf {
    assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar")
}

// official-recipe-folders / 官方 jar 里一个目录的配方 / 整个目录都读到（`vanilla_extra` 自己的 279 条都酿得出：`brewing::jar_every_official_recipe_brews`）
#[test]
fn jar_the_whole_folder_is_loaded() {
    fresh("jar_the_whole_folder_is_loaded", || {
        let jar = jar();
        modjar::set_official(Some(jar.clone()));
        modtest::install_test_mods_with(&[&WITH_FOLDER]);
        let pack = modjar::pack::Pack::open(&jar).unwrap_or_else(|e| panic!("打不开官方 jar：{e}"));
        let files: BTreeSet<String> = pack.data("recipe", ".json").map(|f| f.0).filter(|id| id.starts_with("minecraft:brewing/")).collect();
        assert_eq!(files.len(), 279, "官方 jar 里的");

        let list = rules().recipes(*TYPE.get().expect("登记过"));
        assert_eq!(list.len(), 279);
        assert_eq!(list.iter().map(|h| h.id.clone()).collect::<BTreeSet<_>>(), files, "id 是 minecraft:brewing/<文件名>");
        assert!(list.iter().all(|h| h.value.0["type"] == "minecraft:brewing"), "交给序列化器的是整份 json");

        // world-recipes 只换通用配方。模组机器仍按启动时加载的配方表工作。
        let before = list[0].value.0.clone();
        let path = format!("data/minecraft/recipe/{}.json", list[0].id.trim_start_matches("minecraft:"));
        let dir = RulesDir::new();
        std::fs::create_dir_all(dir.path().join(&path).parent().unwrap()).unwrap();
        dir.write(&path, r#"{"type":"minecraft:brewing","test_override":true}"#);
        let hooks = sim::hooks::Hooks::empty();
        let mut commands = sim::commands::Commands::new(None, &hooks);
        commands.load_packs(vec![modjar::pack::Pack::open(dir.path()).unwrap()], &hooks);
        assert!(!commands.world_rules().same(&Default::default()));
        let unchanged = rules().recipes(*TYPE.get().unwrap());
        assert_eq!(unchanged.len(), 279);
        assert_eq!(unchanged[0].value.0, before);
    });
}

// official-recipe-folders / 官方 jar 里一个目录的配方（需求正文：没有指定的目录不加载）
#[test]
fn jar_a_folder_nobody_asked_for_is_not_loaded() {
    fresh("jar_a_folder_nobody_asked_for_is_not_loaded", || {
        modjar::set_official(Some(jar()));
        modtest::install_test_mods_with(&[&WITHOUT_FOLDER]);
        assert!(rules().recipes(*TYPE.get().expect("登记过")).is_empty());
    });
}

// official-recipe-folders / 官方 jar 里一个目录的配方 / 没有官方 jar
#[test]
fn without_the_jar_it_starts_with_a_warning() {
    fresh("without_the_jar_it_starts_with_a_warning", || {
        let log = world::log::Capture::start();
        modjar::set_official(None);
        modtest::install_test_mods_with(&[&WITH_FOLDER]);
        assert!(rules().recipes(*TYPE.get().expect("登记过")).is_empty());
        let about: Vec<_> = log.lines().into_iter().filter(|l| l.contains("官方 jar") && l.contains("brewing")).collect();
        assert_eq!(about.len(), 1, "应有一条警告说读不到官方 jar 的 brewing 目录：{:?}", log.lines());
    });
}

// official-recipe-folders / 官方 jar 里一个目录的配方 / 没有官方 jar（装着 `vanilla_extra`：能玩，酿造台什么也酿不出）
#[test]
fn without_the_jar_the_stand_brews_nothing() {
    fresh("without_the_jar_the_stand_brews_nothing", || {
        modjar::set_official(None);
        modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
        let dir = RulesDir::new();
        let mut g = Game::new(&[&vanilla_extra::MOD], dir.path()).unwrap_or_else(|e| panic!("没有官方 jar 也应能启动：{e}"));
        let at = IVec3::new(4, 65, 4);
        let water = modapi::Potion::parse("minecraft:water").expect("有水瓶").stack(reg().item("potion").expect("有药水瓶"), 1);
        let items = vec![Some(water), None, None, Some(stack("nether_wart", 1)), Some(stack("blaze_powder", 1))];
        let mut e = Edits::new(&g.world, &mut g.lv);
        e.set(at, reg().default_of("brewing_stand").expect("有酿造台"));
        e.entity(at).items.clone_from(&items);
        e.flush();
        let changed = e.finish();
        drop(e);
        for (p, s) in changed {
            g.world.set(p.into(), s);
        }
        g.tick(500);
        // 燃料照样点着
        assert_eq!(g.lv.entities[&at].items, [&items[..4], &[None]].concat());
    });
}
