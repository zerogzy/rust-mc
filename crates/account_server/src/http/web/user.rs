//! 用户中心的接口：签到、资料、通知、角色、衣柜。
//! 照 blessing-skin 的 `UserController`、`PlayerController`、`ClosetController`、`NotificationsController`。

use axum::Router;
use axum::routing::{delete, get, post, put};
use serde_json::{Value, json};

use super::page::markdown;
use super::{App, Done, Visit, act, fetch};
use crate::Site;
use crate::site::{Failure, Refusal};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/user/score-info", get(fetch(|s, v| Ok(s.score_info(v.user().id)))))
        .route("/user/sign", post(act(sign)))
        .route("/user/profile", post(act(profile)))
        .route("/user/profile/avatar", post(act(avatar)))
        .route("/user/dark-mode", put(act(dark_mode)))
        .route("/user/email-verification", post(act(resend)))
        .route("/user/notifications", get(fetch(|s, v| Ok(s.unread(v.user().id)))))
        .route("/user/notifications/{id}", post(fetch(read_notice)))
        .route("/user/ygg-log/list", get(fetch(|s, v| Ok(s.ygg_logs(Some(v.user().id), v.page())))))
        .route("/user/player", post(act(add_player)))
        .route("/user/player/list", get(fetch(|s, v| Ok(s.players_json(v.user().id)))))
        .route("/user/player/{id}", delete(act(delete_player)))
        .route("/user/player/{id}/name", put(act(rename_player)))
        .route("/user/player/{id}/textures", put(act(dress)).delete(act(undress)))
        .route("/user/closet", post(act(add_item)))
        .route("/user/closet/list", get(fetch(closet)))
        .route("/user/closet/ids", get(fetch(|s, v| Ok(json!(s.closet_ids(v.user().id))))))
        .route("/user/closet/{id}", put(act(rename_item)).delete(act(remove_item)))
}

/// `/api` 下的，[`super::api`] 认令牌、查权限范围。
pub fn api() -> Router<App> {
    Router::new()
        .route("/api/user", get(fetch(myself)))
        .route("/api/user/notifications", get(fetch(|s, v| Ok(s.unread(v.user().id)))))
        .route("/api/user/notifications/{id}", post(fetch(read_notice)))
        .route("/api/players", get(fetch(|s, v| Ok(s.players_json(v.user().id)))).post(act(add_player)))
        .route("/api/players/{id}", delete(act(delete_player)))
        .route("/api/players/{id}/name", put(act(rename_player)))
        .route("/api/players/{id}/textures", put(act(dress)).delete(act(undress)))
        .route("/api/closet", get(fetch(closet)).post(act(add_item)))
        .route("/api/closet/{id}", put(act(rename_item)).delete(act(remove_item)))
}

type Outcome = Result<Done, Failure>;

fn myself(s: &Site, v: &Visit) -> Result<Value, Refusal> {
    let mut out = s.user_json(v.user());
    // 注册地址不给应用，照原版
    if let Some(out) = out.as_object_mut() {
        out.remove("ip");
    }
    Ok(out)
}

fn resend(s: &Site, v: &Visit) -> Outcome {
    s.resend_verification(v.user(), v.locale)?;
    Ok(Done::new("user.verification.success"))
}

fn sign(s: &Site, v: &Visit) -> Outcome {
    let (got, score) = s.sign(v.user().id)?;
    Ok(Done::new("user.sign-success").arg("score", got).data(json!({ "score": score })))
}

fn profile(s: &Site, v: &Visit) -> Outcome {
    let uid = v.user().id;
    match v.text("action").as_deref() {
        Some("nickname") => {
            let nickname = v.need_len("new_nickname", 1, 255)?;
            s.set_nickname(uid, &nickname)?;
            Ok(Done::new("user.profile.nickname.success").arg("nickname", nickname).redirect("/user/profile"))
        }
        Some("password") => {
            let current = v.need_len("current_password", 6, 32)?;
            s.change_own_password(uid, &current, &v.need_len("new_password", 8, 32)?)?;
            Ok(Done::new("user.profile.password.success").redirect("/auth/login"))
        }
        Some("email") => {
            let email = v.need("email")?;
            s.change_own_email(uid, &email, &v.need_len("password", 6, 32)?)?;
            Ok(Done::new("user.profile.email.success").redirect("/auth/login"))
        }
        Some("delete") => {
            s.delete_own_account(uid, &v.need_len("password", 6, 32)?)?;
            Ok(Done::new("user.profile.delete.success").redirect("/"))
        }
        _ => Err(Refusal::new("general.illegal-parameters").into()),
    }
}

fn avatar(s: &Site, v: &Visit) -> Outcome {
    s.set_avatar(v.user(), v.need_id("tid")?)?;
    Ok(Done::new("user.profile.avatar.success"))
}

fn dark_mode(s: &Site, v: &Visit) -> Outcome {
    s.toggle_dark_mode(v.user().id)?;
    Ok(Done::new("general.op-success"))
}

fn read_notice(s: &Site, v: &Visit) -> Result<Value, Refusal> {
    let notice = s.read_notice(v.user().id, v.id()?)?;
    Ok(json!({ "title": notice.title, "content": markdown(&notice.content), "time": s.time_text(notice.created_at) }))
}

// ---- 角色 ----

fn add_player(s: &Site, v: &Visit) -> Outcome {
    let name = v.need("name")?;
    let pid = s.add_player(v.user().id, &name)?;
    let player = s.player(pid).map(|p| s.player_json(&p)).unwrap_or_default();
    Ok(Done::new("user.player.add.success").arg("name", name).data(player))
}

fn delete_player(s: &Site, v: &Visit) -> Outcome {
    let name = s.delete_player(v.user().id, v.id()?)?;
    Ok(Done::new("user.player.delete.success").arg("name", name))
}

fn rename_player(s: &Site, v: &Visit) -> Outcome {
    let old = s.own_player_of(v.user().id, v.id()?)?;
    let name = v.need("name")?;
    s.rename_player(old.id, &name)?;
    let player = s.player(old.id).map(|p| s.player_json(&p)).unwrap_or_default();
    Ok(Done::new("user.player.rename.success").arg("old", old.name).arg("new", name).data(player))
}

fn dress(s: &Site, v: &Visit) -> Outcome {
    // 空的和 0 是不动这一样，照原版
    let tid = |name: &'static str| match v.text(name) {
        None => Ok(None),
        Some(_) => v.need_id(name).map(|tid| Some(tid).filter(|t| *t != 0)),
    };
    let player = s.dress_player(v.user().id, v.id()?, tid("skin")?, tid("cape")?)?;
    Ok(Done::new("user.player.set.success").arg("name", &player.name).data(s.player_json(&player)))
}

fn undress(s: &Site, v: &Visit) -> Outcome {
    let listed = |name: &str| {
        let types = v.input.get("type").and_then(Value::as_array);
        v.input.contains_key(name) || types.is_some_and(|t| t.iter().any(|t| t == name))
    };
    let player = s.undress_player(v.user().id, v.id()?, listed("skin"), listed("cape"))?;
    Ok(Done::new("user.player.clear.success").arg("name", &player.name).data(s.player_json(&player)))
}

// ---- 衣柜 ----

fn closet(s: &Site, v: &Visit) -> Result<Value, Refusal> {
    let cape = v.text("category").as_deref() == Some("cape");
    let per_page = v.text("perPage").and_then(|n| n.parse().ok()).unwrap_or(6);
    Ok(s.closet(v.user().id, cape, &v.text("q").unwrap_or_default(), v.page(), per_page))
}

fn add_item(s: &Site, v: &Visit) -> Outcome {
    let tid = v.need_id("tid")?;
    let name = v.need_len("name", 1, 255)?;
    s.add_to_closet(v.user(), tid, &name)?;
    Ok(Done::new("user.closet.add.success").arg("name", name))
}

fn rename_item(s: &Site, v: &Visit) -> Outcome {
    let name = v.need_len("name", 1, 255)?;
    s.rename_closet_item(v.user().id, v.id()?, &name)?;
    Ok(Done::new("user.closet.rename.success").arg("name", name))
}

fn remove_item(s: &Site, v: &Visit) -> Outcome {
    s.remove_from_closet(v.user().id, v.id()?)?;
    Ok(Done::new("user.closet.remove.success"))
}
