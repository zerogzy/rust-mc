//! 材质：上传、设给角色、取文件。照 blessing-skin 的 `SkinlibController::handleUpload`、`TextureController`
//! 和插件的 `ProfileController::uploadTexture`。

use std::io;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::tokens::{YggError, valid_token};
use super::{Refusal, Site, write_file};
use crate::db::Data;
use crate::image::{self, BadImage};
use crate::model::{ClosetItem, ClosetKey, PlayerKey, Texture, TextureKey, TextureKind, fold};
use crate::secret;

/// 游戏里上传的一张图。
pub struct Upload<'a> {
    pub file: &'a [u8],
    pub kind: TextureKind,
    /// 给人看的名字，来自文件名。
    pub name: &'a str,
}

/// 图不对的说法。
pub(crate) fn bad_image(why: BadImage, kind: TextureKind, max_width: i64) -> Refusal {
    match why {
        BadImage::NotPng => Refusal::new("validation.mimes").arg("attribute", "file").arg("values", "png").status(422),
        BadImage::TooWide(width) => Refusal::new("skinlib.upload.too-wide").arg("width", width).arg("maxWidth", max_width),
        BadImage::Size(width, height) => {
            // 参数里的 `:type` 也要翻译，这里用两种语言都看得懂的词
            let kind = if kind.is_cape() { "cape" } else { "skin" };
            Refusal::new("skinlib.upload.invalid-size").arg("type", kind).arg("width", width).arg("height", height)
        }
    }
}

pub(crate) fn in_closet(d: &Data, uid: u64, tid: u64) -> bool {
    d.closet.one(&ClosetKey::Item(uid, tid)).is_some()
}

/// 扣积分，不够就拒绝。
pub(crate) fn pay(d: &mut Data, uid: u64, cost: i64) -> Result<(), Refusal> {
    let score = d.users.get(uid).map_or(0, |u| u.score);
    if score < cost {
        return Err(Refusal::new("skinlib.upload.lack-score"));
    }
    d.users.update(uid, |u| u.score -= cost);
    Ok(())
}

impl Site {
    pub(crate) fn texture_path(&self, hash: &str) -> PathBuf {
        self.textures_dir.join(hash)
    }

    /// 材质文件。哈希写法不对、没有这个文件是 `None`。
    pub fn texture_file(&self, hash: &str) -> io::Result<Option<Vec<u8>>> {
        // 只认 64 位小写十六进制，别的路径一律当没有
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Ok(None);
        }
        match std::fs::read(self.texture_path(hash)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// `/raw/<编号>`：站点允许下载才给。
    pub fn raw_texture(&self, tid: u64) -> Result<Option<String>, Refusal> {
        self.db.read(|d| {
            if !d.opt_bool("allow_downloading_texture") {
                return Err(Refusal::text("Forbidden").status(403));
            }
            Ok(d.textures.get(tid).map(|t| t.hash.clone()))
        })
    }

    /// 用游戏令牌给角色上传材质：存成自己的私有材质、放进衣柜、设给角色。
    pub fn upload_for_player(&self, access: &str, uuid: &str, upload: &Upload) -> Result<(), YggError> {
        let max_width = self.db.read(|d| {
            self.own_player(d, access, uuid)?;
            Ok::<_, YggError>(d.opt_int("max_texture_width"))
        })?;
        let clean = image::clean(upload.file, upload.kind, max_width as u32)
            .map_err(|e| YggError::illegal(bad_image(e, upload.kind, max_width)))?;
        let hash = secret::sha256_hex(&clean);
        self.store_file(&hash, &clean)?;
        let now = self.clock.now();
        let size = clean.len().div_ceil(1024) as i64;
        self.db.write(|d| {
            let (uid, pid) = match self.own_player(d, access, uuid) {
                Ok(found) => found,
                Err(e) => return Ok(Err(e)),
            };
            // 64x32 的图既能当皮肤也能当披风，两样各算各的
            let same = |t: &&Texture| t.uploader == uid && t.kind.is_cape() == upload.kind.is_cape();
            let had = d.textures.find(&TextureKey::Hash(hash.clone())).find(same).map(|t| t.id);
            let mut cost = 0;
            if had.is_none() {
                cost += d.opt_int("private_score_per_storage") * size;
            }
            if had.is_none_or(|tid| !in_closet(d, uid, tid)) {
                cost += d.opt_int("score_per_closet_item");
            }
            pay(d, uid, cost)?;
            let tid = had.unwrap_or_else(|| {
                d.textures.insert(Texture {
                    id: 0,
                    name: upload.name.into(),
                    kind: upload.kind,
                    hash: hash.clone(),
                    size,
                    uploader: uid,
                    public: false,
                    upload_at: now,
                    likes: 0,
                })
            });
            if !in_closet(d, uid, tid) {
                d.closet.insert(ClosetItem { id: 0, uid, tid, name: upload.name.into() });
                d.textures.update(tid, |t| t.likes += 1);
            }
            // 同一张图以前按别的手臂传过：改成这次说的
            d.textures.update(tid, |t| t.kind = upload.kind);
            d.players.update(pid, |p| {
                *(if upload.kind.is_cape() { &mut p.tid_cape } else { &mut p.tid_skin }) = tid;
                p.last_modified = now;
            });
            Ok(Ok(()))
        })?
    }

    pub fn clear_for_player(&self, access: &str, uuid: &str, cape: bool) -> Result<(), YggError> {
        let now = self.clock.now();
        self.db.write(|d| {
            let (_, pid) = match self.own_player(d, access, uuid) {
                Ok(found) => found,
                Err(e) => return Ok(Err(e)),
            };
            d.players.update(pid, |p| {
                *(if cape { &mut p.tid_cape } else { &mut p.tid_skin }) = 0;
                p.last_modified = now;
            });
            Ok(Ok(()))
        })?
    }

    /// 令牌的主人和这个 UUID 的角色；不是他的不行。
    fn own_player(&self, d: &Data, access: &str, uuid: &str) -> Result<(u64, u64), YggError> {
        let token = valid_token(d, access, self.clock.now()).map_err(|_| YggError::unauthorized())?;
        let player = d
            .players
            .one(&PlayerKey::Uuid(uuid.into()))
            .ok_or_else(|| YggError::not_found(Refusal::new("yggdrasil.exceptions.player.not-existed")))?;
        if player.uid != token.uid {
            return Err(YggError::forbidden(Refusal::new("yggdrasil.exceptions.player.owner")));
        }
        Ok((token.uid, player.id))
    }

    /// 先放文件再写库：中途断电只会多出一个没人用的文件，不会有指着空文件的材质。
    pub(crate) fn store_file(&self, hash: &str, bytes: &[u8]) -> Result<(), Refusal> {
        let path = self.texture_path(hash);
        if path.exists() {
            return Ok(());
        }
        write_file(&path, bytes).map_err(|e| Refusal::storage(&e))
    }

    /// CustomSkinAPI R1 的角色信息（`Player::toJson`）。没有这个角色是 `None`。
    pub fn custom_skin_json(&self, name: &str) -> Result<Option<Value>, Refusal> {
        self.db.read(|d| {
            let Some(player) = d.players.one(&PlayerKey::Name(fold(name))) else { return Ok(None) };
            if d.users.get(player.uid).is_some_and(|u| u.is_banned()) {
                return Err(Refusal::new("general.player-banned").status(403));
            }
            let skin = d.textures.get(player.tid_skin);
            let model = skin.map_or("default", |t| t.kind.model());
            Ok(Some(json!({
                "username": player.name,
                "skins": { model: skin.map(|t| &t.hash) },
                "cape": d.textures.get(player.tid_cape).map(|t| &t.hash),
            })))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Image;
    use crate::site::NewUser;
    use crate::site::testing::site;

    #[test]
    fn one_picture_as_skin_and_cape() {
        let site = site();
        let user = NewUser { email: "a@x.com", password: "password1", nickname: "n", player: Some("Steve"), ip: None };
        site.register(user).unwrap();
        let login = site.authenticate("Steve", "password1", None).unwrap();
        let uuid = login.selected.unwrap().uuid;
        let file = Image::blank(64, 32).encode();
        let score = || site.db.read(|d| d.users.get(1).unwrap().score);
        let put = |kind| site.upload_for_player(&login.access_token, &uuid, &Upload { file: &file, kind, name: "x" }).unwrap();
        put(TextureKind::Steve);
        assert_eq!(score(), 990);
        put(TextureKind::Cape);
        assert_eq!(score(), 980);
        // 再传一样的不再扣，也不多出材质
        put(TextureKind::Steve);
        assert_eq!(score(), 980);
        site.db.read(|d| {
            let player = d.players.get(1).unwrap();
            assert_eq!((player.tid_skin, player.tid_cape, d.textures.len(), d.closet.len()), (1, 2, 2, 2));
            assert_eq!(d.textures.get(1).unwrap().kind, TextureKind::Steve);
        });
    }
}
