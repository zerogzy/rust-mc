//! 客户端这一侧：服务端发来的屏幕、口袋电脑亮不亮、声音；终端界面，拿在手上的画面，物品的模型。

pub mod font;
pub mod hand;
pub mod keys;
pub mod screen;

use computer::Out;
use modapi::client::actions::{ClientActions, ClientActionsRegistrar, StreamCmd};
use modapi::client::event::{ClientEvents, UiTest};
use modapi::client::item_model::{ItemLook, ItemModel, ItemModelRegistrar, ModelPart};
use modapi::client::map_like::MapLikeRegistrar;
use modapi::client::screen::Screens;
use modapi::client::texture::TextureRegistrar;
use modapi::{Payload, Prio, Registrar, Stack};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use crate::blocks::Items;
use crate::host::item_state;
use crate::net::{Ask, Tell};
use screen::TermScreen;

/// `DfpwmStream` 的采样率。
const RATE: u32 = 48_000;

#[derive(Default)]
struct State {
    ask: Option<Payload<Ask>>,
    /// 看得到的屏幕：开着的、手上拿着的。
    screens: HashMap<u32, Arc<Out>>,
    /// 身上的口袋电脑的样子。
    looks: Vec<(u32, u8)>,
    /// 没到齐的 mp3。
    parts: HashMap<u64, Vec<u8>>,
    open: Option<u32>,
}

#[derive(Clone)]
pub struct App {
    state: Arc<Mutex<State>>,
    screens: Screens,
    actions: ClientActions,
}

impl App {
    pub fn new(r: &mut Registrar) -> Self {
        Self { state: Arc::default(), screens: r.screens(), actions: r.client_actions() }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn screens(&self) -> &Screens {
        &self.screens
    }

    pub fn ask(&self, a: Ask) {
        if let Some(p) = &self.lock().ask {
            p.send_to_server(a);
        }
    }

    /// `id` 号现在的屏幕；没发来过是 None。
    pub fn screen(&self, id: u32) -> Option<Arc<Out>> {
        self.lock().screens.get(&id).cloned()
    }

    /// 界面关掉了。服务端让关的、换成另一台的不用说。
    fn closed(&self, id: u32) {
        let mine = self.lock().open.take_if(|o| *o == id).is_some();
        if mine {
            self.ask(Ask::Close);
        }
    }

    /// 服务端说的。
    pub fn tell(&self, t: Tell) {
        let mut s = self.lock();
        match t {
            Tell::Open { id, pocket } => {
                s.open = Some(id);
                // 上次（也许是另一个世界的同一个编号）留下的不要，服务端开界面时会重发
                s.screens.remove(&id);
                drop(s);
                self.screens.open(Box::new(TermScreen::new(self.clone(), id, pocket)));
            }
            Tell::Close => {
                if s.open.take().is_some() {
                    drop(s);
                    self.screens.close();
                }
            }
            Tell::Screen(d) => {
                s.screens.insert(d.id, Arc::new(d.out));
            }
            Tell::Looks(l) => s.looks = l,
            Tell::Mp3 { key, looping, last, at, bytes } => {
                let all = s.parts.entry(key).or_default();
                all.extend(bytes);
                if last {
                    let bytes = Arc::new(s.parts.remove(&key).unwrap_or_default());
                    self.actions.stream(StreamCmd::Mp3 { category: "master", key, bytes, looping, at });
                }
            }
            Tell::Pcm { key, at, samples } => {
                let samples = samples.iter().map(|&x| x as f32 / 128.0).collect();
                self.actions.stream(StreamCmd::Samples { category: "record", key, rate: RATE, samples, at });
            }
            Tell::Move { key, at } => self.actions.stream(StreamCmd::Move { key, at }),
            Tell::Stop { key } => {
                s.parts.remove(&key);
                self.actions.stream(StreamCmd::Stop { key });
            }
        }
    }

    pub fn register(&self, r: &mut Registrar, ask: Payload<Ask>, items: Items) {
        self.lock().ask = Some(ask.clone());
        r.register_dynamic_textures(font::texture);
        r.register_item_model(items.pocket, PocketModel(self.clone()));
        r.register_map_like(items.pocket, hand::PocketPicture { app: self.clone(), tex: OnceLock::new() });
        r.on_client::<UiTest>(Prio::Normal, move |ev| {
            if ev.mod_id == crate::MOD.id {
                crate::views::ON.store(true, std::sync::atomic::Ordering::Relaxed);
                ask.send_to_server(Ask::Test(ev.what.to_owned()));
            }
        });
    }
}

/// 口袋电脑的模型：关着、开着、光标在闪（`computercraft:state`）。
struct PocketModel(App);

impl ItemModel for PocketModel {
    fn models(&self) -> Vec<String> {
        ["", "_on", "_blinking"].map(|n| format!("computercraft:item/pocket_computer_advanced{n}")).into()
    }

    /// 自己身上的照服务端说的；别人手里的只知道开没开。
    fn look(&self, s: &Stack, _: bool) -> ItemLook {
        let (id, on) = item_state(s);
        let known = id.and_then(|id| self.0.lock().looks.iter().find(|l| l.0 == id).map(|l| l.1));
        let model = known.unwrap_or(on as u8).min(2) as usize;
        // 第三层是灯，没装升级时是 Colour.BLACK
        ItemLook { parts: vec![ModelPart::new(model, [0xFF_FFFF; 2])], tints: vec![0x11_1111], ..Default::default() }
    }
}
