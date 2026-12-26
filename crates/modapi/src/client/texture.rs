//! 模组自己算出来的贴图（照 `DynamicTexture`、`TextureManager.register`；openspec 变更 diorama-mod，design.md D2）。
//!
//! 登记一个按名字算图的函数，画图时第一次用到 `<模组 id>:<名字>` 才算，算好的留在界面图集里。

use crate::Registrar;

/// 一张图，RGBA8，行优先。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// 按名字（不带命名空间）算图。第二个参数按完整 id 读资源里的 png，例如 `diorama:textures/icon/home.png`。
pub type TextureSource = fn(&str, &dyn Fn(&str) -> Option<NativeImage>) -> Option<NativeImage>;

/// 登记的函数，每个模组一个。
#[derive(Default)]
pub struct DynamicTextures(Vec<(&'static str, TextureSource)>);

impl DynamicTextures {
    pub fn get(&self, namespace: &str) -> Option<TextureSource> {
        self.0.iter().find(|e| e.0 == namespace).map(|e| e.1)
    }
}

pub trait TextureRegistrar {
    /// 登记这个模组的算图函数；登记两次启动失败。
    fn register_dynamic_textures(&mut self, f: TextureSource);
}

impl TextureRegistrar for Registrar<'_> {
    fn register_dynamic_textures(&mut self, f: TextureSource) {
        let id = self.mod_id();
        let t = self.ext::<DynamicTextures>();
        if t.get(id).is_some() {
            self.error(format!("模组 {id}：算图的函数已经登记过了"));
            return;
        }
        t.0.push((id, f));
    }
}
