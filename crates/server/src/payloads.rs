//! 模组消息在网络上怎么走（openspec 变更 mod-payloads）：模组在 `sim::hooks` 里登记的、引擎自己的枪和轻松建造的动作，
//! 一起登记成 `custom_payload` 的通道。两端各建一份，进服时协商；单进程的内存连接不用它。

use crate::building::{self, BuildAct, BuildPayload, RevertedPayload};
use crate::stack;
use crate::sync::cc::ScreenDown;
use crate::sync::inventory::MAX_EXTRA;
use game::effortless::Reverted;
use game::guns::GunAct;
use game::menu::{UiAct, UiOut};
use glam::DVec3;
use protocol::codec::of;
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{
    AnyPacket, AnyPayload, ByteReader, CodecError, Component, ConnectionHandle, CustomPacketPayload, FriendlyByteBuf, NetworkRegistry, PacketFlow, PayloadContext, RegisterPayloadHandlersEvent,
    StreamCodec,
};
use serde::{Deserialize, Serialize};
use sim::hooks::{Hooks, PayloadFlow, PayloadValue};
use sim::level::Level;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// 一次开火最多几发。现在最多的霰弹枪是 8 发。
const MAX_PELLETS: usize = 64;

/// 枪的动作（`pointblank:gun_act`）。
pub struct GunPayload(pub GunAct);

impl CustomPacketPayload for GunPayload {
    const ID: &'static str = "pointblank:gun_act";
}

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

/// CC 电脑的屏幕（openspec 变更 net-computers D2）。
struct ScreenPayload(ScreenDown);

impl CustomPacketPayload for ScreenPayload {
    const ID: &'static str = "rmc:cc_screen";
}

/// 引擎自己发给客户端的，由客户端写进它的副本。
pub enum Down {
    Screen(ScreenDown),
    Out(Vec<UiOut>),
    Hidden(Vec<bool>),
    /// 轻松建造撤销、重做的结果。
    Reverted(Reverted),
}

/// 收到的一条，和动作排在一条队里办。
pub(crate) enum Got {
    /// 模组的：第几种，内容。
    Mod(usize, PayloadValue),
    Gun(GunAct),
    Ui(UiAct),
    Build(BuildPayload),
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
            let (hidden, reverted, screen) = (down.clone(), down.clone(), down.clone());
            e.register(move |p: &ScreenPayload, ctx| screen(Down::Screen(p.0.clone()), ctx));
            e.register(move |p: &OutPayload, ctx| down(Down::Out(p.0.clone()), ctx));
            e.register(move |p: &HiddenPayload, ctx| hidden(Down::Hidden(p.0.clone()), ctx));
            e.register(move |p: &RevertedPayload, ctx| reverted(Down::Reverted(p.0.clone()), ctx));
            for (kind, t) in hooks.payload_types().iter().enumerate().filter(|(_, t)| t.flow.to_client()) {
                let hooks = hooks.clone();
                e.register_raw(t.name.as_str(), Arc::new(move |v, _| hooks.handle_client_payload(kind, v)));
            }
        },
    );
    done.map_err(|e| e.0)
}

fn register(e: &mut RegisterPayloadHandlersEvent, hooks: &Hooks) {
    // 没装枪的一端照样能连，只是开不了枪
    e.registrar("pointblank", "1").optional().play_to_server(of(write_gun, read_gun), |p: &GunPayload, ctx| put(ctx, Got::Gun(p.0.clone())));
    e.registrar("rmc", "1")
        .optional()
        .play_to_server(of(write_ui, read_ui), |p: &UiPayload, ctx| put(ctx, Got::Ui(p.0.clone())))
        .play_to_server(of(|o, p: &CarriedPayload| ITEM_STACK.encode(o, &p.0), |i| ITEM_STACK.decode(i).map(CarriedPayload)), |p: &CarriedPayload, ctx| match stack::read(&p.0) {
            Ok(r) => put(ctx, Got::Ui(UiAct::CreativeCarried(r.stack))),
            Err(e) => ctx.disconnect(Component::translatable_with("disconnect.genericReason", [e.0])),
        })
        .play_to_client(of(write_out, read_out))
        .play_to_client(of(|o, p: &ScreenPayload| p.0.write(o), |i| ScreenDown::read(i).map(ScreenPayload)))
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
    let building = e.registrar("effortless", "1").optional();
    building.play_to_server(of(building::write, building::read), |p: &BuildPayload, ctx| put(ctx, Got::Build(p.clone())));
    building.play_to_client(of(building::write_reverted, building::read_reverted));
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

/// 客户端：把枪的动作报给服务器。
pub fn send_gun(connection: &ConnectionHandle, act: GunAct) {
    let _ = connection.send_payloads_filtered(GunPayload(act));
}

/// 客户端：把界面的动作报给服务器。没有对应消息的（精妙背包的界面）不发。物品里面装的东西不带。
pub fn send_ui(connection: &ConnectionHandle, act: UiAct) {
    let _ = match act {
        UiAct::CreativeCarried(s) => connection.send_payloads_filtered(CarriedPayload(s.map_or(ItemStack::EMPTY, |s| stack::plain(&s)))),
        UiAct::Pack(_) => Ok(()),
        act => connection.send_payloads_filtered(UiPayload(act)),
    };
}

/// 同 [`send_ui`]，鼠标上的东西连里面装的一起带。
pub fn send_ui_from(connection: &ConnectionHandle, act: UiAct, lv: &Level) {
    match act {
        UiAct::CreativeCarried(Some(s)) => _ = connection.send_payloads_filtered(CarriedPayload(stack::write(&s, lv))),
        act => send_ui(connection, act),
    }
}

pub(crate) fn send_out(connection: &ConnectionHandle, out: Vec<UiOut>) {
    let _ = connection.send_payloads_filtered(OutPayload(out));
}

pub(crate) fn send_screen(connection: &ConnectionHandle, screen: ScreenDown) {
    let _ = connection.send_payloads_filtered(ScreenPayload(screen));
}

pub(crate) fn send_hidden(connection: &ConnectionHandle, hidden: Vec<bool>) {
    let _ = connection.send_payloads_filtered(HiddenPayload(hidden));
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

/// [`UiOut`] 在网络上的样子。换升级卡的结果只有精妙背包的界面有，它还不走网络。
#[derive(Serialize, Deserialize)]
enum Out {
    Sound(String, f32, bool),
    Ghost(u32),
    Say(String),
    /// 没寄成的原因；None = 寄成了。
    Mail(Option<String>),
    Swing,
    Switched(String, Vec<u8>),
}

fn write_out(o: &mut FriendlyByteBuf, p: &OutPayload) -> Result<(), CodecError> {
    let list: Vec<Out> = p
        .0
        .iter()
        .filter_map(|x| {
            Some(match x {
                UiOut::Sound { name, volume, vary } => Out::Sound(name.to_string(), *volume, *vary),
                UiOut::Ghost(id) => Out::Ghost(*id),
                UiOut::Say(k) => Out::Say(k.to_string()),
                UiOut::Mail(r) => Out::Mail(r.err().map(str::to_string)),
                UiOut::Swing => Out::Swing,
                UiOut::Switched(k, s) => Out::Switched(k.to_string(), stack::encode(&stack::plain(s))),
                UiOut::Upgrade(_) => return None,
            })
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
            Out::Mail(r) => UiOut::Mail(r.map_or(Ok(()), |k| Err(word(k)))),
            Out::Swing => UiOut::Swing,
            Out::Switched(k, s) => UiOut::Switched(word(k), stack::read_plain(&mut ByteReader::new(&s))?),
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

/// 客户端：把轻松建造的一批、撤销、重做报给服务器，带着现在的朝向。
pub fn send_build(connection: &ConnectionHandle, act: BuildAct, y_rot: f32, x_rot: f32) {
    let _ = connection.send_payloads_filtered(BuildPayload { y_rot, x_rot, act });
}

fn put_vec(o: &mut FriendlyByteBuf, v: DVec3) {
    v.to_array().into_iter().for_each(|x| o.write_double(x));
}

fn number(i: &mut ByteReader) -> Result<f64, CodecError> {
    let x = i.read_double()?;
    if x.is_finite() { Ok(x) } else { Err(CodecError::new("不是有限数")) }
}

fn vec(i: &mut ByteReader) -> Result<DVec3, CodecError> {
    Ok(DVec3::new(number(i)?, number(i)?, number(i)?))
}

fn write_gun(o: &mut FriendlyByteBuf, p: &GunPayload) -> Result<(), CodecError> {
    match &p.0 {
        GunAct::Fire { off, aiming, eye, muzzle, dirs, target, seen } => {
            o.write_byte(0);
            o.write_bool(*off);
            o.write_bool(*aiming);
            put_vec(o, *eye);
            put_vec(o, *muzzle);
            o.write_count(dirs.len())?;
            dirs.iter().for_each(|d| put_vec(o, *d));
            o.write_bool(target.is_some());
            if let Some(id) = target {
                o.write_int(*id as i32);
            }
            o.write_double(*seen);
        }
        GunAct::Load { off, count } => {
            o.write_byte(1);
            o.write_bool(*off);
            o.write_var_int(*count as i32);
        }
        GunAct::NextMode => o.write_byte(2),
        GunAct::NextScope => o.write_byte(3),
        GunAct::Throw { eye, dir } => {
            o.write_byte(4);
            put_vec(o, *eye);
            put_vec(o, *dir);
        }
        GunAct::Holster { slot } => {
            o.write_byte(5);
            o.write_var_int(*slot as i32);
        }
        GunAct::Hold { aiming, busy } => {
            o.write_byte(6);
            o.write_bool(*aiming);
            o.write_bool(*busy);
        }
    }
    Ok(())
}

fn read_gun(i: &mut ByteReader) -> Result<GunPayload, CodecError> {
    Ok(GunPayload(match i.read_byte()? {
        0 => {
            let (off, aiming, eye, muzzle) = (i.read_bool()?, i.read_bool()?, vec(i)?, vec(i)?);
            let n = i.read_count_max(MAX_PELLETS)?;
            let dirs = (0..n).map(|_| vec(i)).collect::<Result<_, _>>()?;
            let target = if i.read_bool()? { Some(i.read_int()? as u32) } else { None };
            GunAct::Fire { off, aiming, eye, muzzle, dirs, target, seen: number(i)? }
        }
        1 => GunAct::Load { off: i.read_bool()?, count: i.read_var_int()?.max(0) as u32 },
        2 => GunAct::NextMode,
        3 => GunAct::NextScope,
        4 => GunAct::Throw { eye: vec(i)?, dir: vec(i)? },
        5 => GunAct::Holster { slot: usize::try_from(i.read_var_int()?).map_err(|_| CodecError::new("格子是负的"))? },
        6 => GunAct::Hold { aiming: i.read_bool()?, busy: i.read_bool()? },
        n => return Err(CodecError(format!("没有编号是 {n} 的枪的动作"))),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fire(eye: DVec3, dirs: usize, seen: f64) -> GunAct {
        GunAct::Fire { off: true, aiming: false, eye, muzzle: DVec3::ONE, dirs: vec![DVec3::Z; dirs], target: Some(u32::MAX), seen }
    }

    fn there_and_back(a: GunAct) -> Result<GunAct, CodecError> {
        let mut out = FriendlyByteBuf::new();
        write_gun(&mut out, &GunPayload(a))?;
        let bytes = out.into_vec();
        let mut input = ByteReader::new(&bytes);
        let back = read_gun(&mut input)?;
        assert_eq!(input.remaining(), 0, "读完了");
        Ok(back.0)
    }

    // mod-payloads / 枪的动作走消息 / 联机开火（带着的画面时刻和客户端发的相同）
    #[test]
    fn 动作来回一样() {
        let all = [
            fire(DVec3::new(-1.5, 70.62, 3e7), 8, 1234.375),
            GunAct::Load { off: true, count: 30 },
            GunAct::NextMode,
            GunAct::NextScope,
            GunAct::Throw { eye: DVec3::X, dir: DVec3::Y },
            GunAct::Holster { slot: 2 },
            GunAct::Hold { aiming: true, busy: false },
        ];
        for a in all {
            let back = there_and_back(a.clone()).unwrap_or_else(|e| panic!("{a:?}：{}", e.0));
            assert_eq!(format!("{back:?}"), format!("{a:?}"));
        }
    }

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
        use game::menu::cc::CcInput;
        use game::ui::Do;
        use glam::IVec3;
        use sim::tech::logic::Instr;
        use sim::tech::mek::{Trans, io::GuiAct};
        let p = IVec3::new(-30_000_000, -64, 7);
        let all = [
            UiAct::Home(Do::Toggle(p)),
            UiAct::Home(Do::Mail(p, IVec3::ONE, "给\"你\"\n§a".into())),
            UiAct::Home(Do::Paint(p, vec![0, 255, 7])),
            UiAct::Home(Do::IeRs(p, 70_000, Some((3, -1)))),
            UiAct::Home(Do::IeCircuit(p, Some(Instr { op: 1, out: 2, ins: vec![3, 4] }), String::new())),
            UiAct::Home(Do::DerrickGrid(p, vec![(-1, 2), (24, 3)])),
            UiAct::Home(Do::Mek(p, GuiAct::Batch(None, 4))),
            UiAct::Home(Do::Mek(p, GuiAct::Side(Trans::Heat, 5, 2))),
            UiAct::GunPart { path: "/a".into(), at: None, shift: true },
            UiAct::GunPrint { pos: p, recipe: 9 },
            UiAct::Projector { off: true, settings: Default::default() },
            UiAct::CreativeClear,
            UiAct::View { creative: false, worn: true },
            UiAct::HotMerge(-999),
            UiAct::Cc { id: 3, input: CcInput::Paste(vec![1, 255]) },
            UiAct::Cc { id: u32::MAX, input: CcInput::Drag { button: 2, x: -1, y: i32::MAX } },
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
        let card = sim::item::Stack::named("diamond", 3).unwrap();
        let all = vec![
            UiOut::Sound { name: "ui.button.click", volume: 0.5, vary: true },
            UiOut::Ghost(u32::MAX),
            UiOut::Say("某句提示"),
            UiOut::Mail(Ok(())),
            UiOut::Mail(Err("")),
            UiOut::Swing,
            UiOut::Switched("某个键", card),
        ];
        let mut out = FriendlyByteBuf::new();
        write_out(&mut out, &OutPayload(all.clone())).unwrap();
        let bytes = out.into_vec();
        assert_eq!(read_out(&mut ByteReader::new(&bytes)).unwrap().0, all);
    }

    // mod-payloads / 枪的动作走消息（不是有限数的坐标、方向太多的断开）
    #[test]
    fn 不对的读不出来() {
        assert!(there_and_back(fire(DVec3::new(f64::NAN, 0.0, 0.0), 1, 0.0)).is_err());
        assert!(there_and_back(fire(DVec3::ZERO, 1, f64::INFINITY)).is_err());
        assert!(there_and_back(fire(DVec3::ZERO, MAX_PELLETS, 0.0)).is_ok());
        assert!(there_and_back(fire(DVec3::ZERO, MAX_PELLETS + 1, 0.0)).is_err());
    }
}
