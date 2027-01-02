//! 照 NeoForge 26.3 BuildCreativeModeTabContentsEvent 和原版 CreativeModeTab.TabVisibility。
//! 模组用 ClientEvents::on_client 注册。两份集合按添加顺序排列，数量不参与相等判断。
use super::event::ClientEvent;
use crate::{Identifier, Stack};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabVisibility {
    #[default]
    ParentAndSearchTabs,
    ParentTabOnly,
    SearchTabOnly,
}

pub struct BuildCreativeModeTabContentsEvent {
    key: Identifier,
    parent: Vec<Stack>,
    search: Vec<Stack>,
}

impl ClientEvent for BuildCreativeModeTabContentsEvent {
    type Of<'a> = Self;
}

impl BuildCreativeModeTabContentsEvent {
    /// 引擎传入已按物品与组件去重的初始内容。
    pub fn new(key: Identifier, parent: Vec<Stack>, search: Vec<Stack>) -> Self {
        Self { key, parent, search }
    }

    pub fn tab_key(&self) -> Identifier { self.key }
    pub fn parent_entries(&self) -> &[Stack] { &self.parent }
    pub fn search_entries(&self) -> &[Stack] { &self.search }
    pub fn into_entries(self) -> (Vec<Stack>, Vec<Stack>) { (self.parent, self.search) }

    /// 和原件一样，先改分类，再改搜索。搜索报错时已完成的分类编辑仍保留。
    fn lists(&mut self, visibility: TabVisibility) -> impl Iterator<Item = &mut Vec<Stack>> {
        (visibility != TabVisibility::SearchTabOnly).then_some(&mut self.parent).into_iter()
            .chain((visibility != TabVisibility::ParentTabOnly).then_some(&mut self.search))
    }

    fn insert(&mut self, stack: Stack, visibility: TabVisibility, anchor: Option<&Stack>, after: bool) -> Result<(), String> {
        if stack.count != 1 {
            return Err("创造物品栈数量必须为一".into());
        }
        for list in self.lists(visibility) {
            let pos = if let Some(target) = anchor {
                list.iter().position(|s| s.same(target)).ok_or("创造分类没有指定的参照物品")? + usize::from(after)
            } else if after {
                list.len()
            } else {
                0
            };
            if list.iter().any(|s| s.same(&stack)) {
                return Err("创造分类已有相同物品和组件".into());
            }
            list.insert(pos, stack.clone());
        }
        Ok(())
    }

    pub fn accept(&mut self, stack: Stack, visibility: TabVisibility) -> Result<(), String> {
        self.insert(stack, visibility, None, true)
    }

    pub fn insert_first(&mut self, stack: Stack, visibility: TabVisibility) -> Result<(), String> {
        self.insert(stack, visibility, None, false)
    }

    pub fn insert_before(&mut self, target: &Stack, stack: Stack, visibility: TabVisibility) -> Result<(), String> {
        self.insert(stack, visibility, Some(target), false)
    }

    pub fn insert_after(&mut self, target: &Stack, stack: Stack, visibility: TabVisibility) -> Result<(), String> {
        self.insert(stack, visibility, Some(target), true)
    }

    pub fn remove(&mut self, target: &Stack, visibility: TabVisibility) {
        self.remove_if(|s| s.same(target), visibility);
    }

    pub fn remove_if(&mut self, mut predicate: impl FnMut(&Stack) -> bool, visibility: TabVisibility) {
        for list in self.lists(visibility) {
            list.retain(|s| !predicate(s));
        }
    }
}
