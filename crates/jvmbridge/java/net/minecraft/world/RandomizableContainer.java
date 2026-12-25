package net.minecraft.world;

import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;
import net.minecraft.world.level.storage.loot.LootTable;
import net.rmc.Todo;

public interface RandomizableContainer extends Container {
    String LOOT_TABLE_TAG = "LootTable";
    String LOOT_TABLE_SEED_TAG = "LootTableSeed";

    ResourceKey<LootTable> getLootTable();

    void setLootTable(ResourceKey<LootTable> lootTable);

    default void setLootTable(ResourceKey<LootTable> lootTable, long seed) {
        this.setLootTable(lootTable);
        this.setLootTableSeed(seed);
    }

    long getLootTableSeed();

    void setLootTableSeed(long lootTableSeed);

    BlockPos getBlockPos();

    Level getLevel();

    default boolean tryLoadLootTable(ValueInput base) {
        ResourceKey<LootTable> table = base.getString(LOOT_TABLE_TAG).map(id -> ResourceKey.create(Registries.LOOT_TABLE, Identifier.parse(id))).orElse(null);
        this.setLootTable(table);
        this.setLootTableSeed(base.getLongOr(LOOT_TABLE_SEED_TAG, 0L));
        return table != null;
    }

    default boolean trySaveLootTable(ValueOutput base) {
        ResourceKey<LootTable> table = this.getLootTable();
        if (table == null) {
            return false;
        }
        base.putString(LOOT_TABLE_TAG, table.identifier().toString());
        if (this.getLootTableSeed() != 0L) {
            base.putLong(LOOT_TABLE_SEED_TAG, this.getLootTableSeed());
        }
        return true;
    }

    /** 引擎还不能按战利品表填格子：留着战利品表，不填。 */
    default void unpackLootTable(Player player) {
        if (this.getLootTable() != null) {
            Todo.once("按战利品表填满模组的容器（unpackLootTable）");
        }
    }
}
