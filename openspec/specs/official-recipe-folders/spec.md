# official-recipe-folders Specification

## Purpose

模组能让引擎把官方 jar 里 `data/minecraft/recipe/` 下的整个子目录都读进来，不限于和物品同名的那一条。

## Requirements

### Requirement: 官方 jar 里一个目录的配方

模组 SHALL 能指定官方 jar 的 `data/minecraft/recipe/` 下的一个目录，里面的 json 全部当配方加载，按 `type` 交给登记的序列化器，和模组 jar 里的配方一样；没有指定的目录不加载。

#### Scenario: 整个目录都读到

- **WHEN** 装着 `vanilla_extra`，数 `minecraft:brewing` 类型的配方
- **THEN** 和官方 jar 里 `data/minecraft/recipe/brewing/` 的 json 一样多（279 条），配方 id 是 `minecraft:brewing/<文件名>`

#### Scenario: 没有官方 jar

- **WHEN** 找不到官方 jar 时启动
- **THEN** 能启动，写一条警告，这种类型的配方是空的
