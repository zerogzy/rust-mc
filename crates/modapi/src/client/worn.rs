//! 画人和盔甲架身上穿着的东西（openspec 变更 warbornrenewed-mod，规格 mod-armor），照 26.3 `HumanoidArmorLayer`。

use super::render::{HumanoidPose, Light, RenderContent, WorldGraphics};
use crate::{Registrar, Stack};
use glam::Mat4;

/// 穿在谁身上。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wearer {
    /// 自己（世界里、物品栏里的小人都算）。
    Me,
    /// 联机时的别人。
    Other,
    ArmorStand,
}

pub struct WornCtx<'a> {
    pub wearer: Wearer,
    /// 人形模型的根（已经做过身体朝向、上下翻转、缩放，相对相机）。
    pub pose: Mat4,
    /// 六个部件的姿势。
    pub model: &'a HumanoidPose,
    /// 头、身子（连同手脚）这次画不画：真实第一人称不画头，旁观只画头。
    pub head: bool,
    pub body: bool,
    pub light: Light,
    /// 盔甲格：0 脚、1 腿、2 胸、3 头。
    pub armor: [Option<Stack>; 4],
    /// 额外格子里露在外面的：格子的 id 和东西。
    pub extra: &'a [(String, Stack)],
}

pub type WornLayer = Box<dyn for<'a> Fn(&mut dyn WorldGraphics, &WornCtx<'a>) + Send + Sync>;

impl RenderContent {
    pub fn has_worn(&self) -> bool {
        !self.worn.is_empty()
    }

    /// 按登记的先后各调一次。
    pub fn fire_worn(&self, g: &mut dyn WorldGraphics, ctx: &WornCtx) {
        for f in &self.worn {
            f(g, ctx);
        }
    }
}

/// 给 [`Registrar`] 加上登记的方法。
pub trait WornRegistrar {
    /// 每次画人、画盔甲架时调一次，自己挑认得的东西画。
    fn register_worn_layer(&mut self, f: impl for<'a> Fn(&mut dyn WorldGraphics, &WornCtx<'a>) + Send + Sync + 'static);
}

impl WornRegistrar for Registrar<'_> {
    fn register_worn_layer(&mut self, f: impl for<'a> Fn(&mut dyn WorldGraphics, &WornCtx<'a>) + Send + Sync + 'static) {
        self.ext::<RenderContent>().worn.push(Box::new(f));
    }
}
