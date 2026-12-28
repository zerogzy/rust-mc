//! 模组让客户端当场做的几件小事（openspec 变更 effortless-mod）：聊天栏加一行、快捷栏上方的字、放一声、挥手。
//! 照原版模组直接调 `Minecraft` 上的方法；这里排队，客户端每帧执行。

use super::event::{ClientBus, ClientEvents};
use crate::{Identifier, Registrar};
use sim::hooks::command::Text;
use std::sync::{Arc, Mutex, PoisonError};

/// 排着队的一件。
#[derive(Clone, Debug, PartialEq)]
pub enum ClientAction {
    Chat(Text),
    Overlay(Text),
    /// `category` 照 26.3 `SoundSource` 的名字（`block`、`player`……），`name` 是声音事件；没有 `pos` 的不分远近。
    Sound { category: &'static str, name: String, pos: Option<crate::DVec3>, volume: f32, pitch: f32 },
    Swing,
    /// 一直响着的声音，每刻报一次，不报就停；没有 `pos` 的不分远近。
    HoldSound { category: &'static str, name: String, pos: Option<crate::DVec3>, volume: f32, pitch: f32 },
    /// 模组自己放的声音。
    Stream(StreamCmd),
    Particle { id: Identifier, pos: crate::DVec3, vel: crate::DVec3 },
}

/// 模组自己放的声音在哪、多大（照 `AbstractTickableSoundInstance` 的那几样）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamAt {
    /// 没有的不分远近。
    pub pos: Option<crate::DVec3>,
    pub volume: f32,
    /// 多远就听不见（格，线性衰减）。
    pub attenuation: f32,
}

/// 模组自己放的声音（照 `SoundEngine.play` 配上自己的 `AudioStream`）。`key` 是模组起的编号，同编号的是同一个。
#[derive(Clone, Debug, PartialEq)]
pub enum StreamCmd {
    /// 放一段 mp3，在后台解码，解好就响。
    Mp3 { category: &'static str, key: u64, bytes: std::sync::Arc<Vec<u8>>, looping: bool, at: StreamAt },
    /// 往后面接样本（单声道，-1 到 1）；没在放就从头起。
    Samples { category: &'static str, key: u64, rate: u32, samples: Vec<f32>, at: StreamAt },
    Move { key: u64, at: StreamAt },
    Stop { key: u64 },
}

/// 句柄，[`ClientActionsRegistrar::client_actions`] 给的。克隆出来的是同一个队列。
#[derive(Clone, Default)]
pub struct ClientActions(Arc<Mutex<Vec<ClientAction>>>);

impl ClientActions {
    /// 聊天栏加一行，只有自己看得见（照 `ChatComponent.addMessage`）。
    pub fn chat(&self, t: Text) {
        self.push(ClientAction::Chat(t));
    }

    /// 快捷栏上方的一行字，显示 60 刻（照 `Gui.setOverlayMessage`）；空的是清掉。
    pub fn overlay_message(&self, t: Text) {
        self.push(ClientAction::Overlay(t));
    }

    /// 放一声，只有自己听得见（照 `Level.playLocalSound`）。
    pub fn play_sound(&self, category: &'static str, name: impl Into<String>, pos: Option<crate::DVec3>, volume: f32, pitch: f32) {
        self.push(ClientAction::Sound { category, name: name.into(), pos, volume, pitch });
    }

    /// 一直响着的声音（照 `AbstractTickableSoundInstance`）：每客户端刻调一次，哪一刻不调就停。不分远近，只有自己听得见。
    pub fn hold_sound(&self, category: &'static str, name: impl Into<String>, volume: f32, pitch: f32) {
        self.push(ClientAction::HoldSound { category, name: name.into(), pos: None, volume, pitch });
    }

    /// 同 [`hold_sound`](Self::hold_sound)，响在 `pos`；同一个名字、不同的地方各响各的。
    pub fn hold_sound_at(&self, category: &'static str, name: impl Into<String>, pos: crate::DVec3, volume: f32, pitch: f32) {
        self.push(ClientAction::HoldSound { category, name: name.into(), pos: Some(pos), volume, pitch });
    }

    /// 放、挪、停模组自己的声音，见 [`StreamCmd`]。换世界时全停。
    pub fn stream(&self, c: StreamCmd) {
        self.push(ClientAction::Stream(c));
    }

    /// 冒一个粒子，只有自己看得见（照 `Level.addParticle`）；`vel` 是给它的速度参数。
    pub fn add_particle(&self, id: Identifier, pos: crate::DVec3, vel: crate::DVec3) {
        self.push(ClientAction::Particle { id, pos, vel });
    }

    /// 主手挥一下（照 `LivingEntity.swing`，只有动画）。
    pub fn swing(&self) {
        self.push(ClientAction::Swing);
    }

    fn push(&self, a: ClientAction) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(a);
    }

    /// 客户端用：排着的，取走。
    pub fn take(&self) -> Vec<ClientAction> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// 给 [`Registrar`] 加上拿句柄的方法。
pub trait ClientActionsRegistrar {
    fn client_actions(&mut self) -> ClientActions;
}

impl ClientActionsRegistrar for Registrar<'_> {
    fn client_actions(&mut self) -> ClientActions {
        // 总线和界面队列同一个地方放
        let _ = self.screens();
        self.ext::<ClientBus>().actions.clone()
    }
}
