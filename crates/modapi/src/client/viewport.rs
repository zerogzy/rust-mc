//! 视野和整屏效果（openspec 变更 warbornrenewed-mod D3，规格 mod-client-frame）。

use super::LocalPlayer;
use super::event::ClientEvent;
use crate::{Hooks, Registrar};

/// 算视野（照 NeoForge `ViewportEvent.ComputeFov`）。每帧触发一次，暂停时也触发。
pub struct Fov<'a> {
    pub player: &'a dyn LocalPlayer,
    pub partial_tick: f32,
    /// 度，一开始是选项里的视野；水里、跑动、开镜的缩放在处理器之后再乘。
    pub fov: f32,
}

/// 订阅用的名字：`r.on_client::<ComputeFov>(…)`。
pub struct ComputeFov;
impl ClientEvent for ComputeFov {
    type Of<'a> = Fov<'a>;
}

/// 每帧问开不开：0 不开，1～7 是第几种，着色器从 `frame.env[11].w` 的第 8～10 位读到它。
pub type Pick = Box<dyn Fn(&dyn LocalPlayer) -> u32 + Send + Sync>;

/// 一个整屏效果：引擎的 WGSL 光影模块（`shaders/` 里的写法），在整张画面算完以后、准星和选中框之前跑。
pub struct ScreenEffect {
    pub id: String,
    pub wgsl: &'static str,
    pub pick: Pick,
}

/// 最多登记几个（着色器标志位里给了 3 位）。
pub const MAX_EFFECTS: usize = 8;

/// 登记的全部。
#[derive(Default)]
pub struct ScreenEffects(Vec<ScreenEffect>);

impl ScreenEffects {
    pub fn of(hooks: &Hooks) -> &[ScreenEffect] {
        hooks.ext::<Self>().map_or(&[], |s| &s.0)
    }

    /// 这一帧跑哪个、第几种。登记在前的先问，同一帧只跑一个。
    pub fn pick(hooks: &Hooks, player: &dyn LocalPlayer) -> Option<(usize, u32)> {
        Self::of(hooks).iter().enumerate().find_map(|(i, e)| Some((i, (e.pick)(player).min(7))).filter(|p| p.1 != 0))
    }
}

/// 给 [`Registrar`] 加上登记的方法。
pub trait ViewportRegistrar {
    /// 登记一个整屏效果；id 重复、超过 [`MAX_EFFECTS`] 个时启动失败。
    fn register_screen_effect(&mut self, id: &str, wgsl: &'static str, pick: impl Fn(&dyn LocalPlayer) -> u32 + Send + Sync + 'static);
}

impl ViewportRegistrar for Registrar<'_> {
    fn register_screen_effect(&mut self, id: &str, wgsl: &'static str, pick: impl Fn(&dyn LocalPlayer) -> u32 + Send + Sync + 'static) {
        let m = self.mod_id();
        let list = &mut self.ext::<ScreenEffects>().0;
        let bad = if list.iter().any(|e| e.id == id) {
            Some(format!("模组 {m}：整屏效果 {id} 登记了两次"))
        } else if list.len() == MAX_EFFECTS {
            Some(format!("模组 {m}：整屏效果 {id} 登记不下了，最多 {MAX_EFFECTS} 个"))
        } else {
            None
        };
        match bad {
            Some(e) => self.error(e),
            None => list.push(ScreenEffect { id: id.to_owned(), wgsl, pick: Box::new(pick) }),
        }
    }
}
