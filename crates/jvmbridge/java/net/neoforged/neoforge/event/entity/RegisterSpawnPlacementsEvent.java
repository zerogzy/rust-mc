package net.neoforged.neoforge.event.entity;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.SpawnPlacementType;
import net.minecraft.world.entity.SpawnPlacements;
import net.minecraft.world.level.levelgen.Heightmap;
import net.neoforged.bus.api.Event;
import net.neoforged.fml.event.IModBusEvent;
import net.rmc.Extra;

/**
 * 照 NeoForge 26.3 的同名类。登记的每一条先记下来，注册时由 rmc.bridge.Mobs 交给引擎（compat-bridge-4 design.md D7）；
 * 同一个类型登记多次的合并（AND、OR、REPLACE）这一步不做，只用第一条，后面的写警告。
 */
public class RegisterSpawnPlacementsEvent extends Event implements IModBusEvent {
    /** 一条登记。 */
    @Extra
    public record Entry(EntityType<?> type, SpawnPlacementType placement, Heightmap.Types heightmap, SpawnPlacements.SpawnPredicate<?> predicate,
            Operation operation) {}

    private final List<Entry> entries = new ArrayList<>();

    @Extra
    public RegisterSpawnPlacementsEvent() {}

    public <T extends Entity> void register(EntityType<T> entityType, SpawnPlacements.SpawnPredicate<T> predicate) {
        this.register(entityType, null, null, predicate, Operation.OR);
    }

    public <T extends Entity> void register(EntityType<T> entityType, SpawnPlacements.SpawnPredicate<T> predicate, Operation operation) {
        this.register(entityType, null, null, predicate, operation);
    }

    public <T extends Entity> void register(EntityType<T> entityType, SpawnPlacementType placementType, Heightmap.Types heightmap,
            SpawnPlacements.SpawnPredicate<T> predicate, Operation operation) {
        this.entries.add(new Entry(entityType, placementType, heightmap, predicate, operation));
    }

    @Extra
    public List<Entry> rmcEntries() {
        return this.entries;
    }

    public enum Operation {
        AND,
        OR,
        REPLACE
    }
}
