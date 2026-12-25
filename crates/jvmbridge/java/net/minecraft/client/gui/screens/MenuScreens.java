package net.minecraft.client.gui.screens;

import java.util.HashMap;
import java.util.Map;
import net.minecraft.client.gui.screens.inventory.MenuAccess;
import net.minecraft.network.chat.Component;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.MenuType;
import net.rmc.Extra;

/** 箱子那几种的界面是引擎的，不在表里。 */
public class MenuScreens {
    private static final Map<MenuType<?>, ScreenConstructor<?, ?>> SCREENS = new HashMap<>();

    /** RegisterMenuScreensEvent 往里登记。 */
    @Extra
    public static Map<MenuType<?>, ScreenConstructor<?, ?>> rmcScreens() {
        return SCREENS;
    }

    /** 建菜单的界面；没登记过界面是 null。 */
    @Extra
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static Screen rmcCreate(AbstractContainerMenu menu, Inventory inventory, Component title) {
        ScreenConstructor constructor = SCREENS.get(menu.getType());
        return constructor == null ? null : (Screen) constructor.create(menu, inventory, title);
    }

    /** NeoForge 放开成 public 的。 */
    @Extra
    @FunctionalInterface
    public interface ScreenConstructor<T extends AbstractContainerMenu, U extends Screen & MenuAccess<T>> {
        U create(T menu, Inventory inventory, Component title);
    }
}
