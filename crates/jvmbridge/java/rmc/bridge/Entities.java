package rmc.bridge;

import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.atomic.AtomicInteger;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.phys.AABB;
import net.rmc.Todo;

/** 模组自己的实体，只在 Java 这边有（compat-bridge-3 design.md D7）：没有外形的那种，用来让人坐。 */
public final class Entities {
    private Entities() {}

    /** 服务端的；客户端的回调也会来找。 */
    private static final List<Entity> ALL = new CopyOnWriteArrayList<>();
    /** 引擎的生物从 0 往上编，这里从大数起，不会撞。 */
    private static final AtomicInteger NEXT = new AtomicInteger(0x40000000);

    public static int newId() {
        return NEXT.getAndIncrement();
    }

    /** Level.addFreshEntity。 */
    public static boolean add(Entity e) {
        if (e instanceof ItemEntity item) {
            Block.popResource(ServerLevel.INSTANCE, BlockPos.containing(e.getX(), e.getY(), e.getZ()), item.getItem());
            return true;
        }
        if (e instanceof LivingEntity) {
            Todo.once("往世界里放模组自己的生物（addFreshEntity " + e.getClass().getName() + "）");
            return false;
        }
        if (e.isRemoved() || ALL.contains(e)) {
            return false;
        }
        Native.entityAdded();
        return ALL.add(e);
    }

    public static <T extends Entity> List<T> find(Class<T> type, AABB box) {
        if (type.isAssignableFrom(Player.class) || LivingEntity.class.isAssignableFrom(type)) {
            Todo.once("按范围找玩家和引擎的生物（getEntitiesOfClass）");
        }
        return ALL.stream().filter(e -> type.isInstance(e) && !e.isRemoved() && e.getBoundingBox().intersects(box)).map(type::cast).toList();
    }

    /**
     * 每刻每个玩家一次。
     *
     * @param riding 现在这个玩家坐着的实体，没坐是 -1
     * @param world 这一刻里的头一个玩家：全部实体各走一刻
     * @return 第 0 位：坐着的还在；第 1 位：表里还有实体
     */
    static int tick(int riding, boolean world) {
        Player player = Player.rmcCurrent();
        Entity vehicle = player.getVehicle();
        if (vehicle != null && vehicle.getId() != riding) {
            player.stopRiding();
        }
        for (Entity e : world ? List.copyOf(ALL) : List.<Entity>of()) {
            if (e.isRemoved()) {
                continue;
            }
            try {
                e.tick();
            } catch (Throwable t) {
                Native.log(2, "模组的实体 " + e.getType().builtInRegistryHolder().key().identifier() + " 的 tick 出错，去掉它：" + Errors.text(t));
                e.remove(Entity.RemovalReason.DISCARDED);
            }
        }
        ALL.removeIf(Entity::isRemoved);
        vehicle = player.getVehicle();
        return (vehicle != null && vehicle.getId() == riding ? 1 : 0) | (ALL.isEmpty() ? 0 : 2);
    }

    /** 换世界；坐着的先都下来了。 */
    static void clear() {
        ALL.clear();
    }
}
