//! 皮肤库和衣柜。照 blessing-skin 的 `SkinlibController`、`ClosetController`，
//! 积分和材质的联动照它的 `Listeners`（account-web 的 design.md D6）。

use serde_json::{Value, json};

use super::textures::{bad_image, in_closet, pay};
use super::{Refusal, Site};
use crate::db::Data;
use crate::image;
use crate::model::{ClosetItem, ClosetKey, PlayerKey, Texture, TextureKey, TextureKind, User};
use crate::options::php_regex;
use crate::secret;

/// 皮肤库列表的条件。
#[derive(Default)]
pub struct Search {
    /// `None` 是任意手臂的皮肤。
    pub kind: Option<TextureKind>,
    pub keyword: String,
    pub uploader: Option<u64>,
    /// 按收藏数排，不然按时间。
    pub by_likes: bool,
    pub page: usize,
}

/// 网页上传的一张图。
pub struct NewTexture<'a> {
    pub name: &'a str,
    pub file: &'a [u8],
    pub kind: TextureKind,
    pub public: bool,
}

/// 做不成，可能带着"已经有的那一条"的编号。
pub struct Failure {
    pub why: Refusal,
    pub tid: Option<u64>,
}

impl From<Refusal> for Failure {
    fn from(why: Refusal) -> Failure {
        Failure { why, tid: None }
    }
}

/// 一页，格式照 Laravel 的分页。`page` 从 1 数。
pub fn paginate<T>(rows: &[T], page: usize, per_page: usize, show: impl Fn(&T) -> Value) -> Value {
    let per_page = per_page.clamp(1, 100);
    let page = page.max(1);
    let last_page = rows.len().div_ceil(per_page).max(1);
    let start = (page - 1).saturating_mul(per_page).min(rows.len());
    let shown = &rows[start..(start + per_page).min(rows.len())];
    let edge = |n: usize| if shown.is_empty() { Value::Null } else { json!(n) };
    json!({
        "current_page": page,
        "data": shown.iter().map(show).collect::<Vec<_>>(),
        "from": edge(start + 1),
        "to": edge(start + shown.len()),
        "last_page": last_page,
        "per_page": per_page,
        "total": rows.len(),
    })
}

/// 不分大小写地包含。
pub(crate) fn contains(text: &str, part: &str) -> bool {
    text.to_lowercase().contains(&part.to_lowercase())
}

fn may_see(texture: &Texture, viewer: Option<&User>) -> bool {
    texture.public || viewer.is_some_and(|u| u.id == texture.uploader || u.is_admin())
}

fn check_name(d: &Data, name: &str) -> Result<(), Refusal> {
    let rule = d.opt("texture_name_regexp");
    let good = !name.chars().any(char::is_control) && (rule.is_empty() || php_regex(rule).is_some_and(|r| r.is_match(name)));
    if good { Ok(()) } else { Err(Refusal::new("validation.regex").arg("attribute", "name").status(422)) }
}

fn award(d: &mut Data, uid: u64, score: i64) {
    d.users.update(uid, |u| u.score += score);
}

/// 从别人的衣柜和角色身上拿掉，退他们的收藏积分。上传者自己的不动。
fn take_from_others(d: &mut Data, texture: &Texture, now: i64) {
    let refund = if d.opt_bool("return_score") { d.opt_int("score_per_closet_item") } else { 0 };
    let others = d.closet.find(&ClosetKey::Texture(texture.id)).filter(|i| i.uid != texture.uploader);
    let others: Vec<(u64, u64)> = others.map(|i| (i.id, i.uid)).collect();
    for (item, uid) in &others {
        d.closet.remove(*item);
        award(d, *uid, refund);
    }
    d.textures.update(texture.id, |t| t.likes -= others.len() as i64);
    undress(d, texture.id, now, |uid| uid != texture.uploader);
}

/// 把穿着这个材质的角色身上的清掉，`whose` 挑哪些主人的。
pub(crate) fn undress(d: &mut Data, tid: u64, now: i64, whose: impl Fn(u64) -> bool) {
    let wearing = d.players.find(&PlayerKey::Texture(tid)).filter(|p| whose(p.uid));
    let wearing: Vec<u64> = wearing.map(|p| p.id).collect();
    for pid in wearing {
        d.players.update(pid, |p| {
            // 皮肤、披风两格都看：原版不查材质的种类，两格都可能放着它
            if p.tid_skin == tid {
                p.tid_skin = 0;
            }
            if p.tid_cape == tid {
                p.tid_cape = 0;
            }
            p.last_modified = now;
        });
    }
}

/// 删掉一条材质记录和指着它的一切。文件由 [`Site::sweep_file`] 另外删。
pub(crate) fn remove_texture(d: &mut Data, tid: u64, now: i64) {
    let Some(texture) = d.textures.get(tid).cloned() else { return };
    take_from_others(d, &texture, now);
    undress(d, tid, now, |_| true);
    let own: Vec<u64> = d.closet.find(&ClosetKey::Texture(tid)).map(|i| i.id).collect();
    for item in own {
        d.closet.remove(item);
    }
    let mut score = 0;
    if d.opt_bool("return_score") {
        score += texture.size * d.opt_int(per_storage(texture.public));
    }
    if texture.public && d.opt_bool("take_back_scores_after_deletion") {
        score -= d.opt_int("score_award_per_texture");
    }
    award(d, texture.uploader, score);
    d.textures.remove(tid);
}

fn per_storage(public: bool) -> &'static str {
    if public { "score_per_storage" } else { "private_score_per_storage" }
}

impl Site {
    /// 材质的 JSON，字段照 blessing-skin 的 `textures` 表。
    pub fn texture_json(&self, t: &Texture) -> Value {
        json!({
            "tid": t.id, "name": t.name, "type": t.kind, "hash": t.hash, "size": t.size, "uploader": t.uploader,
            "public": t.public, "upload_at": self.time_text(t.upload_at), "likes": t.likes,
        })
    }

    pub fn library(&self, viewer: Option<&User>, search: &Search) -> Value {
        self.db.read(|d| {
            let mut found: Vec<&Texture> = d
                .textures
                .iter()
                .rev()
                .filter(|t| match search.kind {
                    None => !t.kind.is_cape(),
                    Some(kind) => t.kind == kind,
                })
                .filter(|t| may_see(t, viewer))
                .filter(|t| search.uploader.is_none_or(|uid| t.uploader == uid))
                .filter(|t| contains(&t.name, &search.keyword))
                .collect();
            // 已经是新的在前，排序稳定，一样多的也是新的在前
            if search.by_likes {
                found.sort_by_key(|t| std::cmp::Reverse(t.likes));
            }
            paginate(&found, search.page, 20, |t| {
                let mut row = self.texture_json(t);
                row["nickname"] = json!(d.users.get(t.uploader).map(|u| &u.nickname));
                row
            })
        })
    }

    /// 看一个材质。私有的只给上传者和管理员。
    pub fn view_texture(&self, viewer: Option<&User>, tid: u64) -> Result<Texture, Refusal> {
        self.db.read(|d| {
            let deleted = || Refusal::new("skinlib.show.deleted").status(404);
            let texture = d.textures.get(tid).ok_or_else(deleted)?;
            if may_see(texture, viewer) {
                return Ok(texture.clone());
            }
            Err(match d.opt("status_code_for_private") {
                "404" => deleted(),
                _ => Refusal::new("skinlib.show.private").status(403),
            })
        })
    }

    /// 详情页要的材质。文件已经没了的当它不存在，照设置顺便删掉记录。
    pub fn shown_texture(&self, viewer: Option<&User>, tid: u64) -> Result<Texture, Refusal> {
        let texture = self.view_texture(viewer, tid)?;
        if self.texture_path(&texture.hash).exists() {
            return Ok(texture);
        }
        let now = self.clock.now();
        self.db.write(|d| {
            if d.opt_bool("auto_del_invalid_texture") {
                remove_texture(d, tid, now);
            }
            Ok(())
        })?;
        Err(Refusal::new("skinlib.show.deleted").status(404))
    }

    /// 上传到皮肤库，自动放进衣柜。返回材质编号。
    pub fn upload_texture(&self, uid: u64, new: &NewTexture) -> Result<u64, Failure> {
        let max_width = self.db.read(|d| {
            check_name(d, new.name)?;
            Ok::<_, Refusal>(d.opt_int("max_texture_width"))
        })?;
        let clean = image::clean(new.file, new.kind, max_width as u32).map_err(|e| bad_image(e, new.kind, max_width))?;
        let hash = secret::sha256_hex(&clean);
        let size = clean.len().div_ceil(1024) as i64;
        let now = self.clock.now();
        let mut repeated = None;
        let done = self.db.write(|d| {
            let same = d.textures.find(&TextureKey::Hash(hash.clone())).find(|t| t.public || t.uploader == uid);
            if let Some(same) = same {
                repeated = Some(same.id);
                return Err(Refusal::new("skinlib.upload.repeated").code(2));
            }
            let mut cost = size * d.opt_int(per_storage(new.public)) + d.opt_int("score_per_closet_item");
            // 原版私有的也减，收回时却只收公开的；照界面上写的，只奖励公开的
            if new.public {
                cost -= d.opt_int("score_award_per_texture");
            }
            pay(d, uid, cost)?;
            // 拿着写锁放文件：不会和删掉最后一条同图材质的人撞上
            self.store_file(&hash, &clean)?;
            let tid = d.textures.insert(Texture {
                id: 0,
                name: new.name.into(),
                kind: new.kind,
                hash: hash.clone(),
                size,
                uploader: uid,
                public: new.public,
                upload_at: now,
                likes: 1,
            });
            d.closet.insert(ClosetItem { id: 0, uid, tid, name: new.name.into() });
            Ok(tid)
        });
        done.map_err(|why| Failure { why, tid: repeated })
    }

    /// 没有材质用着的文件删掉。
    pub(crate) fn sweep_file(&self, hash: &str) {
        let _ = self.db.write(|d| {
            if d.textures.one(&TextureKey::Hash(hash.into())).is_some() {
                return Ok(());
            }
            match std::fs::remove_file(self.texture_path(hash)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => eprintln!("删不掉材质文件 {hash}：{e}"),
                _ => {}
            }
            self.forget_drawn(hash);
            Ok(())
        });
    }

    /// 上传者和管理员才能改的材质。
    fn own_texture(d: &Data, user: &User, tid: u64) -> Result<Texture, Refusal> {
        let texture = d.textures.get(tid).ok_or_else(|| Refusal::new("skinlib.non-existent").status(404))?;
        if texture.uploader != user.id && !user.is_admin() {
            return Err(Refusal::new("skinlib.no-permission").status(403));
        }
        Ok(texture.clone())
    }

    pub fn delete_texture(&self, user: &User, tid: u64) -> Result<(), Refusal> {
        let now = self.clock.now();
        let hash = self.db.write(|d| {
            let texture = Site::own_texture(d, user, tid)?;
            remove_texture(d, tid, now);
            Ok(texture.hash)
        })?;
        self.sweep_file(&hash);
        Ok(())
    }

    pub fn rename_texture(&self, user: &User, tid: u64, name: &str) -> Result<(), Refusal> {
        self.db.write(|d| {
            Site::own_texture(d, user, tid)?;
            check_name(d, name)?;
            d.textures.update(tid, |t| t.name = name.into());
            Ok(())
        })
    }

    pub fn set_texture_kind(&self, user: &User, tid: u64, kind: TextureKind) -> Result<(), Refusal> {
        self.db.write(|d| {
            Site::own_texture(d, user, tid)?;
            d.textures.update(tid, |t| t.kind = kind);
            Ok(())
        })
    }

    /// 公开和私有之间切换，返回现在是不是公开。
    pub fn toggle_texture_privacy(&self, user: &User, tid: u64) -> Result<bool, Failure> {
        let now = self.clock.now();
        let mut repeated = None;
        let done = self.db.write(|d| {
            let texture = Site::own_texture(d, user, tid)?;
            let gap = texture.size * (d.opt_int("private_score_per_storage") - d.opt_int("score_per_storage"));
            let mut score = if texture.public { -gap } else { gap };
            if texture.public && d.opt_bool("take_back_scores_after_deletion") {
                score -= d.opt_int("score_award_per_texture");
            }
            // 上传者删了号就不算积分
            if d.users.get(texture.uploader).is_some_and(|u| u.score + score < 0) {
                return Err(Refusal::new("skinlib.upload.lack-score"));
            }
            if !texture.public
                && let Some(same) = d.textures.find(&TextureKey::Hash(texture.hash.clone())).find(|t| t.public)
            {
                repeated = Some(same.id);
                return Err(Refusal::new("skinlib.upload.repeated").code(2));
            }
            award(d, texture.uploader, score);
            d.textures.update(tid, |t| t.public = !t.public);
            if texture.public {
                take_from_others(d, &texture, now);
            }
            Ok(!texture.public)
        });
        done.map_err(|why| Failure { why, tid: repeated })
    }

    // ---- 衣柜 ----

    pub fn closet(&self, uid: u64, cape: bool, keyword: &str, page: usize, per_page: usize) -> Value {
        self.db.read(|d| {
            let mut found: Vec<(&Texture, &ClosetItem)> = d
                .closet
                .find(&ClosetKey::Owner(uid))
                .filter_map(|item| Some((d.textures.get(item.tid)?, item)))
                .filter(|(t, item)| t.kind.is_cape() == cape && contains(&item.name, keyword))
                .collect();
            found.sort_by_key(|(t, _)| std::cmp::Reverse(t.id));
            paginate(&found, page, per_page, |(t, item)| self.closet_json(t, item))
        })
    }

    /// 一个用户衣柜里的全部材质。
    pub fn whole_closet(&self, uid: u64) -> Result<Value, Refusal> {
        self.db.read(|d| {
            d.users.get(uid).ok_or_else(|| Refusal::new("errors.http.msg-404").status(404))?;
            let items = d.closet.find(&ClosetKey::Owner(uid));
            Ok(items.filter_map(|item| Some(self.closet_json(d.textures.get(item.tid)?, item))).collect())
        })
    }

    pub(crate) fn closet_json(&self, t: &Texture, item: &ClosetItem) -> Value {
        let mut row = self.texture_json(t);
        row["pivot"] = json!({ "user_uid": item.uid, "texture_tid": item.tid, "item_name": item.name });
        row
    }

    pub fn closet_ids(&self, uid: u64) -> Vec<u64> {
        self.db.read(|d| d.closet.find(&ClosetKey::Owner(uid)).map(|i| i.tid).collect())
    }

    pub fn add_to_closet(&self, user: &User, tid: u64, name: &str) -> Result<(), Refusal> {
        self.db.write(|d| {
            let cost = d.opt_int("score_per_closet_item");
            if d.users.get(user.id).is_none_or(|u| u.score < cost) {
                return Err(Refusal::new("user.closet.add.lack-score"));
            }
            let texture = d.textures.get(tid).cloned().ok_or_else(|| Refusal::new("user.closet.add.not-found"))?;
            if !may_see(&texture, Some(user)) {
                return Err(Refusal::new("skinlib.show.private"));
            }
            if in_closet(d, user.id, tid) {
                return Err(Refusal::new("user.closet.add.repeated"));
            }
            award(d, user.id, -cost);
            d.closet.insert(ClosetItem { id: 0, uid: user.id, tid, name: name.into() });
            d.textures.update(tid, |t| t.likes += 1);
            if texture.uploader != user.id {
                let like = d.opt_int("score_award_per_like");
                award(d, texture.uploader, like);
            }
            Ok(())
        })
    }

    pub fn rename_closet_item(&self, uid: u64, tid: u64, name: &str) -> Result<(), Refusal> {
        self.db.write(|d| {
            let item = d.closet.one(&ClosetKey::Item(uid, tid)).map(|i| i.id);
            let item = item.ok_or_else(|| Refusal::new("user.closet.remove.non-existent"))?;
            d.closet.update(item, |i| i.name = name.into());
            Ok(())
        })
    }

    pub fn remove_from_closet(&self, uid: u64, tid: u64) -> Result<(), Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            let item = d.closet.one(&ClosetKey::Item(uid, tid)).map(|i| i.id);
            let item = item.ok_or_else(|| Refusal::new("user.closet.remove.non-existent"))?;
            d.closet.remove(item);
            if d.opt_bool("return_score") {
                let refund = d.opt_int("score_per_closet_item");
                award(d, uid, refund);
            }
            d.textures.update(tid, |t| t.likes -= 1);
            // 收藏自己的没有奖励过，也不扣；原版这里不分，会白扣
            if let Some(uploader) = d.textures.get(tid).map(|t| t.uploader).filter(|u| *u != uid) {
                let like = d.opt_int("score_award_per_like");
                award(d, uploader, -like);
            }
            undress(d, tid, now, |owner| owner == uid);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Image;
    use crate::site::NewUser;
    use crate::site::testing::{TestSite, site};

    fn user(site: &TestSite, name: &str) -> User {
        let email = format!("{name}@x.com");
        let new = NewUser { email: &email, password: "password1", nickname: name, player: Some(name), ip: None };
        let uid = site.register(new).unwrap();
        site.db.read(|d| d.users.get(uid).unwrap().clone())
    }

    fn score(site: &TestSite, user: &User) -> i64 {
        site.db.read(|d| d.users.get(user.id).unwrap().score)
    }

    fn picture(shade: u8) -> Vec<u8> {
        let mut image = Image::blank(64, 64);
        image.set(0, 0, [shade, 0, 0, 255]);
        image.encode()
    }

    fn upload(site: &TestSite, user: &User, shade: u8, public: bool) -> Result<u64, Failure> {
        site.upload_texture(user.id, &NewTexture { name: "x", file: &picture(shade), kind: TextureKind::Steve, public })
    }

    fn worth(site: &TestSite) {
        for (name, value) in [
            ("score_per_closet_item", "7"),
            ("score_award_per_like", "3"),
            ("score_award_per_texture", "20"),
            ("score_per_storage", "1"),
            ("private_score_per_storage", "10"),
        ] {
            site.set_option(name, value).unwrap();
        }
    }

    #[test]
    fn closet_scores_come_back() {
        let site = site();
        worth(&site);
        let (a, b) = (user(&site, "aaa"), user(&site, "bbb"));
        let tid = upload(&site, &a, 1, true).ok().unwrap();
        assert_eq!(score(&site, &a), 1000 - 1 - 7 + 20);
        site.add_to_closet(&b, tid, "y").unwrap();
        assert_eq!((score(&site, &a), score(&site, &b)), (1015, 993));
        site.db.write(|d| Ok(d.players.update(2, |p| p.tid_skin = tid))).unwrap();
        site.remove_from_closet(b.id, tid).unwrap();
        assert_eq!((score(&site, &a), score(&site, &b)), (1012, 1000));
        site.db.read(|d| assert_eq!((d.players.get(2).unwrap().tid_skin, d.textures.get(tid).unwrap().likes), (0, 1)));
        // 移除自己的不扣收藏奖励
        site.remove_from_closet(a.id, tid).unwrap();
        assert_eq!(score(&site, &a), 1019);
    }

    #[test]
    fn going_private_and_back() {
        let site = site();
        worth(&site);
        let (a, b) = (user(&site, "aaa"), user(&site, "bbb"));
        let tid = upload(&site, &a, 1, true).ok().unwrap();
        site.add_to_closet(&b, tid, "y").unwrap();
        site.db.write(|d| Ok(d.players.update(1, |p| p.tid_skin = tid) && d.players.update(2, |p| p.tid_skin = tid))).unwrap();
        let before = score(&site, &a);
        assert!(matches!(site.toggle_texture_privacy(&a, tid), Ok(false)));
        assert_eq!((score(&site, &a), score(&site, &b)), (before - 9 - 20, 1000));
        site.db.read(|d| {
            assert_eq!((d.players.get(1).unwrap().tid_skin, d.players.get(2).unwrap().tid_skin), (tid, 0));
            assert_eq!((d.closet.len(), d.textures.get(tid).unwrap().likes), (1, 1));
        });
        // 这期间别人公开传了一样的，就不能再公开
        let other = upload(&site, &b, 1, true).ok().unwrap();
        assert_eq!(site.toggle_texture_privacy(&a, tid).err().unwrap().tid, Some(other));
        site.delete_texture(&b, other).unwrap();
        assert!(matches!(site.toggle_texture_privacy(&a, tid), Ok(true)));
        // 不够扣就不让改
        site.db.write(|d| Ok(d.users.update(a.id, |u| u.score = 28))).unwrap();
        assert_eq!(site.toggle_texture_privacy(&a, tid).err().unwrap().why.key, "skinlib.upload.lack-score");
    }

    #[test]
    fn deleting_cleans_everything_and_keeps_shared_files() {
        let site = site();
        worth(&site);
        let (a, b) = (user(&site, "aaa"), user(&site, "bbb"));
        let one = upload(&site, &a, 1, false).ok().unwrap();
        let two = upload(&site, &b, 1, false).ok().unwrap();
        let hash = site.db.read(|d| d.textures.get(one).unwrap().hash.clone());
        site.db.write(|d| Ok(d.players.update(1, |p| p.tid_skin = one))).unwrap();
        site.delete_texture(&a, one).unwrap();
        // 收藏的 7 分不退给上传者，照 CleanUpCloset
        assert_eq!(score(&site, &a), 993);
        assert_eq!(site.db.read(|d| (d.players.get(1).unwrap().tid_skin, d.closet.len())), (0, 1));
        assert!(site.texture_file(&hash).unwrap().is_some());
        assert_eq!(site.delete_texture(&a, two).unwrap_err().status, 403);
        site.delete_texture(&b, two).unwrap();
        assert!(site.texture_file(&hash).unwrap().is_none());
    }

    #[test]
    fn repeated_upload_costs_nothing() {
        let site = site();
        let (a, b) = (user(&site, "aaa"), user(&site, "bbb"));
        let tid = upload(&site, &a, 1, true).ok().unwrap();
        let again = upload(&site, &b, 1, false).err().unwrap();
        assert_eq!((again.tid, again.why.code, score(&site, &b)), (Some(tid), 2, 1000));
    }

    #[test]
    fn pages() {
        let rows: Vec<u32> = (1..=5).collect();
        let page = paginate(&rows, 2, 2, |n| json!(n));
        assert_eq!(page, json!({"current_page": 2, "data": [3, 4], "from": 3, "to": 4, "last_page": 3, "per_page": 2, "total": 5}));
        let page = paginate(&rows, usize::MAX, 2, |n| json!(n));
        assert_eq!((page["data"].clone(), page["from"].clone()), (json!([]), Value::Null));
    }
}
