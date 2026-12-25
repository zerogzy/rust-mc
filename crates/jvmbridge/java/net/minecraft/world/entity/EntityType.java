package net.minecraft.world.entity;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.Level;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;
import net.rmc.MobShell;
import rmc.bridge.Native;

/** 原版的只当名字用，能生成；模组的带着构造函数和大小。 */
public class EntityType<T extends Entity> {
    private static final Map<Identifier, EntityType<?>> BY_ID = new ConcurrentHashMap<>();

    private final Holder.Reference<EntityType<?>> holder;
    /** 模组的才有。 */
    private final EntityFactory<T> factory;
    private final float width;
    private final float height;

    @Extra
    public EntityType(Identifier id) {
        this(id, null, 0.6F, 1.8F);
    }

    private EntityType(Identifier id, EntityFactory<T> factory, float width, float height) {
        this.holder = new Holder.Reference<>(ResourceKey.create(Registries.ENTITY_TYPE, id), this);
        this.factory = factory;
        this.width = width;
        this.height = height;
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

    /** 模组的建一个还没进世界的；引擎的生物没有 Java 的构造函数，是 null。 */
    public T create(Level level, EntitySpawnReason reason) {
        return this.factory == null ? null : this.factory.create(this, level);
    }

    /** 交给引擎生成（一律算召唤）。返回的只是个壳，对它的改动不起作用。 */
    @SuppressWarnings("unchecked")
    public T spawn(ServerLevel level, BlockPos spawnPos, EntitySpawnReason spawnReason) {
        Vec3 at = Vec3.atBottomCenterOf(spawnPos);
        if (this.factory != null) {
            T entity = this.create(level, spawnReason);
            entity.setPos(at.x, at.y, at.z);
            return level.addFreshEntity(entity) ? entity : null;
        }
        Native.spawnMob(this.holder.key().identifier().toString(), spawnPos.getX(), spawnPos.getY(), spawnPos.getZ());
        return (T) new MobShell(this, Entity.NO_TARGET, at, 1.0F);
    }

    public float getWidth() {
        return this.width;
    }

    public float getHeight() {
        return this.height;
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

    @FunctionalInterface
    public interface EntityFactory<T extends Entity> {
        T create(EntityType<T> entityType, Level level);
    }

    /** 只记大小；别的设置（免火、追踪距离……）引擎用不上，用到的模组再加。 */
    public static class Builder<T extends Entity> {
        private final EntityFactory<T> factory;
        private float width = 0.6F;
        private float height = 1.8F;

        private Builder(EntityFactory<T> factory) {
            this.factory = factory;
        }

        public static <T extends Entity> Builder<T> of(EntityFactory<T> factory, MobCategory category) {
            return new Builder<>(factory);
        }

        public Builder<T> sized(float width, float height) {
            this.width = width;
            this.height = height;
            return this;
        }

        public EntityType<T> build(ResourceKey<EntityType<?>> name) {
            return new EntityType<>(name.identifier(), this.factory, this.width, this.height);
        }
    }
}
