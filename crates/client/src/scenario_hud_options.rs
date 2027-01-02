//! 视频选项和实际绘制输入。
use crate::options::{Options, Opt};
use crate::hud_options::Attack;

// hud-options / 视频选项 / 初次使用和重新打开
#[test]
fn video_defaults_and_reopen() {
    let mut o: Options = serde_json::from_str("{}").unwrap();
    assert_eq!(o.attack_indicator, 1);
    o.cycle(Opt::AttackIndicator, 1, 4, &[]);
    let saved: Options = serde_json::from_str(&serde_json::to_string(&o).unwrap()).unwrap();
    assert_eq!(saved.attack_indicator, 2);
    o.cycle(Opt::AttackIndicator, 1, 4, &[]);
    assert_eq!(o.attack_indicator, 0);
    o.cycle(Opt::AttackIndicator, -1, 4, &[]);
    assert_eq!(o.attack_indicator, 2);
}

// hud-options / 攻击指示器 / 冷却途中
#[test]
fn half_charge() {
    assert_eq!(Attack::at(1, 5, 2.0, true), Attack::Cross(8));
    let bar = Attack::at(2, 5, 2.0, true);
    assert_eq!(bar, Attack::Bar(9));
    assert_eq!(bar.bar_rect(320, 240, false), Some((257, 220, 9)));
    assert_eq!(bar.bar_rect(320, 240, true), Some((47, 220, 9)));
    assert_eq!(Attack::at(0, 5, 2.0, true), Attack::None);
}

// hud-options / 攻击指示器 / 满蓄力
#[test]
fn charged_target() {
    assert_eq!(Attack::at(1, 10, 2.0, true), Attack::Full);
    assert_eq!(Attack::at(1, 10, 2.0, false), Attack::None);
    assert_eq!(Attack::at(1, 5, 4.0, true), Attack::None);
    assert_eq!(Attack::at(2, 10, 2.0, true), Attack::None);
}
