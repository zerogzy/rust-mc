# AGENTS.md

给 Codex 等读 `AGENTS.md` 的代理。本仓库的规则只有一份，在 `CLAUDE.md`，这里不重复，只说怎么套用。

## 开工前

1. 先完整读 `CLAUDE.md` 和 `docs/lessons-summary.md`。Claude Code 会自动加载这两份，Codex 不会，所以要自己读。里面的规则对你一样适用；两份和本文件冲突时，以 `CLAUDE.md` 为准。
2. `CLAUDE.md` 说「以下时候必须先读 `docs/review-and-testing.md`」的，照样先读。
3. 写到相关代码，或只看要点拿不准时，去 `docs/lessons.md` 读那条完整记录。

## 规则里的说法换成 Codex 的

- 「用 Edit 或 Write 改文件」：用 `apply_patch`。同样不写 python、node、sed、perl 一次性脚本去改代码、测试和文档，解合并冲突也一样。
- 「`/openspec-propose` 等 skill」：在 `.agents/skills/`，和 `.claude/skills/` 是同一套。
- 「审查子代理只读」：审查交给只读的子代理或另开的只读会话，审查者不改文件；返工轮数的规定不变。
- 「主代理」：指你自己这个会话。
- 「自动加载的要点」：就是上面第 1 条要你读的 `docs/lessons-summary.md`，追加踩坑记录时照样同一个提交里加一行要点。
