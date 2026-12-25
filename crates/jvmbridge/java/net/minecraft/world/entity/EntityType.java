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
    private final MobCategory category;
    private final EntityDimensions dimensions;
    private final int clientTrackingRange;
    private final int updateInterval;
    private final boolean canSpawnFarFromPlayer;

    @Extra
    public EntityType(Identifier id) {
        this(id, new Builder<T>(null, MobCategory.MISC));
    }

    private EntityType(Identifier id, Builder<T> b) {
        this.holder = new Holder.Reference<>(ResourceKey.create(Registries.ENTITY_TYPE, id), this);
        this.factory = b.factory;
        this.width = b.dimensions.width();
        this.height = b.dimensions.height();
        this.category = b.category;
        this.dimensions = b.dimensions;
        this.clientTrackingRange = b.clientTrackingRange;
        this.updateInterval = b.updateInterval;
        this.canSpawnFarFromPlayer = b.canSpawnFarFromPlayer;
        BY_ID.put(id, this);
    }

    public EntityDimensions getDimensions() {
        return this.dimensions;
    }

    public MobCategory getCategory() {
        return this.category;
    }

    @Extra
    public MobCategory rmcCategory() {
        return this.category;
    }

    @Extra
    public int rmcTrackingRange() {
        return this.clientTrackingRange;
    }

    @Extra
    public int rmcUpdateInterval() {
        return this.updateInterval;
    }

    @Extra
    public boolean rmcFarFromPlayer() {
        return this.canSpawnFarFromPlayer;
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
        // 走桥的生物（compat-bridge-4）和引擎的生物一样交给引擎生成；只在 Java 这边有的实体才自己加
        if (this.factory != null && !rmc.bridge.Mobs.known(this)) {
            T entity = this.create(level, spawnReason);
            entity.setPos(at.x, at.y, at.z);
            return level.addFreshEntity(entity) ? entity : null;
        }
        Native.spawnMob(this.holder.key().identifier().toString(), spawnPos.getX(), spawnPos.getY(), spawnPos.getZ());
        return (T) new MobShell(this, Entity.NO_TARGET, at, 1.0F);
    }

    /** 刷怪蛋、发射器用的那个：物品上的数据、往下挪这些引擎没有，和上面一样生成。 */
    public T spawn(ServerLevel level, net.minecraft.world.item.ItemStack itemStack, LivingEntity user, BlockPos spawnPos,
            EntitySpawnReason spawnReason, boolean tryMoveDown, boolean movedUp) {
        return this.spawn(level, spawnPos, spawnReason);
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

    /** 引擎用得上的几项（大小、眼高、跟踪范围、更新间隔、离玩家远也生成）；免火这些没有。默认值照原版 26.3。 */
    public static class Builder<T extends Entity> {
        private final EntityFactory<T> factory;
        private final MobCategory category;
        private EntityDimensions dimensions = EntityDimensions.scalable(0.6F, 1.8F);
        private int clientTrackingRange = 5;
        private int updateInterval = 3;
        private boolean canSpawnFarFromPlayer;

        private Builder(EntityFactory<T> factory, MobCategory category) {
            this.factory = factory;
            this.category = category;
            this.canSpawnFarFromPlayer = category == MobCategory.CREATURE || category == MobCategory.MISC;
        }

        public static <T extends Entity> Builder<T> of(EntityFactory<T> factory, MobCategory category) {
            return new Builder<>(factory, category);
        }

        public Builder<T> sized(float width, float height) {
            this.dimensions = EntityDimensions.scalable(width, height);
            return this;
        }

        public Builder<T> eyeHeight(float eyeHeight) {
            this.dimensions = this.dimensions.withEyeHeight(eyeHeight);
            return this;
        }

        public Builder<T> clientTrackingRange(int clientChunkRange) {
            this.clientTrackingRange = clientChunkRange;
            return this;
        }

        public Builder<T> updateInterval(int updateInterval) {
            this.updateInterval = updateInterval;
            return this;
        }

        public Builder<T> canSpawnFarFromPlayer() {
            this.canSpawnFarFromPlayer = true;
            return this;
        }

        public EntityType<T> build(ResourceKey<EntityType<?>> name) {
            return new EntityType<>(name.identifier(), this);
        }
    }
}
