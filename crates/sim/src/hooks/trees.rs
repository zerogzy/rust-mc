//! 模组接管树怎么长、怎么倒（openspec 变更 trees-mod，design.md D3）。
//!
//! NeoForge 只有 `BlockGrowFeatureEvent`（换成另一个地物），做不到分段长、整棵倒，所以是本项目自己的口子，全游戏最多一个。

use super::{Hooks, Registrar};
use crate::place::Edits;
use glam::IVec3;

/// 树的规则。参数是正在改的世界。
pub trait TreeRules: Send + Sync + 'static {
    /// 树苗（已经到了第二阶段）要长成树了。`None` = 不归它管，照原版长；`Some(长没长成)`。
    fn sapling(&self, _e: &mut Edits, _p: IVec3) -> Option<bool> {
        None
    }
    /// `p` 是没长成的圆枝干，用了骨粉或者随机刻轮到它。
    fn grow_more(&self, _e: &mut Edits, _p: IVec3) {}
    /// 这几格的枝干断了，或者树根底下的地没了。
    fn cut(&self, _e: &mut Edits, _cuts: Vec<IVec3>) {}
    /// 每刻一次，推进正在倒的树（[`crate::timber::Timber`]）。
    fn tick(&self, _e: &mut Edits) {}
}

#[derive(Default)]
struct Slot(Option<(&'static str, Box<dyn TreeRules>)>);

impl Registrar<'_> {
    /// 登记树的规则。已经有模组登记过时启动报错，报错里有两个模组的 id。
    pub fn tree_rules(&mut self, rules: impl TreeRules) {
        let id = self.mod_id();
        let slot = self.ext::<Slot>();
        if let Some((first, _)) = &slot.0 {
            let msg = format!("模组 {id} 登记树的规则：模组 {first} 已经登记过了，全游戏只能有一个");
            return self.error(msg);
        }
        slot.0 = Some((id, Box::new(rules)));
    }
}

impl Hooks {
    /// 登记的树的规则；没有时树照原版。
    pub fn tree_rules(&self) -> Option<&dyn TreeRules> {
        self.ext::<Slot>()?.0.as_ref().map(|s| &*s.1)
    }
}
