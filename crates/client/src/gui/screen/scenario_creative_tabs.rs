//! 用中性模组走真实注册、分类构建、搜索和点击。
use super::*;
use modapi::client::creative::{BuildCreativeModeTabContentsEvent as Build, TabVisibility::*};
use modapi::client::event::ClientEvents;
use modapi::{CreativeTab, ItemProps, Prio, Registrar};
use sim::commands::nbt::Tag;
use sim::components::Comps;
use std::sync::atomic::{AtomicUsize, Ordering};

static BUILDS: AtomicUsize = AtomicUsize::new(0);
static MOD: sim::hooks::ModDef = sim::hooks::ModDef { id: "rmc_test_tabs", deps: &[], init };

fn variant(id: BlockId, n: i32) -> Stack {
    Stack::new(id, 1).with_comps(Comps::new([("minecraft:custom_data".into(), Some(Tag::Compound([("value".into(), Tag::Int(n))].into_iter().collect())))].into_iter().collect()))
}

fn init(r: &mut Registrar) {
    let id = r.item("sample", ItemProps::of()).item;
    for path in ["first", "second"] {
        r.creative_tab(path, CreativeTab { title: path.into(), icon: id, items: vec![] });
    }
    r.on_client::<Build>(Prio::Normal, move |ev| {
        match ev.tab_key().as_str() {
            "rmc_test_tabs:first" => {
                BUILDS.fetch_add(1, Ordering::Relaxed);
                ev.accept(variant(id, 1), ParentAndSearchTabs).unwrap();
                ev.accept(variant(id, 2), ParentTabOnly).unwrap();
                ev.accept(variant(id, 3), SearchTabOnly).unwrap();
                assert_eq!(ev.parent_entries(), [variant(id, 1), variant(id, 2)]);
                assert_eq!(ev.search_entries(), [variant(id, 1), variant(id, 3)]);
            }
            "rmc_test_tabs:second" => {
                ev.accept(variant(id, 1), SearchTabOnly).unwrap();
                ev.accept(variant(id, 4), SearchTabOnly).unwrap();
            }
            _ => {}
        }
    });
}

// mod-creative-tabs / 分类内容事件 / 三种可见性
// mod-creative-tabs / 创造栏展示 / 同物品不同组件、空分类与缓存
#[test]
fn two_tabs_and_pick() {
    crate::testkit::with_mods(concat!(module_path!(), "::two_tabs_and_pick"), &[&MOD], || {
        let id = reg().mod_tabs[0].icon;
        let (a, b) = (reg().mod_tabs[0].index, reg().mod_tabs[1].index);
        let mut g = Gui::new(None, None, "zh_cn");
        g.size = (640.0, 360.0);
        let mut sc = Screen::open(true, Tab::Items(a), g.size, &[[false; 2]; 4]);
        sc.refresh_grid(&g);
        assert_eq!(sc.grid, [variant(id, 1), variant(id, 2)]);
        assert!(sc.order().contains(&a));
        assert!(!sc.order().contains(&b));
        sc.tab = Tab::Search;
        sc.search = "sample".into();
        sc.refresh_grid(&g);
        let variants = sc.grid.iter().filter(|s| s.id == id).cloned().collect::<Vec<_>>();
        assert_eq!(variants, [variant(id, 1), variant(id, 3), variant(id, 4)]);
        let catalog = sc.catalog.as_ref().unwrap();
        assert!(catalog.contains(a, &variant(id, 3)));
        assert!(!catalog.contains(a, &variant(id, 2)));
        assert!(catalog.contains(b, &variant(id, 4)));
        sc.layout(g.size);
        let n = sc.grid.iter().position(|s| s == &variant(id, 3)).unwrap();
        let slot = sc.slots.iter().position(|t| t.0 == SlotRef::Grid(n)).unwrap();
        let mut game = ::game::Game::new(glam::DVec3::ZERO, sim::player::GameMode::Creative);
        let mut w = crate::testkit::Flat::default();
        assert!(sc.creative_click(&mut Port::new(&mut game, &mut w), Some(slot), 0, false, false));
        assert_eq!(game.inv.carried, Some(variant(id, 3)));
        sc.search.clear();
        sc.refresh_grid(&g);
        assert_eq!(BUILDS.load(Ordering::Relaxed), 1);
        g.enchantments = Default::default();
        sc.refresh_grid(&g);
        assert_eq!(BUILDS.load(Ordering::Relaxed), 2);
    });
}

// mod-creative-tabs / 分类内容事件 / 编辑与错误
#[test]
fn edit_order_and_errors() {
    let id = reg().item("stone").unwrap();
    let key = world::Identifier::parse("rmc_test_tabs:edit").unwrap();
    let mut tab = Build::new(key, vec![], vec![]);
    tab.accept(variant(id, 2), ParentAndSearchTabs).unwrap();
    tab.insert_first(variant(id, 1), ParentTabOnly).unwrap();
    tab.insert_after(&variant(id, 2), variant(id, 4), ParentAndSearchTabs).unwrap();
    tab.insert_before(&variant(id, 4), variant(id, 3), SearchTabOnly).unwrap();
    assert!(tab.accept(Stack::new(id, 2), ParentTabOnly).is_err());
    assert!(tab.accept(variant(id, 2), SearchTabOnly).is_err());
    assert!(tab.insert_after(&variant(id, 9), variant(id, 7), ParentTabOnly).is_err());
    assert_eq!(tab.parent_entries(), [variant(id, 1), variant(id, 2), variant(id, 4)]);
    assert_eq!(tab.search_entries(), [variant(id, 2), variant(id, 3), variant(id, 4)]);
    tab.remove(&variant(id, 4), SearchTabOnly);
    tab.remove_if(|s| s.same(&variant(id, 2)), ParentAndSearchTabs);
    assert_eq!(tab.parent_entries(), [variant(id, 1), variant(id, 4)]);
    assert_eq!(tab.search_entries(), [variant(id, 3)]);
}

// mod-creative-tabs / 创造栏展示 / 兼容原有分类。附魔书各级见同目录 scenario_enchantments。
#[test]
fn ordinary_items_still_in_search() {
    let g = Gui::new(None, None, "zh_cn");
    let mut sc = Screen::open(true, Tab::Search, (640.0, 360.0), &[[false; 2]; 4]);
    sc.refresh_grid(&g);
    let stone = Stack::named("stone", 1).unwrap();
    assert_eq!(sc.grid.iter().filter(|s| s.same(&stone)).count(), 1);
    for name in sim::tech::workbench::categories() {
        let s = sim::tech::workbench::blueprint(name).unwrap();
        assert!(sc.grid.iter().any(|v| v.same(&s)));
    }
}
