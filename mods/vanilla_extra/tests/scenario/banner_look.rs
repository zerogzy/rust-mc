//! 场景测试：旗面飘动的转角（openspec 变更 vanilla-extra-banners，specs/vanilla-extra-banners/spec.md）。
//! 画出来的样子是端到端看的，不在这里。

use glam::IVec3;
use std::f64::consts::PI;
use vanilla_extra::client::banner::{flag_x_rot, phase};

#[track_caller]
fn near(got: f32, want: f64, why: &str) {
    assert!((got as f64 - want).abs() < 1e-5, "{why}：得到 {got}，应是 {want}");
}

/// 规格和 design.md D3 的公式，用 64 位算。
fn want_phase(p: IVec3, time: i64, part: f64) -> f64 {
    let sum = p.x as i64 * 7 + p.y as i64 * 9 + p.z as i64 * 13 + time;
    (sum.rem_euclid(100) as f64 + part) / 100.0
}

/// 转角除以 π。
fn want_turn(phase: f64) -> f64 {
    -0.0125 + 0.01 * (2.0 * PI * phase).cos()
}

// vanilla-extra-banners / 旗面飘动 / 一圈 100 刻
#[test]
fn flag_swings_once_in_100_ticks() {
    // 场景里写的四个数，除以 π 的
    for (time, turn) in [(0, -0.0025), (25, -0.0125), (50, -0.0225), (100, -0.0025)] {
        near(flag_x_rot(phase(IVec3::ZERO, time, 0.0)) / std::f32::consts::PI, turn, &format!("{time} 刻"));
    }
    // 手算的弧度
    near(flag_x_rot(0.0), -0.007_853_98, "最靠前");
    near(flag_x_rot(0.5), -0.070_685_83, "最靠后");
    // 一圈里的每一刻，和两刻中间
    for time in 0..=200 {
        for part in [0.0, 0.5] {
            let want = want_phase(IVec3::ZERO, time, part);
            let got = phase(IVec3::ZERO, time as u64, part as f32);
            near(got, want, &format!("{time} 刻加 {part} 的 phase"));
            near(flag_x_rot(got) / std::f32::consts::PI, want_turn(want), &format!("{time} 刻加 {part} 的转角"));
        }
    }
}

// vanilla-extra-banners / 旗面飘动 / 位置错开
#[test]
fn flags_are_out_of_step() {
    // 除以 100 取余数，跨过一圈的时候少的是 0.93，所以只到 92 刻
    for time in 0..=92 {
        let (a, b) = (phase(IVec3::ZERO, time, 0.0), phase(IVec3::X, time, 0.0));
        near(b - a, 0.07, &format!("{time} 刻，差多少"));
    }
    // 手算的：7 + 18 + 39 + 10 = 74；-7 取余数是 93；-7×3 + 9×64 - 13×5 + 1000025 = 1000515
    for (pos, time, part, want) in [
        (IVec3::new(1, 2, 3), 10, 0.5, 0.745),
        (IVec3::new(-1, 0, 0), 0, 0.0, 0.93),
        (IVec3::new(-3, 64, -5), 1_000_025, 0.25, 0.1525),
    ] {
        near(phase(pos, time, part), want, &format!("{pos} 在 {time} 刻"));
        near(phase(pos, time, part), want_phase(pos, time as i64, part as f64), "和公式比");
    }
}
