# 待办

- 2027-01-02 规划裁定 A：另开任务统一同一世界内无空间限制的 @e 顺序。现有 entity::all 按种类拼接，跨种类的 arbitrary limit 或等距时可能选错。26.3 net/minecraft/world/level/entity/EntityLookup.java 用 Int2ObjectLinkedOpenHashMap 的 byId.values() 按加入顺序遍历。需在实体加入、离开、重载时维护每个世界的顺序，覆盖不同种类交替加入的场景。本次只处理跨世界路由。
