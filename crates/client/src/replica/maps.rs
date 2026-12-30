//! 收到过的地图：画面和标记（openspec 变更 net-maps D4）。照 `ClientPacketListener.handleMapItemData`。

use protocol::Received;
use protocol::game::hud::{ClientboundMapItemData, MapDecoration};
use sim::map::SIZE;
use sim::rules::map_id;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone)]
pub struct Picture {
    /// 一个字节一个像素，见 [`sim::map::rgba`]。
    pub pixels: Vec<u8>,
    /// 改过几次，贴图照它重传。
    pub version: u32,
    pub scale: u8,
    pub locked: bool,
    pub marks: Vec<MapDecoration>,
}

impl modapi::client::MapData for Picture {
    fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    fn version(&self) -> u32 {
        self.version
    }
    fn scale(&self) -> u8 {
        self.scale
    }
    fn locked(&self) -> bool {
        self.locked
    }
    fn decorations(&self) -> Vec<modapi::client::MapDecoration> {
        self.marks.iter().map(|d| modapi::client::MapDecoration { ty: d.ty, x: d.x, y: d.y, rot: d.rot }).collect()
    }
    fn decoration_name(&self, index: usize) -> Option<String> {
        // 名字是玩家起的，没有要翻译的
        self.marks.get(index)?.name.as_ref().map(|n| crate::multiplayer::text(n, &|k| k.to_owned()))
    }
}

/// 编号 → 图。不再带着的留着最后的样子。
#[derive(Default)]
pub struct Pictures {
    /// 开着的合成菜单手里也拿着（[`Self::shared`]），那时改它要先抄一份。
    of: HashMap<u32, Arc<Picture>>,
}

impl Pictures {
    pub fn packet(&mut self, p: &Received) -> bool {
        let Some(p) = p.get::<ClientboundMapItemData>() else { return false };
        let m = self.of.entry(p.map_id as u32).or_insert_with(|| Arc::new(Picture { pixels: vec![0; SIZE * SIZE], version: 1, scale: 0, locked: false, marks: Vec::new() }));
        let m = Arc::make_mut(m);
        (m.scale, m.locked) = (p.scale as u8, p.locked);
        if let Some(d) = &p.decorations {
            m.marks.clone_from(d);
        }
        // 大小在解包时查过
        if let Some(c) = &p.color_patch {
            let w = c.width as usize;
            for (y, row) in c.map_colors.chunks(w).enumerate() {
                let at = (c.start_y as usize + y) * SIZE + c.start_x as usize;
                m.pixels[at..at + w].copy_from_slice(row);
            }
            m.version += 1;
        }
        true
    }

    /// `tag` 是物品上的，刚放大、还没换新图的也认。
    pub fn get(&self, tag: u32) -> Option<&Picture> {
        self.of.get(&map_id(tag)).map(|m| &**m)
    }

    /// 同 [`Self::get`]，给要留着用的（合成菜单的界面）。
    pub fn shared(&self, tag: u32) -> Option<Arc<Picture>> {
        self.of.get(&map_id(tag)).cloned()
    }

    /// 收到过的全部，总验收核对用。
    pub fn all(&self) -> impl Iterator<Item = &Picture> {
        self.of.values().map(|m| &**m)
    }

    /// 锁住的那些的编号，提示框用。
    pub fn locked(&self) -> impl Iterator<Item = u32> {
        self.of.iter().filter(|m| m.1.locked).map(|m| *m.0)
    }

    pub fn clear(&mut self) {
        self.of.clear();
    }
}
