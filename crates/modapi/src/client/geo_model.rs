//! GeckoLib 格式的模型（openspec 变更 warbornrenewed-mod，规格 mod-geo-models）。
//!
//! 模型、动画、贴图放在模组自己的资源里；骨头怎么摆由模组算（[`geo::Pose`]、[`geo::Anim`]），
//! 画的时候交给 [`WorldGraphics::geo_model`](super::render::WorldGraphics::geo_model)。用到才读。

pub use geo::{Anim, AnimSet, Bone, Cube, Model, Pose, Vertex};
/// 动画控制器（GeckoLib `AnimationController`）：一个模型几个一起跑。
pub use geo::{Controller, Event, Loop, Play, Rigged, Stage, State, Transition, What};

use std::sync::{Arc, OnceLock};

/// 读好的模型和动画。
#[derive(Clone)]
pub struct GeoData {
    pub model: Arc<Model>,
    /// 没有动画文件、动画读不了时是空的。
    pub anims: Arc<AnimSet>,
}

struct Inner {
    model: String,
    animation: Option<String>,
    texture: String,
    data: OnceLock<Option<GeoData>>,
}

/// 一个模型的句柄：克隆出来的是同一个。
#[derive(Clone)]
pub struct GeoModel(Arc<Inner>);

impl GeoModel {
    /// 三个都是带命名空间的资源路径，如 `mymod:geo/hat.json`、`mymod:textures/armor/hat.png`。
    pub fn new(model: &str, animation: Option<&str>, texture: &str) -> Self {
        Self(Arc::new(Inner { model: model.into(), animation: animation.map(Into::into), texture: texture.into(), data: OnceLock::new() }))
    }

    pub fn texture(&self) -> &str {
        &self.0.texture
    }

    /// 同样的三个文件是同一个名字（客户端按它存显存里的那份）。
    pub fn name(&self) -> String {
        format!("mod:{}|{}|{}", self.0.model, self.0.animation.as_deref().unwrap_or(""), self.0.texture)
    }

    /// 模型和动画；第一次问的时候读，读不了写一条错误，以后都是 None。
    pub fn data(&self) -> Option<&GeoData> {
        self.0.data.get_or_init(|| self.load(modjar::get())).as_ref()
    }

    /// 从 `jars` 里读。
    pub fn load(&self, jars: &modjar::Jars) -> Option<GeoData> {
        let read = |id: &str| {
            let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
            jars.read(ns, &format!("assets/{ns}/{path}")).ok_or_else(|| "没有这个文件".to_owned())
        };
        let fail = |id: &str, e: String| crate::warn(format!("GeckoLib 模型 {id} 读不了：{e}"));
        let model = read(&self.0.model).and_then(|b| Model::parse(&b)).map(Arc::new).map_err(|e| fail(&self.0.model, e)).ok()?;
        let anims = self.0.animation.as_deref().and_then(|id| read(id).and_then(|b| AnimSet::parse(&b, &model)).map_err(|e| fail(id, e)).ok());
        Some(GeoData { model, anims: Arc::new(anims.unwrap_or_default()) })
    }
}
