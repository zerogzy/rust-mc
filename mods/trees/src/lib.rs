//! 树木（`trees`）：项目自己的树，不是照哪个模组移植的（openspec 变更 trees-mod）。
//!
//! - [`grow`]：树苗一段段长成圆枝干的树。
//! - [`fell`]：砍断以后整棵倒下。
//! - 树叶的蓬松壳、花草的摆动和踩倒、落叶堆在地上：画法在引擎里，这里只打开。
//!
//! 枝干方块、树形、正在倒的树这份数据留在引擎里（design.md D5）。

mod fell;
mod grow;

use fell::Fell;
use grow::Grow;
use modapi::client::foliage::{FoliageLook, FoliageRegistrar};
use modapi::trees::{Edits, TreeRules};
use modapi::{IVec3, ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "trees", deps: &[], init };

struct Rules;

impl TreeRules for Rules {
    fn sapling(&self, e: &mut Edits, p: IVec3) -> Option<bool> {
        e.sprout(p)
    }
    fn grow_more(&self, e: &mut Edits, p: IVec3) {
        Grow::grow_more(e, p);
    }
    fn cut(&self, e: &mut Edits, cuts: Vec<IVec3>) {
        e.fell(cuts);
    }
    fn tick(&self, e: &mut Edits) {
        e.tick_timber();
    }
}

pub fn init(r: &mut Registrar) {
    r.tree_rules(Rules);
    r.foliage_look(FoliageLook { shell: true, sway: true, litter: true });
}
