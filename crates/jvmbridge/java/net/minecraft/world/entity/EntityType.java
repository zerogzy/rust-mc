package net.minecraft.world.entity;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;
import net.rmc.MobShell;
import rmc.bridge.Native;

/** 只当名字用；能生成。 */
public class EntityType<T extends Entity> {
    private static final Map<Identifier, EntityType<?>> BY_ID = new ConcurrentHashMap<>();

    private final Holder.Reference<EntityType<?>> holder;

    @Extra
    public EntityType(Identifier id) {
        this.holder = new Holder.Reference<>(ResourceKey.create(Registries.ENTITY_TYPE, id), this);
        BY_ID.put(id, this);
    }

    /** 按完整 id 找，没有列出来的现建一个。 */
    @Extra
    public static EntityType<?> rmcOf(String id) {
        // 先让列出来的那些建好，不然会建出两个
        Object listed = EntityTypes.PLAYER;
        Identifier key = Identifier.parse(id);
        EntityType<?> t = BY_ID.get(key);
        return t != null ? t : new EntityType<>(key);
    }

    /** 交给引擎生成（一律算召唤）。返回的只是个壳，对它的改动不起作用。 */
    @SuppressWarnings("unchecked")
    public T spawn(ServerLevel level, BlockPos spawnPos, EntitySpawnReason spawnReason) {
        Native.spawnMob(this.holder.key().identifier().toString(), spawnPos.getX(), spawnPos.getY(), spawnPos.getZ());
        return (T) new MobShell(this, Entity.NO_TARGET, Vec3.atBottomCenterOf(spawnPos), 1.0F);
    }

    public Holder.Reference<EntityType<?>> builtInRegistryHolder() {
        return this.holder;
    }

    public String getDescriptionId() {
        Identifier id = this.holder.key().identifier();
        return "entity." + id.getNamespace() + "." + id.getPath();
    }

    @Override
    public String toString() {
        return this.getDescriptionId();
    }
}
