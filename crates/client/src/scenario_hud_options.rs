//! 视频选项和实际绘制输入。
use crate::options::{Options, Opt};
use crate::hud_options::Attack;

// hud-options / 视频选项 / 初次使用和重新打开
#[test]
fn video_defaults_and_reopen() {
    let mut o: Options = serde_json::from_str("{}").unwrap();
    assert_eq!(o.attack_indicator, 1);
    assert!(o.vignette && o.show_autosave_indicator);
    o.cycle(Opt::Vignette, 1, 4, &[]);
    o.cycle(Opt::ShowAutosaveIndicator, 1, 4, &[]);
    o.cycle(Opt::AttackIndicator, 1, 4, &[]);
    let saved: Options = serde_json::from_str(&serde_json::to_string(&o).unwrap()).unwrap();
    assert_eq!(saved.attack_indicator, 2);
    assert!(!saved.vignette && !saved.show_autosave_indicator);
    o.cycle(Opt::AttackIndicator, 1, 4, &[]);
    assert_eq!(o.attack_indicator, 0);
    o.cycle(Opt::AttackIndicator, -1, 4, &[]);
    assert_eq!(o.attack_indicator, 2);
}

// hud-options / 视频选项 / 初次使用和重新打开
#[test]
fn invalid_id_keeps_other_options() {
    for (id, mode) in [("-1", 2), ("256", 1), ("255", 0), ("null", 1), (r#""bad""#, 1)] {
        let o: Options = serde_json::from_str(&format!(r#"{{"attack_indicator":{id},"bob_view":false}}"#)).unwrap();
        assert_eq!(o.attack_indicator, mode);
        assert!(!o.bob_view);
    }
}

// hud-options / 攻击指示器 / 满蓄力
#[test]
fn active_item_range() {
    use crate::hud_options::in_range;
    use sim::commands::nbt::Tag;
    let range = Tag::Compound([("min_reach".to_owned(), Tag::Int(2)), ("hitbox_margin".to_owned(), Tag::Double(0.25))].into_iter().collect());
    for (d, ok) in [(1.74, false), (1.75, true), (3.25, true), (3.26, false)] {
        assert_eq!(in_range(Some(&range), false, d), ok);
    }
    assert!(in_range(Some(&range), true, 5.25));
    assert!(!in_range(Some(&range), true, 5.26));
    assert!(in_range(None, false, 4.0));
}

// hud-options / 晕影 / 明暗和边界
#[test]
fn corners_and_warning() {
    let mut v = crate::hud_options::Vignette::default();
    v.tick(15, 0.0);
    assert_eq!(v.color(true, 0.0), [0.99; 3]);
    for _ in 0..600 { v.tick(15, 0.0); }
    let bright = v.color(true, 0.0)[0];
    assert!(bright < 0.003);
    v.tick(0, 0.0);
    let dark = v.color(true, 0.0)[0];
    assert!((dark - bright - (1.0 - bright) * 0.01).abs() < 0.000001);
    assert_eq!(v.color(true, 1.0), [0.0, 1.0, 1.0]);
    assert_eq!(v.color(false, 1.0), [0.0; 3]);
    v.tick(0, 1.0);
    assert!(v.color(true, 0.0)[0] < dark);
}

// hud-options / 保存提示 / 单人与专服
#[test]
fn saving_only_in_singleplayer() {
    let mut s = crate::hud_options::SavingIndicator::default();
    assert_eq!(s.frame(0.05, Some(true), true), 51);
    assert_eq!(s.frame(0.05, Some(true), true), 91);
    assert_eq!(s.frame(0.05, Some(false), true), 73);
    assert_eq!(s.frame(0.05, Some(true), false), 0);
    assert_eq!(s.frame(0.05, None, true), 0);
    assert_eq!(s.frame(0.05, Some(false), true), 0);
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
