//! 控制台和日志显示的中文。官方的语言文件由程序读好传进来（`WorldSetup::words`），本机没有时，管理命令的反馈
//! 在这里有一份自己写的。

use game::command::fill;
use sim::hooks::command::Text;
use std::collections::HashMap;

/// 语言键和怎么说，`{}` 依次是参数。
const WORDS: &[(&str, &str)] = &[
    ("argument.entity.invalid", "名字或 UUID 不对"),
    ("argument.entity.notfound.player", "没有找到玩家"),
    ("argument.entity.options.unknown", "不认识的条件 {}"),
    ("argument.entity.options.unterminated", "条件没有写完，缺右边的方括号"),
    ("argument.entity.selector.missing", "@ 后面缺选择器的类型"),
    ("argument.entity.selector.unknown", "不认识的选择器 {}"),
    ("argument.integer.big", "最多 {}，写的是 {}"),
    ("argument.integer.low", "最少 {}，写的是 {}"),
    ("argument.message.too_long", "话太长：{} 个字，最多 {} 个"),
    ("argument.player.entities", "这里只能选玩家，选择器会选到别的"),
    ("argument.player.unknown", "没有这个玩家"),
    ("chat.type.admin", "[{}: {}]"),
    ("chat.type.advancement.challenge", "{} 完成了挑战 {}"),
    ("chat.type.advancement.goal", "{} 达成了目标 {}"),
    ("chat.type.advancement.task", "{} 取得了进度 {}"),
    ("chat.type.announcement", "[{}] {}"),
    ("chat.type.emote", "* {} {}"),
    ("chat.type.team.sent", "-> {} <{}> {}"),
    ("chat.type.team.text", "{} <{}> {}"),
    ("chat.type.text", "<{}> {}"),
    ("command.context.here", "<--[这里]"),
    ("command.exception", "{}"),
    ("command.expected.separator", "两个参数之间要有空格"),
    ("command.unknown.argument", "参数不对"),
    ("command.unknown.command", "不认识的命令，或者没有写完"),
    ("commands.ban.failed", "什么都没变，这个玩家已经被封禁了"),
    ("commands.ban.success", "封禁了 {}：{}"),
    ("commands.banip.failed", "什么都没变，这个 IP 已经被封禁了"),
    ("commands.banip.info", "这次封禁影响 {} 个玩家：{}"),
    ("commands.banip.invalid", "不是 IP 地址，也没有这个在线玩家"),
    ("commands.banip.success", "封禁了 IP {}：{}"),
    ("commands.banlist.entry", "{} 被 {} 封禁：{}"),
    ("commands.banlist.list", "共有 {} 条封禁："),
    ("commands.banlist.none", "没有封禁"),
    ("commands.deop.failed", "什么都没变，这个玩家不是管理员"),
    ("commands.deop.success", "{} 不再是管理员"),
    ("commands.help.failed", "不认识的命令，或者权限不够"),
    ("commands.kick.success", "踢出了 {}：{}"),
    ("commands.list.nameAndId", "{} ({})"),
    ("commands.list.players", "在线 {} 人，最多 {} 人：{}"),
    ("commands.op.failed", "什么都没变，这个玩家已经是管理员了"),
    ("commands.op.success", "{} 成了管理员"),
    ("commands.pardon.failed", "什么都没变，这个玩家没有被封禁"),
    ("commands.pardon.success", "解封了 {}"),
    ("commands.pardonip.failed", "什么都没变，这个 IP 没有被封禁"),
    ("commands.pardonip.invalid", "不是 IP 地址"),
    ("commands.pardonip.success", "解封了 IP {}"),
    ("commands.save.alreadyOff", "自动存盘已经是关的"),
    ("commands.save.alreadyOn", "自动存盘已经是开的"),
    ("commands.save.disabled", "关了自动存盘"),
    ("commands.save.enabled", "开了自动存盘"),
    ("commands.save.failed", "存不了（磁盘空间够吗？）"),
    ("commands.save.saving", "正在存盘"),
    ("commands.save.success", "存好了"),
    ("commands.setidletimeout.success", "玩家空闲 {} 分钟就踢出"),
    ("commands.setidletimeout.success.disabled", "不再踢出空闲的玩家"),
    ("commands.stop.stopping", "正在停止服务器"),
    ("commands.transfer.success.multiple", "把 {} 个玩家转到 {}:{}"),
    ("commands.transfer.success.single", "把 {} 转到 {}:{}"),
    ("commands.whitelist.add.failed", "这个玩家已经在白名单里了"),
    ("commands.whitelist.add.success", "把 {} 加进了白名单"),
    ("commands.whitelist.alreadyOff", "白名单已经是关的"),
    ("commands.whitelist.alreadyOn", "白名单已经是开的"),
    ("commands.whitelist.disabled", "关了白名单"),
    ("commands.whitelist.enabled", "开了白名单"),
    ("commands.whitelist.list", "白名单里有 {} 人：{}"),
    ("commands.whitelist.none", "白名单是空的"),
    ("commands.whitelist.reloaded", "重新读了白名单"),
    ("commands.whitelist.remove.failed", "这个玩家不在白名单里"),
    ("commands.whitelist.remove.success", "把 {} 从白名单里去掉了"),
    ("multiplayer.disconnect.banned.reason.default", "被管理员封禁"),
    ("multiplayer.disconnect.kicked", "被管理员踢出"),
    ("parsing.int.expected", "这里要一个整数"),
    ("parsing.int.invalid", "不是整数：{}"),
    ("permissions.requires.player", "这条命令要由玩家执行"),
];

/// 语言键和怎么说，参数写成 `%s`。
pub type Words = HashMap<String, String>;

/// 官方语言文件里的，加上这里自己写的（两边都有时用这里的）。
pub fn with_ours(mut official: Words) -> Words {
    official.extend(WORDS.iter().map(|(key, text)| (key.to_string(), text.replace("{}", "%s"))));
    official
}

pub fn show(words: &Words, text: &Text) -> String {
    let has = |key: &str, args: &[String]| words.get(key).map_or_else(|| key.to_owned(), |s| fill(s.clone(), args));
    text.clone().named(&has).render(&|key, args| translate(words, key, args))
}

/// 表里没有的写成 `键[参数, 参数]`，和日志里别的文字一样。
fn translate(words: &Words, key: &str, args: &[String]) -> String {
    match words.get(key) {
        Some(text) => fill(text.clone(), args),
        None if args.is_empty() => key.to_owned(),
        None => format!("{key}[{}]", args.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_arguments_in_order() {
        let reason = Text::translatable("multiplayer.disconnect.banned.reason.default", &[]);
        let ban = Text::with("commands.ban.success", vec![Text::literal("{}"), reason]);
        let words = with_ours(Words::new());
        assert_eq!(show(&words, &ban), "封禁了 {}：被管理员封禁");
        assert_eq!(translate(&words, "no.such.key",&["1".into(), "2".into()]), "no.such.key[1, 2]");
    }
}
