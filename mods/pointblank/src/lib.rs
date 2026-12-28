//! Point Blank 2.2.0 的枪（只自己用，不能发布）：61 把枪、55 种配件、22 种弹药，改枪界面和武器打印机
//! （openspec 变更 pointblank-mod，`specs/pointblank`）。
//!
//! 状态机、动作、画面在客户端（[`client`]）；该打、该装的时候发一个 [`net::Ask`]，服务端（[`act`]、[`shoot`]）查了再结算，
//! 把看得见、听得见的回给客户端（[`net::Tell`]）。

/// 自带的贴图、模型、声音、文字、配方。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

pub mod act;
pub mod bench;
pub mod client;
pub mod data;
pub mod items;
pub mod net;
pub mod shoot;
pub mod stack;
mod table;
#[cfg(test)]
mod testkit;
mod views;

use modapi::client::geo_model as geo;

use modapi::{ModDef, Registrar};

/// 放背上、腰上要有饰品栏；没装就少那两格，别的照常。
pub static MOD: ModDef = ModDef { id: "pointblank", deps: &[], init };

fn init(r: &mut Registrar) {
    setup(r);
}

/// 登记全部，返回两侧的句柄（测试台也用）。
pub fn setup(r: &mut Registrar) -> (act::Host, modapi::Payload<net::Ask>, client::app::Shared) {
    let app = client::app::Shared::new(r);
    let to = app.clone();
    let (host, ask) = act::register(r, move |t| to.tell(t));
    let items = items::register(r, host.clone());
    app.register(r, ask.clone(), &items);
    (host, ask, app)
}

/// 自带的一个文件。
pub(crate) fn file(path: &str) -> Option<&'static [u8]> {
    static MAP: std::sync::LazyLock<std::collections::HashMap<&str, &[u8]>> = std::sync::LazyLock::new(|| RESOURCES.iter().copied().collect());
    MAP.get(path).copied()
}
