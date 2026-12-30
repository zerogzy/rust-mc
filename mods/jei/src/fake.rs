//! 测试用的配方资料：登记了的物品全列，代码合成的只有一条，没有铁砧的和引擎交的分类。真的那份在客户端的 `scenario_jei.rs` 里测。

use modapi::client::overlay::RecipeSource;
use modapi::client::recipe_view::Category;
use modapi::{BlockId, BookRecipe, Slot, Stack, reg};
use std::collections::HashMap;
use std::sync::LazyLock;

pub struct Fake;

impl RecipeSource for Fake {
    fn items(&self) -> Vec<BlockId> {
        reg().items.iter().map(|i| i.id).collect()
    }
    fn special(&self) -> Vec<(&'static BookRecipe, Vec<Stack>)> {
        // 引擎还没有高炉、烟熏炉、动力矿车这些拿熔炉合成的东西，替它们摆一条：熔炉加铁锭
        static MADE: LazyLock<BookRecipe> = LazyLock::new(|| {
            let id = |n: &str| Stack::named(n, 1).unwrap().id;
            BookRecipe { w: 0, h: 0, key: vec![vec![id("furnace")].into(), vec![id("iron_ingot")].into()], out: Stack::named("cauldron", 1).unwrap(), cook: 0, page: "misc".into(), group: String::new(), station: None }
        });
        vec![(&MADE, vec![MADE.out.clone()])]
    }
    fn anvil(&self) -> Vec<(Stack, Vec<Stack>, Stack)> {
        vec![]
    }
    fn categories(&self) -> Vec<Category> {
        vec![]
    }
    fn count(&self, stock: &[Slot]) -> HashMap<BlockId, u32> {
        let mut have = HashMap::new();
        stock.iter().flatten().for_each(|s| *have.entry(s.id).or_insert(0) += s.count as u32);
        have
    }
    /// 一格一格往下拿，够测试里的配方用。
    fn can_craft(&self, r: &BookRecipe, have: &HashMap<BlockId, u32>) -> bool {
        let mut have = have.clone();
        r.key.iter().filter(|k| !k.is_empty()).all(|k| k.iter().any(|i| have.get_mut(i).filter(|n| **n > 0).map(|n| *n -= 1).is_some()))
    }
}
