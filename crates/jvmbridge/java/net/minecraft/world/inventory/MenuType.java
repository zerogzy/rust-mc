package net.minecraft.world.inventory;

import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.flag.FeatureFlags;
import net.rmc.Extra;

/** 原版的只有箱子那六种，别的界面在引擎里。构造函数和 MenuSupplier 是 NeoForge 放开的。 */
public class MenuType<T extends AbstractContainerMenu> {
    public static final MenuType<ChestMenu> GENERIC_9x1 = vanilla("generic_9x1", ChestMenu::oneRow);
    public static final MenuType<ChestMenu> GENERIC_9x2 = vanilla("generic_9x2", ChestMenu::twoRows);
    public static final MenuType<ChestMenu> GENERIC_9x3 = vanilla("generic_9x3", ChestMenu::threeRows);
    public static final MenuType<ChestMenu> GENERIC_9x4 = vanilla("generic_9x4", ChestMenu::fourRows);
    public static final MenuType<ChestMenu> GENERIC_9x5 = vanilla("generic_9x5", ChestMenu::fiveRows);
    public static final MenuType<ChestMenu> GENERIC_9x6 = vanilla("generic_9x6", ChestMenu::sixRows);

    private final FeatureFlagSet requiredFeatures;
    private final MenuSupplier<T> constructor;
    private Identifier id;

    @Extra
    public MenuType(MenuSupplier<T> constructor, FeatureFlagSet requiredFeatures) {
        this.constructor = constructor;
        this.requiredFeatures = requiredFeatures;
    }

    private static <T extends AbstractContainerMenu> MenuType<T> vanilla(String name, MenuSupplier<T> constructor) {
        MenuType<T> type = new MenuType<>(constructor, FeatureFlags.VANILLA_SET);
        type.id = Identifier.withDefaultNamespace(name);
        return type;
    }

    /** 注册的时候给名字。 */
    @Extra
    public void rmcName(Identifier id) {
        this.id = id;
    }

    @Extra
    public Identifier rmcId() {
        return this.id;
    }

    public T create(int containerId, Inventory inventory) {
        return this.constructor.create(containerId, inventory);
    }

    public FeatureFlagSet requiredFeatures() {
        return this.requiredFeatures;
    }

    @Override
    public String toString() {
        return this.id == null ? "没注册的菜单类型" : this.id.toString();
    }

    @Extra
    @FunctionalInterface
    public interface MenuSupplier<T extends AbstractContainerMenu> {
        T create(int containerId, Inventory inventory);
    }
}
