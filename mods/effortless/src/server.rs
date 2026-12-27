//! 权威一侧：收客户端点够了的一批（Effortless 的 `ServerboundPlayerBuildPacket`），在一条 [`Cmd::Edit`] 里做完、记历史。
//! 方块和物品栏的改动引擎会同步；撤销、重做做没做成只有这边知道，回一条说。

use crate::net::{self, BuildAct, Order};
use crate::work::{Built, History, Reverted, Summary, revert};
use modapi::payload::{RegisterPayloads, of};
use modapi::{AttachKey, AttachmentType, Cmd, EditCx, Holder, Payload, Registrar};

/// 登记历史的附件和两条消息；`on_reverted` 在客户端收撤销、重做的结果。没有这个模组的一端照样能连。
pub fn register(r: &mut Registrar, on_reverted: impl Fn(Reverted) + Send + Sync + 'static) -> (Payload<Order>, AttachKey<History>) {
    // 不存档、死后不留
    let history = r.attachment("history", AttachmentType::builder(History::default).build());
    let mut p = r.payloads("1").optional();
    let reverted = p.play_to_client("reverted", of(net::write_reverted, net::read_reverted), on_reverted);
    let order = p.play_to_server("build", of(net::write, net::read), move |o: Order, _, ctx| {
        let reverted = reverted.clone();
        ctx.cmd(Cmd::edit(move |cx| {
            let built = run(&o, history, cx);
            if let BuildAct::History { redo, .. } = o.act {
                reverted.reply(Reverted { redo, what: built.map(|b| Summary::of(&b, cx.player)) });
            }
        }));
    });
    (order, history)
}

/// 照发来时的朝向做一批，或者撤销、重做一批。None = 没让做，或者没有可撤的。
pub fn run(o: &Order, key: AttachKey<History>, cx: &mut EditCx) -> Option<Built> {
    let mut p = cx.player.clone();
    (p.y_rot, p.x_rot) = (o.y_rot, o.x_rot.clamp(-90.0, 90.0));
    let mut h = p.attachments.get(key).cloned().unwrap_or_default();
    let mut turned = EditCx { edits: &mut *cx.edits, player: &p, items: &mut *cx.items, cmds: Vec::new() };
    let out = match &o.act {
        BuildAct::Build(b) => b.commit(&mut h, &mut turned),
        BuildAct::History { redo, strategy, reserved, shift } => revert(*redo, *strategy, *reserved, *shift, &mut h, &mut turned),
    };
    let more = turned.cmds;
    cx.cmds.extend(more);
    cx.cmds.push(Cmd::set_data(Holder::Player, key, h));
    out
}
