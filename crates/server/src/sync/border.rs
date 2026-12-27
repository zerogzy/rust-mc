//! 世界边界（openspec 变更 net-scoreboard）。照 `PlayerList.addWorldborderListener`、`sendLevelInfo`：
//! 伤害由服务端算，不告诉客户端。慢慢变的时候两边各自往下算，对不上才重发。

use protocol::game::scoreboard::*;
use protocol::{ConnectionHandle, Received};
use sim::border::{Border, MAX_CENTER, MAX_SIZE};

/// 两边算的宽度差多少格以内算一样：各从不同的地方开始插值，最后几位会不同。
const SLACK: f64 = 0.001;

/// `his` = 他那边的，None 是还没发过。
pub fn send(his: &mut Option<Border>, now: &Border, to: &ConnectionHandle) {
    let ((x, z), (size, target, left)) = (now.center(), (now.size(), now.lerp_target(), now.lerp_time()));
    // 发不出去的已经断了，下一刻会收到他离开的事件；下同
    let Some(h) = his else {
        let _ = to.send(ClientboundInitializeBorder {
            new_center_x: x,
            new_center_z: z,
            old_size: size,
            new_size: target,
            lerp_time: left,
            new_absolute_max_size: MAX_SIZE as i32,
            warning_blocks: now.warning_blocks,
            warning_time: now.warning_time,
        });
        let mut b = Border::default();
        (b.warning_blocks, b.warning_time) = (now.warning_blocks, now.warning_time);
        b.set_center(x, z);
        b.lerp(size, target, left);
        *his = Some(b);
        return;
    };
    if h.center() != (x, z) {
        h.set_center(x, z);
        let _ = to.send(ClientboundSetBorderCenter { new_center_x: x, new_center_z: z });
    }
    if (h.size() - size).abs() > SLACK || h.lerp_target() != target || h.lerp_time() != left {
        h.lerp(size, target, left);
        let _ = match left {
            0 => to.send(ClientboundSetBorderSize { size }),
            _ => to.send(ClientboundSetBorderLerpSize { old_size: size, new_size: target, lerp_time: left }),
        };
    }
    if h.warning_time != now.warning_time {
        h.warning_time = now.warning_time;
        let _ = to.send(ClientboundSetBorderWarningDelay { warning_delay: now.warning_time });
    }
    if h.warning_blocks != now.warning_blocks {
        h.warning_blocks = now.warning_blocks;
        let _ = to.send(ClientboundSetBorderWarningDistance { warning_blocks: now.warning_blocks });
    }
}

/// 客户端：是边界的包就照着改，返回 true。不是数的、过了头的不照做。
pub fn read(p: &Received, b: &mut Border) -> bool {
    let center = |b: &mut Border, x: f64, z: f64| {
        if x.abs() <= MAX_CENTER && z.abs() <= MAX_CENTER {
            b.set_center(x, z);
        }
    };
    let size = |b: &mut Border, from: f64, to: f64, ticks: i64| {
        if [from, to].iter().all(|v| (0.0..=MAX_SIZE).contains(v)) {
            b.lerp(from, to, ticks);
        }
    };
    if let Some(p) = p.get::<ClientboundInitializeBorder>() {
        center(b, p.new_center_x, p.new_center_z);
        size(b, p.old_size, p.new_size, p.lerp_time);
        (b.warning_blocks, b.warning_time) = (p.warning_blocks, p.warning_time);
        // 受伤由服务端算
        b.damage_per_block = 0.0;
    } else if let Some(p) = p.get::<ClientboundSetBorderCenter>() {
        center(b, p.new_center_x, p.new_center_z);
    } else if let Some(p) = p.get::<ClientboundSetBorderSize>() {
        size(b, p.size, p.size, 0);
    } else if let Some(p) = p.get::<ClientboundSetBorderLerpSize>() {
        size(b, p.old_size, p.new_size, p.lerp_time);
    } else if let Some(p) = p.get::<ClientboundSetBorderWarningDelay>() {
        b.warning_time = p.warning_delay;
    } else if let Some(p) = p.get::<ClientboundSetBorderWarningDistance>() {
        b.warning_blocks = p.warning_blocks;
    } else {
        return false;
    }
    true
}
