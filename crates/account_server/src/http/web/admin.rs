//! 管理后台的接口。登录和管理员权限由 [`super::layer`] 查，能不能动某个用户由业务查。

use axum::Router;
use axum::routing::{delete, get, post, put};
use serde_json::{Value, json};

use super::{App, Done, Visit, act, fetch, invalid};
use crate::Site;
use crate::model::Permission;
use crate::site::{Failure, Receiver, Refusal, Review};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/admin/chart", get(fetch(|s, v| Ok(s.chart(v.locale)))))
        .route("/admin/notifications/send", post(act(notify)))
        .route("/admin/customize", post(act(options)))
        .route("/admin/score", post(act(options)))
        .route("/admin/options", post(act(options)))
        .route("/admin/resource", post(act(options)))
        .route("/admin/ygg", post(act(options)))
        .route("/admin/cache", delete(act(clear_cache)))
        .route("/admin/users/list", get(fetch(|s, v| Ok(s.list_users(&query(v), v.page())))))
        .route("/admin/users/{id}", delete(act(delete_user)))
        .route("/admin/users/{id}/email", put(act(email)))
        .route("/admin/users/{id}/verification", put(act(verification)))
        .route("/admin/users/{id}/nickname", put(act(nickname)))
        .route("/admin/users/{id}/password", put(act(password)))
        .route("/admin/users/{id}/score", put(act(score)))
        .route("/admin/users/{id}/permission", put(act(permission)))
        .route("/admin/players/list", get(fetch(|s, v| Ok(s.list_players(&query(v), v.page())))))
        .route("/admin/players/{id}", delete(act(delete_player)))
        .route("/admin/players/{id}/name", put(act(player_name)))
        .route("/admin/players/{id}/owner", put(act(player_owner)))
        .route("/admin/players/{id}/textures", put(act(player_texture)))
        .route("/admin/closet/{id}", post(act(|s, v| closet(s, v, true))).delete(act(|s, v| closet(s, v, false))))
        .route("/admin/reports/list", get(fetch(|s, v| Ok(s.list_reports(&query(v), v.page())))))
        .route("/admin/reports/{id}", put(act(review)))
        .route("/admin/i18n/list", get(fetch(|s, v| Ok(s.list_lines(v.locale, v.page())))))
        .route("/admin/i18n", post(act(add_line)))
        .route("/admin/i18n/{id}", put(act(update_line)).delete(act(delete_line)))
        .route("/admin/ygg-log/list", get(fetch(|s, v| Ok(s.ygg_logs(None, v.page())))))
}

/// `/api/admin` 下的，[`super::api`] 认令牌、查管理员和权限范围。
pub fn api() -> Router<App> {
    Router::new()
        .route("/api/admin/users", get(fetch(|s, v| Ok(s.list_users(&query(v), v.page())))))
        .route("/api/admin/users/{id}", delete(act(delete_user)))
        .route("/api/admin/users/{id}/email", put(act(email)))
        .route("/api/admin/users/{id}/verification", put(act(verification)))
        .route("/api/admin/users/{id}/nickname", put(act(nickname)))
        .route("/api/admin/users/{id}/password", put(act(password)))
        .route("/api/admin/users/{id}/score", put(act(score)))
        .route("/api/admin/users/{id}/permission", put(act(permission)))
        .route("/api/admin/players", get(fetch(|s, v| Ok(s.list_players(&query(v), v.page())))))
        .route("/api/admin/players/{id}", delete(act(delete_player)))
        .route("/api/admin/players/{id}/name", put(act(player_name)))
        .route("/api/admin/players/{id}/owner", put(act(player_owner)))
        .route("/api/admin/players/{id}/textures", put(act(player_texture)))
        .route(
            "/api/admin/closet/{id}",
            get(fetch(|s, v| s.whole_closet(v.id()?))).post(act(|s, v| closet(s, v, true))).delete(act(|s, v| closet(s, v, false))),
        )
        .route("/api/admin/reports", get(fetch(|s, v| Ok(s.list_reports(&query(v), v.page())))))
        .route("/api/admin/reports/{id}", put(act(review)))
        .route("/api/admin/notifications", post(act(notify)))
}

type Outcome = Result<Done, Failure>;

fn query(v: &Visit) -> String {
    v.text("q").unwrap_or_default()
}

fn delete_user(s: &Site, v: &Visit) -> Outcome {
    s.delete_user(v.user().id, v.id()?)?;
    Ok(Done::new("admin.users.operations.delete.success"))
}

fn email(s: &Site, v: &Visit) -> Outcome {
    s.set_user_email(v.user().id, v.id()?, &v.need("email")?)?;
    Ok(Done::new("admin.users.operations.email.success"))
}

fn verification(s: &Site, v: &Visit) -> Outcome {
    s.toggle_verified(v.user().id, v.id()?)?;
    Ok(Done::new("admin.users.operations.verification.success"))
}

fn nickname(s: &Site, v: &Visit) -> Outcome {
    let nickname = v.need_len("nickname", 1, 255)?;
    s.set_user_nickname(v.user().id, v.id()?, &nickname)?;
    Ok(Done::new("admin.users.operations.nickname.success").arg("new", nickname))
}

fn password(s: &Site, v: &Visit) -> Outcome {
    s.set_user_password(v.user().id, v.id()?, &v.need_len("password", 8, 32)?)?;
    Ok(Done::new("admin.users.operations.password.success"))
}

fn integer(v: &Visit, name: &'static str) -> Result<i64, Refusal> {
    // 再大加减几次就溢出了
    let n = v.need(name)?.trim().parse::<i64>().ok().filter(|n| n.abs() <= 1 << 40);
    n.ok_or_else(|| invalid("validation.integer", name))
}

fn score(s: &Site, v: &Visit) -> Outcome {
    s.set_user_score(v.user().id, v.id()?, integer(v, "score")?)?;
    Ok(Done::new("admin.users.operations.score.success"))
}

fn permission(s: &Site, v: &Visit) -> Outcome {
    let wanted = Permission::from_i64(integer(v, "permission")?).filter(|p| *p < Permission::SuperAdmin);
    let wanted = wanted.ok_or_else(|| invalid("validation.in", "permission"))?;
    s.set_user_permission(v.user().id, v.id()?, wanted)?;
    Ok(Done::new("admin.users.operations.permission"))
}

fn delete_player(s: &Site, v: &Visit) -> Outcome {
    s.admin_delete_player(v.user().id, v.id()?)?;
    Ok(Done::new("admin.players.delete.success"))
}

fn player_name(s: &Site, v: &Visit) -> Outcome {
    let name = v.need("player_name")?;
    s.admin_rename_player(v.user().id, v.id()?, &name)?;
    Ok(Done::new("admin.players.name.success").arg("player", name))
}

fn player_owner(s: &Site, v: &Visit) -> Outcome {
    let (player, user) = s.set_player_owner(v.user().id, v.id()?, v.need_id("uid")?)?;
    Ok(Done::new("admin.players.owner.success").arg("player", player).arg("user", user))
}

fn player_texture(s: &Site, v: &Visit) -> Outcome {
    let cape = match v.need("type")?.as_str() {
        "skin" => false,
        "cape" => true,
        _ => return Err(invalid("validation.in", "type").into()),
    };
    let player = s.set_player_texture(v.user().id, v.id()?, cape, v.need_id("tid")?)?;
    Ok(Done::new("admin.players.textures.success").arg("player", player))
}

fn closet(s: &Site, v: &Visit, add: bool) -> Outcome {
    let data = s.admin_closet(v.user().id, v.id()?, v.need_id("tid")?, add)?;
    Ok(Done::new("general.op-success").data(data))
}

fn review(s: &Site, v: &Visit) -> Outcome {
    let action = match v.need("action")?.as_str() {
        "delete" => Review::Delete,
        "ban" => Review::Ban,
        "reject" => Review::Reject,
        _ => return Err(invalid("validation.in", "action").into()),
    };
    let (status, message) = s.review(v.user(), v.id()?, action)?;
    Ok(Done::new(message).data(json!({ "status": status })))
}

fn notify(s: &Site, v: &Visit) -> Outcome {
    let to = match v.need("receiver")?.as_str() {
        "all" => Receiver::All,
        "normal" => Receiver::Normal,
        "uid" => Receiver::Id(v.need_id("uid")?),
        "email" => Receiver::Email(v.need("email")?),
        _ => return Err(invalid("validation.in", "receiver").into()),
    };
    s.notify(&to, &v.need_len("title", 1, 20)?, &v.text("content").unwrap_or_default())?;
    Ok(Done::new("admin.notifications.send.success").redirect("/admin"))
}

fn add_line(s: &Site, v: &Visit) -> Outcome {
    s.add_line(v.locale, &v.need("group")?, &v.need("key")?, &v.need("text")?)?;
    Ok(Done::new("admin.i18n.added").redirect("/admin/i18n"))
}

fn update_line(s: &Site, v: &Visit) -> Outcome {
    s.update_line(v.id()?, v.locale, &v.need("text")?)?;
    Ok(Done::new("admin.i18n.updated"))
}

fn delete_line(s: &Site, v: &Visit) -> Outcome {
    s.delete_line(v.id()?)?;
    Ok(Done::new("admin.i18n.deleted"))
}

fn clear_cache(s: &Site, _: &Visit) -> Outcome {
    s.clear_cache()?;
    Ok(Done::new("options.cache.cleared"))
}

/// 改站点设置：给了哪几项就改哪几项。哪一页都能改全部的，页面只是分类。
fn options(s: &Site, v: &Visit) -> Outcome {
    let mut values = Vec::new();
    for (name, value) in v.input.iter().filter(|(name, _)| !matches!(name.as_str(), "_token" | "lang")) {
        let value = match value {
            Value::String(text) => text.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        values.push((name.clone(), value));
    }
    s.set_options(v.locale, &values)?;
    Ok(Done::new("options.option-saved"))
}
