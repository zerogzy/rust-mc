//! 对话框的副本（openspec 变更 net-dialogs-camera，design.md D2）。照 `ClientCommonPacketListenerImpl.handleShowDialog`、
//! `handleClearDialog`。界面在 `gui/menu/dialog.rs`，服务端的那一半在 `server/src/sync/dialog.rs`。

use protocol::Received;
use protocol::game::commands::{self as wire, ClientboundClearDialog, ClientboundDialogs, ClientboundShowDialog};
use server::sync::dialog::{read, replaced};
use sim::commands::dialog::{Dialog, Dialogs as Library};
use std::sync::Arc;

#[derive(Default)]
pub struct Dialogs {
    /// 服务端有的全部对话框和标签。
    pub library: Arc<Library>,
    /// 服务端叫打开的，None 是关掉；等 `App` 取走。
    pub asked: Vec<Option<Arc<Dialog>>>,
}

impl Dialogs {
    pub fn new(library: Library) -> Dialogs {
        Dialogs { library: Arc::new(library), asked: Vec::new() }
    }

    /// 是这一类的包就收下。
    pub fn packet(&mut self, p: &Received) -> bool {
        if let Some(p) = p.get::<ClientboundDialogs>() {
            self.library = Arc::new(replaced(p));
        } else if let Some(p) = p.get::<ClientboundShowDialog>() {
            let d = match &p.dialog {
                wire::Dialog::Registered(id) => self.library.get(id.as_str()).cloned().ok_or_else(|| format!("没有 {id}")),
                wire::Dialog::Inline(data) => read(data),
            };
            match d {
                Ok(d) => self.asked.push(Some(d)),
                Err(e) => eprintln!("服务器叫打开的对话框读不出来：{e}"),
            }
        } else if p.get::<ClientboundClearDialog>().is_some() {
            self.asked.push(None);
        } else {
            return false;
        }
        true
    }
}
