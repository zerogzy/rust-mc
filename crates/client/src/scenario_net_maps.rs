//! 场景测试：地图的画面和标记走包，客户端这一半（openspec 变更 net-maps，`specs/map-sync/spec.md`）。
//! 服务端发什么、发给谁在 `crates/server/tests/scenario/net_maps.rs`。

use crate::camera::Controller;
use crate::testkit::Flat;
use crate::things::mark_sprite;
use glam::DVec3;
use protocol::game::hud::{ClientboundMapItemData, MapDecoration, MapPatch};
use sim::item::Stack;
use sim::map::{Map, SIZE};
use sim::player::GameMode;

struct Stage {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Stage {
    fn new() -> Self {
        let c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let mut s = Self { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) };
        s.c.news();
        s
    }

    fn frame(&mut self) {
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
    }

    /// 服务端发来一个包，客户端收下。
    fn got(&mut self, p: ClientboundMapItemData) {
        self.c.local.server.players[0].connection.send(p).unwrap_or_else(|e| panic!("包应发得出去：{e:?}"));
        crate::replica::deliver(&mut self.c.local.connection, &mut self.c.replica);
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
    }
}

// map-sync / 地图的画面由包更新 / 拿出一张地图
#[test]
fn 带着的地图从包里来() {
    let mut s = Stage::new();
    // 画好的图，放在背包里不接着画
    let mut map = Map::new(0.5, 0.5, 0);
    map.pixels.iter_mut().enumerate().for_each(|(i, p)| *p = (i % 50) as u8 + 4);
    let tag = s.c.game.lv.add_map(map);
    assert!(s.c.replica.maps.get(tag).is_none(), "前提：还没拿出来");
    s.c.game.inv.items[5] = Stack::named("filled_map", 1).map(|m| Stack { tag, ..m });
    s.c.game.inv.selected = 0;
    (0..2).for_each(|_| s.frame());
    let there = &s.c.game.lv.map(tag).unwrap().pixels;
    let here = s.c.replica.maps.get(tag).expect("收到了");
    assert!(*there == here.pixels, "画面和服务端一样");
    assert_eq!(here.marks.len(), 1, "自己的标记");
    // 刚放大、还没换新图的认原来那张
    assert!(s.c.replica.maps.get(tag | sim::rules::ZOOM).is_some());
}

// map-sync / 地图的画面由包更新 / 只发改过的一块：别处的像素、没带来的标记都不动
#[test]
fn 补丁只改那一块() {
    let mut s = Stage::new();
    let mark = MapDecoration { ty: 0, x: 4, y: -6, rot: 3, name: None };
    let send = |decorations, color_patch| ClientboundMapItemData { map_id: 7, scale: 1, locked: false, decorations, color_patch };
    let whole = MapPatch { start_x: 0, start_y: 0, width: 128, height: 128, map_colors: vec![9; SIZE * SIZE].into() };
    s.got(send(Some(vec![mark.clone()]), Some(whole)));
    let version = s.c.replica.maps.get(7).unwrap().version;
    s.got(send(None, Some(MapPatch { start_x: 10, start_y: 20, width: 2, height: 3, map_colors: vec![1, 2, 3, 4, 5, 6].into() })));
    let m = s.c.replica.maps.get(7).unwrap();
    assert!(m.version > version, "贴图要重传");
    let changed: Vec<_> = (0..SIZE * SIZE).filter(|&i| m.pixels[i] != 9).map(|i| (i % SIZE, i / SIZE, m.pixels[i])).collect();
    assert_eq!(changed, [(10, 20, 1), (11, 20, 2), (10, 21, 3), (11, 21, 4), (10, 22, 5), (11, 22, 6)]);
    assert_eq!(m.marks, [mark], "没带标记的包不动标记");
    s.got(send(Some(Vec::new()), None));
    assert_eq!(s.c.replica.maps.get(7).unwrap().marks, [], "空表是清掉");
}

// map-sync / 地图的标记由包更新 / 展示框里只画展示框的标记
#[test]
fn 展示框里只画展示框的标记() {
    // 玩家、展示框、图外的玩家
    let all = [0, 1, 6];
    assert!(all.iter().all(|&t| mark_sprite(t, false).is_some()), "手里的都画");
    assert_eq!(all.map(|t| mark_sprite(t, true).is_some()), [false, true, false]);
}
