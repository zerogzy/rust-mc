# mod-bundled-resources Specification

## Purpose

模组把贴图、文字这些资源编进自己的程序里，装模组时和 jar 里的资源一样能读到，不用另外往 run/mods 放文件；同一个模组既有自带的又有 jar 时，以自带的为准。

## Requirements

### Requirement: 模组自带资源

模组 SHALL 能自带资源文件，名字和模组 jar 里的条目一样。装了这个模组时，这些文件 SHALL 和从 jar 里读的一样按命名空间读到；没装时 MUST NOT 读到。

#### Scenario: 读自带的文件

- **WHEN** 表里加进一个自带 `assets/<id>/textures/a.png` 和 `data/<id>/tags/item/b.json` 的模组，按命名空间读第一个、列出全部物品标签文件
- **THEN** 读到的字节和自带的一样，标签文件里有 `b`

#### Scenario: 同一个模组也有 jar

- **WHEN** `run/mods/` 里有 id 相同的 jar
- **THEN** 读到的是自带的，写一条含 jar 文件名的警告
