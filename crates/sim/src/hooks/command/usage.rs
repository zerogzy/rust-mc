//! 指令的用法文字，照抄 brigadier 1.3.10 `CommandDispatcher.getSmartUsage`（openspec 变更 commands-chat，design.md D2）。
//! 模组的指令树和原版命令的指令树都用它。

/// 指令树的一个节点。
pub(crate) trait Usage: Sized {
    fn name(&self) -> &str;
    fn is_literal(&self) -> bool;
    fn children(&self) -> &[Self];
    /// 能在这里停下执行。
    fn runs(&self) -> bool;
    /// 重定向写成什么。
    fn redirect(&self) -> Option<String> {
        None
    }
}

/// `CommandNode.getUsageText`
fn text(n: &impl Usage) -> String {
    if n.is_literal() { n.name().to_string() } else { format!("<{}>", n.name()) }
}

/// 一个节点的各个子节点的用法，各一行。`shown` 说一个节点有没有权限用。
pub(crate) fn below<N: Usage>(n: &N, shown: &dyn Fn(&N) -> bool) -> Vec<String> {
    n.children().iter().filter_map(|c| smart(c, shown, n.runs(), false)).collect()
}

pub(crate) fn smart<N: Usage>(n: &N, shown: &dyn Fn(&N) -> bool, optional: bool, deep: bool) -> Option<String> {
    if !shown(n) {
        return None;
    }
    let me = if optional { format!("[{}]", text(n)) } else { text(n) };
    if deep {
        return Some(me);
    }
    if let Some(to) = n.redirect() {
        return Some(format!("{me} {to}"));
    }
    let optional = n.runs();
    let (open, close) = if optional { ("[", "]") } else { ("(", ")") };
    let children: Vec<&N> = n.children().iter().filter(|c| shown(c)).collect();
    Some(match children.as_slice() {
        [] => me,
        [one] => smart(*one, shown, optional, optional).map_or(me.clone(), |u| format!("{me} {u}")),
        many => {
            // 只写到下一层；几个子节点写出来一样的算一个
            let mut seen: Vec<String> = Vec::new();
            for u in many.iter().filter_map(|c| smart(*c, shown, optional, true)) {
                if !seen.contains(&u) {
                    seen.push(u);
                }
            }
            match seen.as_slice() {
                [one] => format!("{me} {}", if optional { format!("[{one}]") } else { one.clone() }),
                _ => format!("{me} {open}{}{close}", many.iter().map(|c| text(*c)).collect::<Vec<_>>().join("|")),
            }
        }
    })
}
