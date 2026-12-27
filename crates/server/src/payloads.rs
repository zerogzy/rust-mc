//! 模组消息在网络上怎么走（openspec 变更 mod-payloads）：模组在 `sim::hooks` 里登记的、引擎自己的枪和轻松建造的动作，
//! 一起登记成 `custom_payload` 的通道。两端各建一份，进服时协商；单进程的内存连接不用它。

use crate::building::{self, BuildAct, BuildPayload, RevertedPayload};
use game::effortless::Reverted;
use game::guns::GunAct;
use glam::DVec3;
use protocol::codec::of;
use protocol::{AnyPacket, AnyPayload, ByteReader, CodecError, ConnectionHandle, CustomPacketPayload, FriendlyByteBuf, NetworkRegistry, PacketFlow, RegisterPayloadHandlersEvent};
use sim::hooks::{Hooks, PayloadFlow, PayloadValue};
use std::sync::Arc;

/// 一次开火最多几发。现在最多的霰弹枪是 8 发。
const MAX_PELLETS: usize = 64;

/// 枪的动作（`pointblank:gun_act`）。
pub struct GunPayload(pub GunAct);

impl CustomPacketPayload for GunPayload {
    const ID: &'static str = "pointblank:gun_act";
}

/// 收到的一条，和动作排在一条队里办。
pub(crate) enum Got {
    /// 模组的：第几种，内容。
    Mod(usize, PayloadValue),
    Gun(GunAct),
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

/// 客户端的登记表：收到的当场交给模组的处理器。`reverted` 收轻松建造撤销、重做的结果。
pub fn client_registry(hooks: &Arc<Hooks>, reverted: fn(&Reverted, &mut protocol::PayloadContext)) -> Result<Arc<NetworkRegistry>, String> {
    let done = NetworkRegistry::setup_client(
        |e| register(e, hooks),
        |e| {
            e.register(move |p: &RevertedPayload, ctx| reverted(&p.0, ctx));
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

    // mod-payloads / 枪的动作走消息（不是有限数的坐标、方向太多的断开）
    #[test]
    fn 不对的读不出来() {
        assert!(there_and_back(fire(DVec3::new(f64::NAN, 0.0, 0.0), 1, 0.0)).is_err());
        assert!(there_and_back(fire(DVec3::ZERO, 1, f64::INFINITY)).is_err());
        assert!(there_and_back(fire(DVec3::ZERO, MAX_PELLETS, 0.0)).is_ok());
        assert!(there_and_back(fire(DVec3::ZERO, MAX_PELLETS + 1, 0.0)).is_err());
    }
}
