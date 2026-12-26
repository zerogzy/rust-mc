//! 头像图和预览图。地址和规则照 blessing-skin 的 `TextureController`，画法是自己的（account-web 的 design.md D7）。

use super::{Refusal, Site, write_file};
use crate::image::Image;
use crate::model::{PlayerKey, Texture, TextureKey, TextureKind, fold};

/// 头像最大多少像素。
const MAX_SIZE: usize = 512;
/// 只存这几种大小的头像，免得有人拿几百种大小把硬盘填满。
const CACHED_SIZES: [usize; 8] = [16, 32, 48, 64, 100, 128, 256, 512];

/// 谁的头像。
pub enum AvatarOf<'a> {
    Player(&'a str),
    User(u64),
    Hash(&'a str),
    Texture(u64),
}

/// 材质图，坐标按 64 宽的算，`scale` 是实际的几倍。
struct Skin<'a> {
    image: &'a Image,
    scale: usize,
}

impl Skin<'_> {
    /// `x`、`y` 是 64 宽里的坐标，可以是小数。画外面的是透明。
    fn at(&self, x: f32, y: f32) -> [u8; 4] {
        let (x, y) = ((x * self.scale as f32) as usize, (y * self.scale as f32) as usize);
        if x < self.image.width && y < self.image.height { self.image.get(x, y) } else { [0; 4] }
    }

    /// 是不是有外层手脚的那种。
    fn tall(&self) -> bool {
        self.image.width == self.image.height
    }

    /// 帽子层能不能用：老皮肤这一块整个不透明的是没画，游戏也当没有。
    fn hat(&self) -> bool {
        self.tall() || (32..64).any(|x| (0..16).any(|y| self.at(x as f32, y as f32)[3] < 128))
    }
}

fn blend(image: &mut Image, x: usize, y: usize, top: [u8; 4], shade: f32) {
    let under = image.get(x, y);
    let (a, b) = (f32::from(top[3]) / 255.0, f32::from(under[3]) / 255.0);
    let out = a + b * (1.0 - a);
    if a == 0.0 || out == 0.0 {
        return;
    }
    let mix = |i: usize| ((f32::from(top[i]) * shade * a + f32::from(under[i]) * b * (1.0 - a)) / out).round() as u8;
    image.set(x, y, [mix(0), mix(1), mix(2), (out * 255.0).round() as u8]);
}

/// 把材质上 `from` 起、`[宽, 高]` 的一块画到 `to` 起的地方，一格画成 `scale` 像素；`mirror` 左右翻。
fn stamp(out: &mut Image, skin: &Skin, from: [usize; 2], size: [usize; 2], to: [usize; 2], scale: usize, mirror: bool) {
    for y in 0..size[1] * scale {
        for x in 0..size[0] * scale {
            let u = if mirror { size[0] * scale - 1 - x } else { x };
            let pixel = skin.at(
                from[0] as f32 + (u as f32 + 0.5) / scale as f32,
                from[1] as f32 + (y as f32 + 0.5) / scale as f32,
            );
            blend(out, to[0] * scale + x, to[1] * scale + y, pixel, 1.0);
        }
    }
}

fn flat_avatar(skin: &Skin, size: usize) -> Image {
    let mut out = Image::blank(size, size);
    let hat = skin.hat();
    for y in 0..size {
        for x in 0..size {
            let (u, v) = ((x as f32 + 0.5) * 8.0 / size as f32, (y as f32 + 0.5) * 8.0 / size as f32);
            blend(&mut out, x, y, skin.at(8.0 + u, 8.0 + v), 1.0);
            if hat {
                blend(&mut out, x, y, skin.at(40.0 + u, 8.0 + v), 1.0);
            }
        }
    }
    out
}

/// 斜着看的头：上面、正脸、左侧三个面。
fn cube_avatar(skin: &Skin, size: usize) -> Image {
    let mut out = Image::blank(size, size);
    let s = size as f32;
    let layers: &[(f32, f32)] = if skin.hat() { &[(0.0, 0.42), (32.0, 0.455)] } else { &[(0.0, 0.42)] };
    for &(layer, half) in layers {
        let (a, tall) = (half * s, half * s * 1.1);
        // 立方体最上面那个角，居中放
        let top = [s / 2.0, (s - a - tall) / 2.0];
        // 材质上的起点、画面上的起点、往右和往下一格的方向、明暗
        let faces = [
            ([8.0, 0.0], [top[0], top[1]], [a, a / 2.0], [-a, a / 2.0], 1.0),
            ([8.0, 8.0], [top[0] - a, top[1] + a / 2.0], [a, a / 2.0], [0.0, tall], 0.9),
            ([16.0, 8.0], [top[0], top[1] + a], [a, -a / 2.0], [0.0, tall], 0.72),
        ];
        for (from, at, right, down, shade) in faces {
            let det = right[0] * down[1] - right[1] * down[0];
            for y in 0..size {
                for x in 0..size {
                    let (dx, dy) = (x as f32 + 0.5 - at[0], y as f32 + 0.5 - at[1]);
                    let u = (dx * down[1] - dy * down[0]) / det;
                    let v = (dy * right[0] - dx * right[1]) / det;
                    if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                        blend(&mut out, x, y, skin.at(from[0] + layer + u * 8.0, from[1] + v * 8.0), shade);
                    }
                }
            }
        }
    }
    out
}

/// 正面和背面并排。
fn skin_preview(skin: &Skin, slim: bool) -> Image {
    const SCALE: usize = 6;
    let mut out = Image::blank(44 * SCALE, 40 * SCALE);
    let arm = if slim { 3 } else { 4 };
    let tall = skin.tall();
    let mut part = |from: [usize; 2], size: [usize; 2], to: [usize; 2], mirror: bool| {
        stamp(&mut out, skin, from, size, [to[0] + 4, to[1] + 4], SCALE, mirror);
    };
    // 老皮肤的左手左脚是右边的翻过来
    let left = |new: [usize; 2], old: [usize; 2]| if tall { (new, false) } else { (old, true) };

    let (left_arm, flip_arm) = left([36, 52], [44, 20]);
    let (left_leg, flip_leg) = left([20, 52], [4, 20]);
    part([8, 8], [8, 8], [4, 0], false);
    part([20, 20], [8, 12], [4, 8], false);
    part([44, 20], [arm, 12], [4 - arm, 8], false);
    part(left_arm, [arm, 12], [12, 8], flip_arm);
    part([4, 20], [4, 12], [4, 20], false);
    part(left_leg, [4, 12], [8, 20], flip_leg);

    // 从后面看，左手在左边
    let back = 20;
    let (left_arm, flip_arm) = left([40 + arm, 52], [48 + arm, 20]);
    let (left_leg, flip_leg) = left([28, 52], [12, 20]);
    part([24, 8], [8, 8], [back + 4, 0], false);
    part([32, 20], [8, 12], [back + 4, 8], false);
    part(left_arm, [arm, 12], [back + 4 - arm, 8], flip_arm);
    part([48 + arm, 20], [arm, 12], [back + 12, 8], false);
    part(left_leg, [4, 12], [back + 4, 20], flip_leg);
    part([12, 20], [4, 12], [back + 8, 20], false);

    if skin.hat() {
        part([40, 8], [8, 8], [4, 0], false);
        part([56, 8], [8, 8], [back + 4, 0], false);
    }
    if tall {
        part([20, 36], [8, 12], [4, 8], false);
        part([44, 36], [arm, 12], [4 - arm, 8], false);
        part([52, 52], [arm, 12], [12, 8], false);
        part([4, 36], [4, 12], [4, 20], false);
        part([4, 52], [4, 12], [8, 20], false);
        part([32, 36], [8, 12], [back + 4, 8], false);
        part([56 + arm, 52], [arm, 12], [back + 4 - arm, 8], false);
        part([48 + arm, 36], [arm, 12], [back + 12, 8], false);
        part([12, 52], [4, 12], [back + 4, 20], false);
        part([12, 36], [4, 12], [back + 8, 20], false);
    }
    out
}

fn cape_preview(cape: &Skin) -> Image {
    const SCALE: usize = 12;
    let mut out = Image::blank(14 * SCALE, 20 * SCALE);
    stamp(&mut out, cape, [1, 1], [10, 16], [2, 2], SCALE, false);
    out
}

/// 没有皮肤时的头像：灰色的头像剪影。
fn default_avatar(size: usize) -> Image {
    let mut out = Image::blank(size, size);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = ((x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32);
            let head = (u - 0.5).hypot(v - 0.4) < 0.19;
            let body = ((u - 0.5) / 0.34).hypot((v - 1.0) / 0.34) < 1.0;
            out.set(x, y, if head || body { [245, 246, 248, 255] } else { [160, 166, 174, 255] });
        }
    }
    out
}

fn avatar_file(hash: &str, size: usize, cube: bool) -> String {
    format!("{hash}-avatar{}-{size}.png", if cube { "3d" } else { "" })
}

fn preview_file(hash: &str, kind: TextureKind) -> String {
    let kind = if kind.is_cape() { "cape" } else { kind.model() };
    format!("{hash}-preview-{kind}.png")
}

impl Site {
    /// 头像的 PNG。没有这个人、没有皮肤的给默认头像；拿披风当头像回 422。
    pub fn avatar(&self, of: &AvatarOf, size: usize, cube: bool) -> Result<Vec<u8>, Refusal> {
        let size = size.clamp(1, MAX_SIZE);
        let (texture, keep) = self.db.read(|d| {
            let texture = match of {
                AvatarOf::Player(name) => d.players.one(&PlayerKey::Name(fold(name))).and_then(|p| d.textures.get(p.tid_skin)),
                AvatarOf::User(uid) => d.users.get(*uid).and_then(|u| d.textures.get(u.avatar)),
                AvatarOf::Hash(hash) => d.textures.one(&TextureKey::Hash((*hash).into())),
                AvatarOf::Texture(tid) => d.textures.get(*tid),
            };
            (texture.cloned(), d.opt_bool("enable_avatar_cache"))
        });
        if texture.as_ref().is_some_and(|t| t.kind.is_cape()) {
            return Err(Refusal::new("user.profile.avatar.wrong-type").status(422));
        }
        let drawn = texture.and_then(|t| {
            let name = avatar_file(&t.hash, size, cube);
            self.drawn(&t, &name, keep && CACHED_SIZES.contains(&size), |skin| {
                if cube { cube_avatar(skin, size) } else { flat_avatar(skin, size) }
            })
        });
        Ok(drawn.unwrap_or_else(|| default_avatar(size).encode()))
    }

    /// 材质的预览图。没有这个材质是 `None`。
    pub fn preview(&self, tid: Result<u64, &str>) -> Option<Vec<u8>> {
        let (texture, keep) = self.db.read(|d| {
            let texture = match tid {
                Ok(tid) => d.textures.get(tid),
                Err(hash) => d.textures.one(&TextureKey::Hash(hash.into())),
            };
            (texture.cloned(), d.opt_bool("enable_preview_cache"))
        });
        let t = texture?;
        self.drawn(&t, &preview_file(&t.hash, t.kind), keep, |skin| match t.kind {
            TextureKind::Cape => cape_preview(skin),
            kind => skin_preview(skin, kind == TextureKind::Alex),
        })
    }

    /// 画过的直接用存下的。材质文件没了、坏了是 `None`。
    fn drawn(&self, texture: &Texture, name: &str, keep: bool, draw: impl FnOnce(&Skin) -> Image) -> Option<Vec<u8>> {
        let path = self.cache_dir.join(name);
        if keep && let Ok(bytes) = std::fs::read(&path) {
            return Some(bytes);
        }
        let file = self.texture_file(&texture.hash).ok()??;
        let image = Image::decode(&file, |_, _| Ok(())).ok()?;
        let scale = (image.width / 64).max(1);
        let bytes = draw(&Skin { image: &image, scale }).encode();
        if keep {
            // 存不下只是下次再画
            let _ = std::fs::create_dir_all(&self.cache_dir).and_then(|()| write_file(&path, &bytes));
        }
        Some(bytes)
    }

    /// 材质文件删掉以后，画过的也删掉。
    pub(crate) fn forget_drawn(&self, hash: &str) {
        let avatars = CACHED_SIZES.iter().flat_map(|size| [false, true].map(|cube| avatar_file(hash, *size, cube)));
        let previews = [TextureKind::Steve, TextureKind::Alex, TextureKind::Cape].map(|kind| preview_file(hash, kind));
        for name in avatars.chain(previews) {
            let _ = std::fs::remove_file(self.cache_dir.join(name));
        }
    }

    /// 清掉画过的全部图。
    pub fn clear_cache(&self) -> Result<(), Refusal> {
        match std::fs::remove_dir_all(&self.cache_dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Refusal::storage(&e)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    fn painted(height: usize, areas: &[([usize; 4], [u8; 4])]) -> Image {
        let mut image = Image::blank(64, height);
        for ([x, y, w, h], color) in areas {
            for y in *y..y + h {
                for x in *x..x + w {
                    image.set(x, y, *color);
                }
            }
        }
        image
    }

    #[test]
    fn solid_hat_of_an_old_skin_is_ignored() {
        let old = painted(32, &[([8, 8, 8, 8], RED), ([32, 0, 32, 16], BLUE)]);
        assert_eq!(flat_avatar(&Skin { image: &old, scale: 1 }, 16).get(8, 8), RED);
        let new = painted(64, &[([8, 8, 8, 8], RED), ([32, 0, 32, 16], BLUE)]);
        assert_eq!(flat_avatar(&Skin { image: &new, scale: 1 }, 16).get(8, 8), BLUE);
    }

    #[test]
    fn slim_arms_leave_a_gap() {
        let image = painted(64, &[([40, 16, 16, 16], RED)]);
        let skin = Skin { image: &image, scale: 1 };
        // 右手最外面那一格
        let pixel = |slim| skin_preview(&skin, slim).get(4 * 6 + 3, 14 * 6);
        assert_eq!((pixel(false), pixel(true)[3]), (RED, 0));
    }

    #[test]
    fn cube_shows_three_faces() {
        let image = painted(64, &[([8, 0, 8, 8], [0, 255, 0, 255]), ([8, 8, 8, 8], RED), ([16, 8, 8, 8], BLUE)]);
        let out = cube_avatar(&Skin { image: &image, scale: 1 }, 100);
        let strongest = |x, y| (0..3).max_by_key(|i| out.get(x, y)[*i]).unwrap();
        assert_eq!((strongest(50, 20), strongest(30, 60), strongest(70, 60)), (1, 0, 2));
        assert_eq!(out.get(0, 0)[3], 0);
    }
}
