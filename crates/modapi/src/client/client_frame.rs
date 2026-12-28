//! 世界里每帧、镜头、快捷栏的事件（openspec 变更 pointblank-mod，规格 mod-client-frame）。

use super::LocalPlayer;
use super::event::ClientEvent;
use crate::player::{DynBlocks, Keys, Player};
use crate::{BlockEntity, BlockId, DVec3, IVec3, PlayerItems};
use sim::mob::Mob;

/// 镜头的角度（照 NeoForge `ViewportEvent.ComputeCameraAngles`）：度，一开始是引擎算好的。只歪镜头，不改玩家的朝向。
pub struct CameraAngles<'a> {
    pub player: &'a dyn LocalPlayer,
    pub partial_tick: f32,
    pub first_person: bool,
    pub pitch: f32,
    pub yaw: f32,
    pub roll: f32,
}
/// 订阅用的名字：`r.on_client::<ComputeCameraAngles>(…)`。
pub struct ComputeCameraAngles;
impl ClientEvent for ComputeCameraAngles {
    type Of<'a> = CameraAngles<'a>;
}

/// 鼠标转视角之前（照 NeoForge `CalculatePlayerTurnEvent`）。
pub struct PlayerTurn {
    /// 选项里的灵敏度（0 到 1）。
    pub mouse_sensitivity: f64,
}
/// 订阅用的名字：`r.on_client::<CalculatePlayerTurn>(…)`。
pub struct CalculatePlayerTurn;
impl ClientEvent for CalculatePlayerTurn {
    type Of<'a> = PlayerTurn;
}

/// 最终的视野：引擎把水里、跑动、开镜的缩放都乘完以后（原版模组 Mixin 改 `GameRenderer.getFov` 的返回值）。
pub struct FinalFov {
    pub first_person: bool,
    /// 度。
    pub fov: f32,
}
/// 订阅用的名字：`r.on_client::<ModifyFinalFov>(…)`。
pub struct ModifyFinalFov;
impl ClientEvent for ModifyFinalFov {
    type Of<'a> = FinalFov;
}

/// 快捷栏上要做的事。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotbarInput {
    /// 换到第几格（数字键）。
    Slot(usize),
    /// 滚了一格：1 往后、−1 往前。
    Scroll(i32),
    /// 主手副手对调。
    SwapHands,
}
/// 按数字键、滚滚轮、按换手键，引擎还没做（照 `InputEvent.Key`、`MouseScrollingEvent` 取消按键的写法）。
pub struct Hotbar<'a> {
    pub input: HotbarInput,
    pub player: &'a dyn LocalPlayer,
    /// 选中的那格。
    pub selected: usize,
    cancelled: bool,
}
impl<'a> Hotbar<'a> {
    pub fn new(input: HotbarInput, player: &'a dyn LocalPlayer, selected: usize) -> Self {
        Self { input, player, selected, cancelled: false }
    }
    /// 引擎不做，模组自己用 [`FrameAccess::select_slot`]、[`FrameAccess::swap_hands`] 做。
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }
}
/// 订阅用的名字：`r.on_client::<HotbarTriggered>(…)`。
pub struct HotbarTriggered;
impl ClientEvent for HotbarTriggered {
    type Of<'a> = Hotbar<'a>;
    fn cancelled(ev: &Hotbar<'_>) -> bool {
        ev.cancelled
    }
}

/// 准星怎么画（原版模组取消 `VanillaGuiLayers.CROSSHAIR` 再自己画）。
pub struct Crosshair<'a> {
    pub player: &'a dyn LocalPlayer,
    pub screen_open: bool,
    /// 真 = 不画。
    pub hidden: bool,
    /// 画成张开的四段，张开多少（0 起，一格是几个界面像素）；None = 原版的十字。
    pub spread: Option<f32>,
}
/// 订阅用的名字：`r.on_client::<RenderCrosshair>(…)`。
pub struct RenderCrosshair;
impl ClientEvent for RenderCrosshair {
    type Of<'a> = Crosshair<'a>;
}

/// 这一帧里走完的一刻。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ticked {
    /// 这一刻起跳了。
    pub jumped: bool,
    /// 走完时在疾跑。
    pub sprinting: bool,
}

/// 每帧能看、能做的。
pub trait FrameAccess {
    fn player(&self) -> &Player;
    fn items(&self) -> PlayerItems;
    fn blocks(&self) -> DynBlocks<'_>;
    /// 画面上的生物（联机时是服务器发来的样子）。
    fn mobs(&self) -> &[Mob];
    /// 画面上活着、不旁观的别的玩家：实体编号和样子。
    fn others(&self) -> Vec<(u32, &Player)>;
    /// 骑着的那只。
    fn vehicle(&self) -> Option<u32>;
    /// `from` 周围 `reach` 格里、方块状态是 `wanted` 认的方块实体在哪。
    fn block_entities(&self, from: DVec3, reach: f64, wanted: &dyn Fn(BlockId) -> bool) -> Vec<(IVec3, BlockId)>;
    fn block_entity(&self, p: IVec3) -> Option<&BlockEntity>;
    /// 转玩家的朝向（度）。
    fn set_rotation(&mut self, x_rot: f32, y_rot: f32);
    /// 这一刻不许疾跑；要一直不许就每帧都调。
    fn prevent_sprint(&mut self);
    /// 当场换到快捷栏第几格。
    fn select_slot(&mut self, slot: usize);
    /// 当场对调主手副手。
    fn swap_hands(&mut self);
    /// 当成按了一下使用键（取消过 [`InteractionKeyMappingTriggered`](super::input::InteractionKeyMappingTriggered) 的模组用）。
    fn press_use(&mut self);
    /// 攻击键、使用键都当没按着。
    fn release_attack_and_use(&mut self);
    /// 把刚发出的、登记成收到就处理的消息现在就送到服务端；单人时回来的消息在返回之前已经交给客户端的处理器。
    fn send_now(&mut self);
}

/// 世界里每帧一次：输入和这一帧的几刻都走完以后、摆镜头之前。暂停、世界还没加载好时不发。
pub struct ClientFrame<'a> {
    /// 离上一帧多久（秒）。
    pub dt: f64,
    pub partial_tick: f32,
    pub first_person: bool,
    /// 真按着的移动键。
    pub keys: Keys,
    /// 按下时被取消掉的攻击键、使用键还按着没有。
    pub held: [bool; 2],
    /// 画面上的眼睛。
    pub eye: DVec3,
    /// 画面上的生物是服务端第几刻的样子（带小数）。
    pub seen_tick: f64,
    /// 这一帧走完了几刻。
    pub ticks: &'a [Ticked],
    pub level: &'a mut dyn FrameAccess,
}
/// 订阅用的名字：`r.on_client::<ClientFrameEvent>(…)`。
pub struct ClientFrameEvent;
impl ClientEvent for ClientFrameEvent {
    type Of<'a> = ClientFrame<'a>;
}
