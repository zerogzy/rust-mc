//! 屏幕上的东西：标题、动作栏、地图。

use net::Bytes;

use super::testing::{Sample, s2c};
use super::types::*;
use super::AddGamePacket;
use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};
use crate::codec::StreamCodec;
use crate::component::Component;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};

const WORLD: PacketSpec = PacketSpec::on(PacketChannel::World);

game_packet! {
    /// 物品栏上面那一行字。
    "minecraft:set_action_bar_text" ClientboundSetActionBarText {
        text: Component = COMPONENT,
    }
}

game_packet! {
    /// 副标题。等下一个标题来了才一起显示。
    "minecraft:set_subtitle_text" ClientboundSetSubtitleText {
        text: Component = COMPONENT,
    }
}

game_packet! {
    /// 屏幕中间的大标题。
    "minecraft:set_title_text" ClientboundSetTitleText {
        text: Component = COMPONENT,
    }
}

game_packet! {
    /// 标题淡入、停留、淡出各多少刻。
    "minecraft:set_titles_animation" ClientboundSetTitlesAnimation {
        fade_in: i32 = INT,
        stay: i32 = INT,
        fade_out: i32 = INT,
    }
}

game_packet! {
    /// 去掉标题；`reset_times` 是连淡入淡出的时间也改回默认。
    "minecraft:clear_titles" ClientboundClearTitles {
        reset_times: bool = BOOL,
    }
}

/// 一个有符号的字节。
fn signed_byte() -> impl StreamCodec<Value = i8> {
    BYTE.map(|b| b as i8, |v: &i8| *v as u8)
}

/// 照 `MapDecoration`：地图上的一个标记。
#[derive(Clone, Debug, PartialEq)]
pub struct MapDecoration {
    /// `map_decoration_type` 注册表里的编号。
    pub ty: u32,
    /// 地图上的位置，-128～127 对应地图的一边到另一边。
    pub x: i8,
    pub y: i8,
    /// 朝向，0～15，一格 22.5 度。原版构造时 `& 15`，这里超出的是错误。
    pub rot: u8,
    pub name: Option<Component>,
}

impl MapDecoration {
    /// `rot` 有多少种。
    pub const ROTATIONS: u8 = 16;
}

pub const MAP_DECORATION: MapDecorationCodec = MapDecorationCodec;

#[derive(Clone, Copy, Debug)]
pub struct MapDecorationCodec;

fn check_rot(rot: u8) -> Result<u8, CodecError> {
    if rot < MapDecoration::ROTATIONS { Ok(rot) } else { Err(CodecError(format!("地图标记没有朝向 {rot}"))) }
}

impl StreamCodec for MapDecorationCodec {
    type Value = MapDecoration;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &MapDecoration) -> Result<(), CodecError> {
        VAR_U32.encode(o, &v.ty)?;
        o.write_byte(v.x as u8);
        o.write_byte(v.y as u8);
        o.write_byte(check_rot(v.rot)?);
        optional(COMPONENT).encode(o, &v.name)
    }

    fn decode(&self, i: &mut ByteReader) -> Result<MapDecoration, CodecError> {
        Ok(MapDecoration {
            ty: VAR_U32.decode(i)?,
            x: i.read_byte()? as i8,
            y: i.read_byte()? as i8,
            rot: check_rot(i.read_byte()?)?,
            name: optional(COMPONENT).decode(i)?,
        })
    }
}

/// 照 `MapItemSavedData.MapPatch`：地图上一块矩形里的颜色。
#[derive(Clone, Debug, PartialEq)]
pub struct MapPatch {
    pub start_x: u8,
    pub start_y: u8,
    /// 至少是 1：线上宽为 0 表示没有补丁。
    pub width: u8,
    pub height: u8,
    /// 一格一个字节，按行排：`map_colors[x + y * width]`。长度是 `width * height`。
    pub map_colors: Bytes,
}

impl MapPatch {
    /// 地图一边多少格，照 `MapItem.IMAGE_WIDTH`。
    pub const MAP_SIZE: usize = 128;
    pub const MAX_COLORS: usize = Self::MAP_SIZE * Self::MAP_SIZE;

    /// 矩形在地图里面、颜色的个数对得上。原版不查，用的时候数组越界；这里收包时就查。
    fn check(&self) -> Result<(), CodecError> {
        let (w, h) = (self.width as usize, self.height as usize);
        let fits = w >= 1
            && h >= 1
            && self.start_x as usize + w <= Self::MAP_SIZE
            && self.start_y as usize + h <= Self::MAP_SIZE
            && self.map_colors.len() == w * h;
        if fits {
            Ok(())
        } else {
            Err(CodecError(format!(
                "地图补丁不对：起点 ({}, {})，{w}×{h}，{} 个颜色",
                self.start_x,
                self.start_y,
                self.map_colors.len()
            )))
        }
    }
}

/// 照 `MapPatch.STREAM_CODEC`：宽、高、起点、颜色；宽为 0 表示没有补丁，后面什么都没有。
pub const MAP_PATCH: MapPatchCodec = MapPatchCodec;

#[derive(Clone, Copy, Debug)]
pub struct MapPatchCodec;

impl StreamCodec for MapPatchCodec {
    type Value = Option<MapPatch>;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &Option<MapPatch>) -> Result<(), CodecError> {
        let Some(p) = v else {
            o.write_byte(0);
            return Ok(());
        };
        p.check()?;
        o.write_byte(p.width);
        o.write_byte(p.height);
        o.write_byte(p.start_x);
        o.write_byte(p.start_y);
        o.write_byte_array(&p.map_colors)
    }

    fn decode(&self, i: &mut ByteReader) -> Result<Option<MapPatch>, CodecError> {
        let width = i.read_byte()?;
        if width == 0 {
            return Ok(None);
        }
        let height = i.read_byte()?;
        let start_x = i.read_byte()?;
        let start_y = i.read_byte()?;
        let map_colors = Bytes::copy_from_slice(i.read_byte_array_max(MapPatch::MAX_COLORS)?);
        let patch = MapPatch { start_x, start_y, width, height, map_colors };
        patch.check()?;
        Ok(Some(patch))
    }
}

/// 一张地图上最多多少个标记。原版没有上限，这里取够用的整数：光旗帜就能加到 257 个。
pub const MAX_MAP_DECORATIONS: usize = 1024;

game_packet! {
    /// 一张地图的内容：比例、标记、改过的那一块颜色。
    "minecraft:map_item_data" ClientboundMapItemData {
        /// 照 `MapId`。
        map_id: i32 = VAR_INT,
        /// 0～4，一格是 `1 << scale` 个方块。
        scale: i8 = signed_byte(),
        locked: bool = BOOL,
        /// 没有就是标记不变；空表是把标记清掉。
        decorations: Option<Vec<MapDecoration>> = optional(list_max(MAP_DECORATION, MAX_MAP_DECORATIONS)),
        color_patch: Option<MapPatch> = MAP_PATCH,
    }
    size(p) {
        32 + p.decorations.as_ref().map_or(0, |d| d.len() * 48) + p.color_patch.as_ref().map_or(0, |c| c.map_colors.len())
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundSetActionBarText>(WORLD)
        .add::<ClientboundSetSubtitleText>(WORLD)
        .add::<ClientboundSetTitleText>(WORLD)
        .add::<ClientboundSetTitlesAnimation>(WORLD)
        .add::<ClientboundClearTitles>(WORLD)
        .add::<ClientboundMapItemData>(WORLD)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b
}

pub(super) fn samples() -> Vec<Sample> {
    vec![
        s2c(ClientboundSetActionBarText { text: Component::literal("离出生点 12 格") }),
        s2c(ClientboundSetSubtitleText { text: Component::literal("") }),
        s2c(ClientboundSetTitleText {
            text: Component::translatable_with("death.attack.fall", [Component::literal("史蒂夫")]),
        }),
        s2c(ClientboundSetTitlesAnimation { fade_in: 10, stay: i32::MAX, fade_out: -1 }),
        s2c(ClientboundClearTitles { reset_times: true }),
        s2c(ClientboundClearTitles { reset_times: false }),
        s2c(ClientboundMapItemData {
            map_id: i32::MIN,
            scale: 4,
            locked: true,
            decorations: Some(vec![
                MapDecoration { ty: 0, x: -128, y: 127, rot: 15, name: None },
                MapDecoration { ty: u32::MAX, x: 0, y: -1, rot: 0, name: Some(Component::literal("家")) },
            ]),
            color_patch: Some(MapPatch {
                start_x: 126,
                start_y: 0,
                width: 2,
                height: 3,
                map_colors: Bytes::from_static(&[0, 255, 34, 35, 36, 37]),
            }),
        }),
        s2c(ClientboundMapItemData {
            map_id: 7,
            scale: 0,
            locked: false,
            decorations: Some(vec![]),
            color_patch: Some(MapPatch {
                start_x: 0,
                start_y: 0,
                width: 128,
                height: 128,
                map_colors: Bytes::from(vec![119; MapPatch::MAX_COLORS]),
            }),
        }),
        s2c(ClientboundMapItemData { map_id: 0, scale: -1, locked: false, decorations: None, color_patch: None }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::GamePacket;

    fn encode_patch(p: MapPatch) -> Result<Vec<u8>, CodecError> {
        let mut out = FriendlyByteBuf::new();
        MAP_PATCH.encode(&mut out, &Some(p))?;
        Ok(out.into_vec())
    }

    fn patch(start_x: u8, start_y: u8, width: u8, height: u8, colors: usize) -> MapPatch {
        MapPatch { start_x, start_y, width, height, map_colors: Bytes::from(vec![1; colors]) }
    }

    #[test]
    fn map_patch_layout_matches_vanilla() {
        // 宽、高、起点 x、起点 y、长度、颜色。
        assert_eq!(encode_patch(patch(5, 6, 2, 1, 2)).unwrap(), [2, 1, 5, 6, 2, 1, 1]);
        let mut out = FriendlyByteBuf::new();
        MAP_PATCH.encode(&mut out, &None).unwrap();
        assert_eq!(out.into_vec(), [0]);
    }

    #[test]
    fn map_patch_rejects_bad_shapes() {
        assert!(encode_patch(patch(0, 0, 128, 128, 128 * 128)).is_ok());
        // 宽 0 在线上是"没有"，不能再表示一个补丁。
        assert!(encode_patch(patch(0, 0, 0, 1, 0)).is_err());
        assert!(encode_patch(patch(0, 0, 1, 0, 0)).is_err());
        // 颜色的个数对不上。
        assert!(encode_patch(patch(0, 0, 2, 2, 3)).is_err());
        assert!(encode_patch(patch(0, 0, 2, 2, 5)).is_err());
        // 伸到地图外面。
        assert!(encode_patch(patch(127, 0, 2, 1, 2)).is_err());
        assert!(encode_patch(patch(0, 127, 1, 2, 2)).is_err());
    }

    #[test]
    fn map_patch_decode_checks_the_same() {
        for bytes in [
            &[2u8, 2, 0, 0, 3, 1, 1, 1][..], // 少一个颜色
            &[2, 1, 127, 0, 2, 1, 1],        // 伸到外面
            &[1, 0, 0, 0, 0],                // 高 0
        ] {
            assert!(MAP_PATCH.decode(&mut ByteReader::new(bytes)).is_err(), "{bytes:?}");
        }
        let ok = MAP_PATCH.decode(&mut ByteReader::new(&[2, 1, 5, 6, 2, 8, 9])).unwrap().unwrap();
        assert_eq!((ok.start_x, ok.start_y, ok.width, ok.height, &ok.map_colors[..]), (5, 6, 2, 1, &[8u8, 9][..]));
    }

    #[test]
    fn decoration_rejects_rotation_out_of_range() {
        let d = MapDecoration { ty: 1, x: 0, y: 0, rot: 16, name: None };
        let mut out = FriendlyByteBuf::new();
        assert!(MAP_DECORATION.encode(&mut out, &d).is_err());
        assert!(MAP_DECORATION.decode(&mut ByteReader::new(&[1, 0, 0, 16, 0])).is_err());
        assert!(MAP_DECORATION.decode(&mut ByteReader::new(&[1, 0, 0, 15, 0])).is_ok());
    }

    #[test]
    fn map_item_data_rejects_too_many_decorations() {
        let d = MapDecoration { ty: 1, x: 0, y: 0, rot: 0, name: None };
        let p = ClientboundMapItemData {
            map_id: 1,
            scale: 0,
            locked: false,
            decorations: Some(vec![d; MAX_MAP_DECORATIONS + 1]),
            color_patch: None,
        };
        let mut out = FriendlyByteBuf::new();
        assert!(ClientboundMapItemData::codec().encode(&mut out, &p).is_err());
    }
}
