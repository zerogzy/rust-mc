//! `stop_where`（openspec 变更 commands-entity-actions，能力 commands-core「stopsound 命令」）：不开声音设备，直接看混音器。

use super::*;

fn voice(category: usize, name: &str, key: u64, held: bool) -> Voice {
    let p = Play { clip: Arc::new(vec![1.0; 4096]), rate: 48000, volume: 1.0, pitch: 1.0, pos: None, attenuation: 16.0, category, name: name.into() };
    Voice { p, cursor: 0.0, key, held, hushed: false, looping: held, last: None }
}

fn mixer() -> Mixer {
    let voices = vec![voice(4, "block.anvil.land", 0, false), voice(2, "block.anvil.land", 7, false), voice(4, "block.fire.ambient", 0, false)];
    Mixer { voices, right: Vec3::X, volumes: [1.0; CATEGORIES], ..Default::default() }
}

fn left(m: &Mixer) -> Vec<(usize, &str)> {
    m.voices.iter().map(|v| (v.p.category, &*v.p.name)).collect()
}

#[test]
fn stops_by_category_and_name() {
    let (a, b, c) = ((4, "block.anvil.land"), (2, "block.anvil.land"), (4, "block.fire.ambient"));
    let stop = |category, name| {
        let mut m = mixer();
        m.stop_where(category, name);
        left(&m).into_iter().map(|(n, s)| (n, s.to_string())).collect::<Vec<_>>()
    };
    let own = |l: &[(usize, &str)]| l.iter().map(|(n, s)| (*n, s.to_string())).collect::<Vec<_>>();
    assert_eq!(stop(Some(4), Some("block.anvil.land")), own(&[b, c]));
    assert_eq!(stop(Some(4), None), own(&[b]));
    assert_eq!(stop(None, Some("block.anvil.land")), own(&[c]));
    assert_eq!(stop(None, None), own(&[]));
    assert_eq!(stop(Some(3), None), own(&[a, b, c]), "别的类别不动");
}

/// 每刻重报的循环声音停了以后不出声，别的照放。
#[test]
fn held_loop_goes_quiet() {
    let sound = |m: Mixer| {
        let mut out = [0.0f32; 64];
        fill(&Arc::new(Mutex::new(m)), &mut out, 2, 48000);
        out.iter().map(|v| v.abs()).fold(0.0, f32::max)
    };
    let held = || Mixer { voices: vec![voice(7, "item.elytra.flying", 1, true)], right: Vec3::X, volumes: [1.0; CATEGORIES], ..Default::default() };
    assert!(sound(held()) > 0.5, "前提：没停时有声音");
    let mut m = held();
    m.stop_where(Some(7), None);
    assert_eq!((m.voices.len(), sound(m)), (1, 0.0));
}

/// 不是数的音量、音调、位置：那一声不放，别的照放，输出里没有 NaN。
#[test]
fn non_finite_voices_are_dropped() {
    let bad: [fn(&mut Play); 3] = [|p| p.pitch = f32::NAN, |p| p.volume = f32::NAN, |p| p.pos = Some(Vec3::splat(f32::NAN))];
    for spoil in bad {
        let mut m = mixer();
        spoil(&mut m.voices[0].p);
        let m = Arc::new(Mutex::new(m));
        let mut out = [0.0f32; 64];
        fill(&m, &mut out, 2, 48000);
        assert!(out.iter().all(|x| x.is_finite()) && out[2] > 0.0, "{out:?}");
        assert_eq!(m.lock().unwrap().voices.len(), 2);
    }
}
