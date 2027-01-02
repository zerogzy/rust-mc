//! 模组消息在网络上怎么走（openspec 变更 mod-payloads）：模组在 `sim::hooks` 里登记的，
//! 登记成 `custom_payload` 的通道。两端各建一份，进服时协商；单进程的内存连接不用它。

use crate::action::Creative;
use crate::stack;
use crate::sync::inventory::MAX_EXTRA;
use game::menu::{UiAct, UiOut};
use protocol::codec::of;
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{
    AnyPacket, AnyPayload, ByteReader, CodecError, ConnectionHandle, CustomPacketPayload, FriendlyByteBuf, NetworkRegistry, PacketFlow, PayloadContext, RegisterPayloadHandlersEvent,
    StreamCodec,
};
use serde::{Deserialize, Serialize};
use sim::hooks::{Hooks, PayloadFlow, PayloadValue};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

pub(crate) mod split;

/// 界面的动作最多多少字节（openspec 变更 net-screens D2）。
const MAX_UI: usize = 32 << 10;
/// 客户端最多记多少个服务器发来的语言键、声音名。
const MAX_WORDS: usize = 4096;

/// 界面的动作：整个写成 JSON。
struct UiPayload(UiAct);

impl CustomPacketPayload for UiPayload {
    const ID: &'static str = "rmc:ui_act";
}

/// 创造模式的鼠标上换成什么（[`UiAct::CreativeCarried`]）。
struct CarriedPayload(ItemStack);

impl CustomPacketPayload for CarriedPayload {
    const ID: &'static str = "rmc:creative_carried";
}

/// 动作办完，要界面一侧做的。
struct OutPayload(Vec<UiOut>);

impl CustomPacketPayload for OutPayload {
    const ID: &'static str = "rmc:ui_out";
}

/// 模组加的格子各自藏不藏起来，照格子表的次序。
struct HiddenPayload(Vec<bool>);

impl CustomPacketPayload for HiddenPayload {
    const ID: &'static str = "rmc:extra_hidden";
}

/// 对着生物的菜单多发的数据（`EntityMenu::extra`）：哪个容器，内容。
struct MenuExtraPayload(i32, Vec<u8>);

impl CustomPacketPayload for MenuExtraPayload {
    const ID: &'static str = "rmc:menu_extra";
}

/// 引擎自己发给客户端的，由客户端写进它的副本。
pub enum Down {
    Out(Vec<UiOut>),
    Hidden(Vec<bool>),
    MenuExtra(i32, Vec<u8>),
}

/// 收到的一条，和动作排在一条队里办。
pub(crate) enum Got {
    /// 模组的：第几种，内容。
    Mod(usize, PayloadValue),
    Ui(UiAct),
    Creative(Creative),
}

/// 收包时处理器拿到的对象：先记下来，和别的包按到的先后排。
#[derive(Default)]
pub(crate) struct Inlet(pub Vec<Inbound>);

pub(crate) enum Inbound {
    Event(protocol::ServerEvent),
    Payload(ConnectionHandle, Got),
}

/// 服务端的登记表。
pub fn registry(hooks: &Hooks) -> Result<Arc<NetworkRegistry>, String> {
    NetworkRegistry::setup(|e| register(e, hooks)).map_err(|e| e.0)
}

/// 客户端的登记表：收到的当场交给模组的处理器，引擎自己的交给 `down`。
pub fn client_registry(hooks: &Arc<Hooks>, down: impl Fn(Down, &mut PayloadContext) + Clone + Send + Sync + 'static) -> Result<Arc<NetworkRegistry>, String> {
    let done = NetworkRegistry::setup_client(
        |e| register(e, hooks),
        |e| {
            let (hidden, extra) = (down.clone(), down.clone());
            if hooks.payload_types().iter().any(|t| t.split) {
                split::receive(e, hooks.clone());
            }
            e.register(move |p: &OutPayload, ctx| down(Down::Out(p.0.clone()), ctx));
            e.register(move |p: &HiddenPayload, ctx| hidden(Down::Hidden(p.0.clone()), ctx));
            e.register(move |p: &MenuExtraPayload, ctx| extra(Down::MenuExtra(p.0, p.1.clone()), ctx));
            for (kind, t) in hooks.payload_types().iter().enumerate().filter(|(_, t)| t.flow.to_client()) {
                let hooks = hooks.clone();
                e.register_raw(t.name.as_str(), Arc::new(move |v, _| hooks.handle_client_payload(kind, v)));
            }
        },
    );
    done.map_err(|e| e.0)
}

fn register(e: &mut RegisterPayloadHandlersEvent, hooks: &Hooks) {
    if hooks.payload_types().iter().any(|t| t.split) {
        split::register(e);
    }
    e.registrar("rmc", "1")
        .optional()
        .play_to_server(of(write_ui, read_ui), |p: &UiPayload, ctx| put(ctx, Got::Ui(p.0.clone())))
        .play_to_server(of(|o, p: &CarriedPayload| ITEM_STACK.encode(o, &p.0), |i| ITEM_STACK.decode(i).map(CarriedPayload)), |p: &CarriedPayload, ctx| {
            put(ctx, Got::Creative(Creative { slot: None, item: p.0.clone() }))
        })
        .play_to_client(of(write_out, read_out))
        .play_to_client(of(
            |o, p: &MenuExtraPayload| {
                o.write_var_int(p.0);
                o.write_bytes(&p.1);
                Ok(())
            },
            |i| {
                let id = i.read_var_int()?;
                Ok(MenuExtraPayload(id, i.read_bytes(i.remaining())?.to_vec()))
            },
        ))
        .play_to_client(of(
            |o, p: &HiddenPayload| {
                o.write_var_int(p.0.len() as i32);
                p.0.iter().for_each(|h| o.write_bool(*h));
                Ok(())
            },
            |i| {
                let n = i.read_var_int()?;
                if !(0..=MAX_EXTRA as i32).contains(&n) {
                    return Err(CodecError(format!("模组加的格子有 {n} 个，最多 {MAX_EXTRA}")));
                }
                (0..n).map(|_| i.read_bool()).collect::<Result<_, _>>().map(HiddenPayload)
            },
        ));
    // 编解码在 `Hooks` 里，登记表比它活得久，所以各拿一份 `Arc`
    for (kind, t) in hooks.payload_types().iter().enumerate() {
        let mut r = e.registrar(t.name.namespace(), &t.version);
        if t.optional {
            r = r.optional();
        }
        let flow = match t.flow {
            PayloadFlow::ToServer => Some(PacketFlow::Serverbound),
            PayloadFlow::ToClient => Some(PacketFlow::Clientbound),
            PayloadFlow::Both => None,
        };
        let (encode, decode) = (t.encode.clone(), t.decode.clone());
        let on_server = t.flow.to_server().then(|| Arc::new(move |v: &AnyPacket, ctx: &mut protocol::PayloadContext| put(ctx, Got::Mod(kind, v.clone()))) as protocol::HandlerFn);
        r.play_raw(t.name.as_str(), flow, move |v| encode(v).map_err(CodecError), move |d| decode(d).map_err(CodecError), on_server);
    }
}

fn put(ctx: &mut protocol::PayloadContext, got: Got) {
    let from = ctx.connection().clone();
    if let Some(inlet) = ctx.host::<Inlet>() {
        inlet.0.push(Inbound::Payload(from, got));
    }
}

/// 发一条模组消息。对端没有这一种（可选的）时不发。
pub fn send(connection: &ConnectionHandle, hooks: &Hooks, kind: usize, value: PayloadValue) {
    if let Some(t) = hooks.payload_types().get(kind) {
        let _ = connection.send_payloads_filtered(vec![AnyPayload::raw(t.name.as_str(), value)]);
    }
}

/// 客户端：把界面的动作报给服务器。
pub fn send_ui(connection: &ConnectionHandle, act: UiAct) {
    let _ = match act {
        UiAct::CreativeCarried(s) => {
            let mut msg = AnyPayload::new(CarriedPayload(s.as_ref().map_or(ItemStack::EMPTY, stack::write)));
            if connection.encode_payload(&mut msg).is_err() {
                return;
            }
            connection.send_payloads_filtered(vec![msg])
        }
        act => connection.send_payloads_filtered(UiPayload(act)),
    };
}


pub(crate) fn send_out(connection: &ConnectionHandle, out: Vec<UiOut>) {
    let _ = connection.send_payloads_filtered(OutPayload(out));
}

pub(crate) fn send_hidden(connection: &ConnectionHandle, hidden: Vec<bool>) {
    let _ = connection.send_payloads_filtered(HiddenPayload(hidden));
}

pub(crate) fn send_menu_extra(connection: &ConnectionHandle, container: i32, data: Vec<u8>) {
    let _ = connection.send_payloads_filtered(MenuExtraPayload(container, data));
}

fn write_ui(o: &mut FriendlyByteBuf, p: &UiPayload) -> Result<(), CodecError> {
    let json = serde_json::to_vec(&p.0).map_err(|e| CodecError(e.to_string()))?;
    if json.len() > MAX_UI {
        return Err(CodecError(format!("界面的动作有 {} 字节，最多 {MAX_UI}", json.len())));
    }
    o.write_bytes(&json);
    Ok(())
}

fn read_ui(i: &mut ByteReader) -> Result<UiPayload, CodecError> {
    let n = i.remaining();
    if n > MAX_UI {
        return Err(CodecError(format!("界面的动作有 {n} 字节，最多 {MAX_UI}")));
    }
    serde_json::from_slice(i.read_bytes(n)?).map(UiPayload).map_err(|e| CodecError(format!("界面的动作：{e}")))
}

/// [`UiOut`] 在网络上的样子。
#[derive(Serialize, Deserialize)]
enum Out {
    Sound(String, f32, bool),
    Ghost(u32),
    Say(String),
    Swing,
}

fn write_out(o: &mut FriendlyByteBuf, p: &OutPayload) -> Result<(), CodecError> {
    let list: Vec<Out> = p
        .0
        .iter()
        .map(|x| match x {
            UiOut::Sound { name, volume, vary } => Out::Sound(name.to_string(), *volume, *vary),
            UiOut::Ghost(id) => Out::Ghost(*id),
            UiOut::Say(k) => Out::Say(k.to_string()),
            UiOut::Swing => Out::Swing,
        })
        .collect();
    o.write_bytes(&serde_json::to_vec(&list).map_err(|e| CodecError(e.to_string()))?);
    Ok(())
}

fn read_out(i: &mut ByteReader) -> Result<OutPayload, CodecError> {
    let list: Vec<Out> = serde_json::from_slice(i.read_bytes(i.remaining())?).map_err(|e| CodecError(format!("界面的结果：{e}")))?;
    let one = |x| {
        Ok(match x {
            Out::Sound(name, volume, vary) => UiOut::Sound { name: word(name), volume, vary },
            Out::Ghost(id) => UiOut::Ghost(id),
            Out::Say(k) => UiOut::Say(word(k)),
            Out::Swing => UiOut::Swing,
        })
    };
    list.into_iter().map(one).collect::<Result<_, _>>().map(OutPayload)
}

/// `UiOut` 里的名字是 `'static` 的：见过的留着。服务器乱发也不会一直涨。
fn word(s: String) -> &'static str {
    static WORDS: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut words = WORDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = words.get(s.as_str()) {
        return w;
    }
    if words.len() >= MAX_WORDS {
        return "";
    }
    let w = Box::leak(s.into_boxed_str());
    words.insert(w);
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui_there_and_back(a: UiAct) -> Result<UiAct, CodecError> {
        let mut out = FriendlyByteBuf::new();
        write_ui(&mut out, &UiPayload(a))?;
        let bytes = out.into_vec();
        let mut input = ByteReader::new(&bytes);
        let back = read_ui(&mut input)?;
        assert_eq!(input.remaining(), 0, "读完了");
        Ok(back.0)
    }

    // net-screens / 界面动作由服务端结算（发过去的和点的一样）
    #[test]
    fn 界面的动作来回一样() {
        use game::ui::Do;
        use glam::IVec3;
        use sim::tech::logic::Instr;
        use sim::tech::mek::{Trans, io::GuiAct};
        let p = IVec3::new(-30_000_000, -64, 7);
        let all = [
            UiAct::Home(Do::IeMixer(p, true)),
            UiAct::Home(Do::IeSorterTag(p, 2, "给\"你\"\n§a".into())),
            UiAct::Home(Do::IeRs(p, 70_000, Some((3, -1)))),
            UiAct::Home(Do::IeCircuit(p, Some(Instr { op: 1, out: 2, ins: vec![3, 4] }), String::new())),
            UiAct::Home(Do::DerrickGrid(p, vec![(-1, 2), (24, 3)])),
            UiAct::Home(Do::Mek(p, GuiAct::Batch(None, 4))),
            UiAct::Home(Do::Mek(p, GuiAct::Side(Trans::Heat, 5, 2))),
            UiAct::Projector { off: true, settings: Default::default() },
            UiAct::CreativeClear,
            UiAct::View { creative: false, worn: true },
            UiAct::ClosePage,
        ];
        for a in all {
            let back = ui_there_and_back(a.clone()).unwrap_or_else(|e| panic!("{a:?}：{}", e.0));
            assert_eq!(format!("{back:?}"), format!("{a:?}"));
        }
        assert!(ui_there_and_back(UiAct::CreativeCarried(None)).is_err(), "物品另有一种消息");
    }

    // net-screens / 结果发回界面
    #[test]
    fn 界面的结果来回一样() {
        let all = vec![
            UiOut::Sound { name: "ui.button.click", volume: 0.5, vary: true },
            UiOut::Ghost(u32::MAX),
            UiOut::Say("某句提示"),
            UiOut::Swing,
        ];
        let mut out = FriendlyByteBuf::new();
        write_out(&mut out, &OutPayload(all.clone())).unwrap();
        let bytes = out.into_vec();
        assert_eq!(read_out(&mut ByteReader::new(&bytes)).unwrap().0, all);
    }
}
