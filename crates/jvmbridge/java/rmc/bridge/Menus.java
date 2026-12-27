package rmc.bridge;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.OptionalInt;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.MenuScreens;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ChestMenu;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.phys.Vec3;
import net.rmc.Todo;

/** 现在这个玩家开着的菜单和它的界面（compat-bridge-3 design.md D5、D6）；别人的在 {@link #OTHERS}。 */
public final class Menus {
    private Menus() {}

    private static final int PER_SLOT = 6;

    private static AbstractContainerMenu menu;
    private static Component title;
    private static BlockPos pos;
    /** 引擎的第几格是菜单的第几格。 */
    private static int[] shown = {};
    private static Screen screen;
    private static int counter;
    private static boolean moving;

    /** 正在 Shift 点击，没有世界的上下文。 */
    static boolean moving() {
        return moving;
    }

    /** Player.openMenu。 */
    public static OptionalInt open(Player player, MenuProvider provider) {
        if (!Callbacks.using()) {
            Todo.once("右键以外打开菜单（Player.openMenu）");
            return OptionalInt.empty();
        }
        // 开着界面时点不到方块；到这里还有没关的，是上一个引擎没能打开
        if (menu != null) {
            remove(player);
        }
        counter = counter % 100 + 1;
        AbstractContainerMenu m = provider.createMenu(counter, player.getInventory(), player);
        if (m == null) {
            return OptionalInt.empty();
        }
        BlockEntity at = target(provider, m);
        String why = null;
        boolean ok = false;
        if (at == null) {
            why = "不是对着方块实体的";
        } else {
            menu = m;
            title = provider.getDisplayName();
            pos = at.getBlockPos();
            player.containerMenu = m;
            // 引擎要按打开以后的样子排格子
            BlockEntities.beforeChange();
            if (m instanceof ChestMenu chest) {
                if (chest.getContainer() == at && at.rmcSize() == chest.getRowCount() * 9) {
                    ok = Native.openContainer(pos.getX(), pos.getY(), pos.getZ());
                } else {
                    why = "箱子界面的格子不是整个方块实体的";
                }
            } else if (m.getType().rmcId() == null) {
                why = "菜单类型没有注册";
            } else if (!MenuScreens.rmcScreens().containsKey(m.getType())) {
                why = "菜单类型 " + m.getType() + " 没有登记界面";
            } else {
                ok = Native.openMenu(pos.getX(), pos.getY(), pos.getZ(), m.getType().rmcId().toString());
            }
        }
        if (ok) {
            return OptionalInt.of(counter);
        }
        if (why != null) {
            Native.log(1, "兼容桥：菜单 " + m.getClass().getName() + " 打不开：" + why);
        }
        if (menu == m) {
            remove(player);
        } else {
            m.removed(player);
        }
        return OptionalInt.empty();
    }

    /**
     * 不经过方块，直接打开一种登记过界面的菜单（用客户端那个构造函数）。模组自己走不到这里，给测试视图用：
     * 有的 jar 登记了菜单，但没有方块打开它。没有这种菜单时返回 false。
     */
    static boolean show(String id) {
        Player player = Player.rmcCurrent();
        for (MenuType<?> type : MenuScreens.rmcScreens().keySet()) {
            if (type.rmcId() != null && type.rmcId().toString().equals(id)) {
                if (menu != null) {
                    remove(player);
                }
                counter = counter % 100 + 1;
                menu = type.create(counter, player.getInventory());
                title = Component.empty();
                pos = null;
                player.containerMenu = menu;
                return true;
            }
        }
        return false;
    }

    /** 菜单是对着哪个方块实体的。 */
    private static BlockEntity target(MenuProvider provider, AbstractContainerMenu m) {
        if (provider instanceof BlockEntity be) {
            return be;
        }
        if (m instanceof ChestMenu chest) {
            return chest.getContainer() instanceof BlockEntity be ? be : null;
        }
        for (Slot s : m.slots) {
            if (s.container instanceof BlockEntity be) {
                return be;
            }
        }
        return null;
    }

    private static void remove(Player player) {
        AbstractContainerMenu m = menu;
        menu = null;
        title = null;
        shown = new int[0];
        if (screen != null) {
            Screen s = screen;
            screen = null;
            s.removed();
        }
        try {
            m.removed(player);
        } finally {
            player.containerMenu = player.inventoryMenu;
        }
    }

    // ---- 引擎调的 ----

    /** 这一格的界面关上了。 */
    static void closed(BlockPos at) {
        if (menu != null && at.equals(pos)) {
            remove(Player.rmcCurrent());
        }
    }

    /** 换世界：来不及好好关，直接丢掉。 */
    static void clear() {
        menu = null;
        screen = null;
        shown = new int[0];
        Player player = Player.rmcCurrent();
        player.containerMenu = player.inventoryMenu;
    }

    /** 不是现在这个人的，按玩家的编号；没开着的不在里面。 */
    private record Open(AbstractContainerMenu menu, Component title, BlockPos pos, int[] shown, Screen screen) {}

    private static final Map<Integer, Open> OTHERS = new HashMap<>();

    /** 换人：上面几个字段换成他的。 */
    static void turn(int from, int to) {
        if (menu != null) {
            OTHERS.put(from, new Open(menu, title, pos, shown, screen));
        }
        Open his = OTHERS.remove(to);
        if (his == null) {
            his = new Open(null, null, null, new int[0], null);
        }
        menu = his.menu;
        title = his.title;
        pos = his.pos;
        shown = his.shown;
        screen = his.screen;
    }

    /** 走了，来不及好好关的直接丢掉。 */
    static void left(int who, boolean current) {
        if (current) {
            clear();
        } else {
            OTHERS.remove(who);
        }
    }

    /** 每格 [0 方块实体的 / 1 玩家的, 第几格, x, y]。没有菜单时是 null。 */
    static int[] slots() {
        if (menu == null) {
            return null;
        }
        List<int[]> out = new ArrayList<>();
        List<Integer> index = new ArrayList<>();
        int lost = 0;
        for (Slot s : menu.slots) {
            boolean mine = s.container instanceof BlockEntity be && be.getBlockPos().equals(pos);
            boolean player = s.container instanceof Inventory && s.getContainerSlot() < Inventory.INVENTORY_SIZE;
            if (!mine && !player) {
                lost++;
                continue;
            }
            out.add(new int[] {mine ? 0 : 1, s.getContainerSlot(), s.x, s.y});
            index.add(s.index);
        }
        if (lost > 0) {
            Native.log(1, "兼容桥：菜单 " + menu.getClass().getName() + " 有 " + lost + " 个格子不是方块实体的、也不是玩家物品栏的，不显示");
        }
        shown = index.stream().mapToInt(Integer::intValue).toArray();
        return out.stream().flatMapToInt(java.util.Arrays::stream).toArray();
    }

    private static Slot slot(int index) {
        return menu.slots.get(shown[index]);
    }

    /** 放得进时是这一格最多放几个，放不进是 0。 */
    static int accepts(int index, int item, int count, int damage, int tag, int title, int comps) {
        if (menu == null) {
            return 0;
        }
        ItemStack stack = ItemStack.rmcOf(new int[] {item, count, damage, tag, title, comps}, 0);
        Slot s = slot(index);
        return s.mayPlace(stack) ? s.getMaxStackSize(stack) : 0;
    }

    /** Shift 点第 index 格。items 是全部格子现在的东西，每格六个数；返回搬完以后的。 */
    static int[] quickMove(int index, int[] items) {
        if (menu == null) {
            return items;
        }
        Player player = Player.rmcCurrent();
        Inventory inventory = player.getInventory();
        moving = true;
        try {
            for (int i = 0; i < shown.length; i++) {
                put(slot(i), ItemStack.rmcOf(items, i * PER_SLOT), inventory);
            }
            inventory.rmcLoaded(true);
            int real = shown[index];
            Slot s = menu.slots.get(real);
            if (s.mayPickup(player)) {
                // AbstractContainerMenu.doClick 的 QUICK_MOVE
                ItemStack clicked = menu.quickMoveStack(player, real);
                while (!clicked.isEmpty() && s.getItem().getItem() == clicked.getItem()) {
                    clicked = menu.quickMoveStack(player, real);
                }
            }
            int[] out = new int[items.length];
            for (int i = 0; i < shown.length; i++) {
                System.arraycopy(slot(i).getItem().rmcNumbers(), 0, out, i * PER_SLOT, PER_SLOT);
            }
            return out;
        } finally {
            inventory.rmcLoaded(false);
            moving = false;
            // 搬完的结果由引擎写；抛了异常的这一下不算。都以引擎那边为准，下次整个重抄
            BlockEntities.reread(pos);
        }
    }

    /** 不经过 setItem：抄进来不算改动。 */
    private static void put(Slot s, ItemStack stack, Inventory inventory) {
        if (s.container == inventory) {
            inventory.rmcSet(s.getContainerSlot(), stack);
        } else {
            ((BlockEntity) s.container).rmcSetItem(s.getContainerSlot(), stack);
        }
    }

    static boolean stillValid(double x, double y, double z) {
        if (menu == null) {
            return false;
        }
        Player player = Player.rmcCurrent();
        player.rmcEye(new Vec3(x, y, z));
        try {
            // 碰一下：上次 Shift 点击记下的改动这次写回
            if (pos != null) {
                BlockEntities.get(pos);
            }
            if (menu.stillValid(player)) {
                return true;
            }
            // 当场关（ServerPlayer.tick 里的 closeContainer）：方块已经没了的话，引擎不会再说"关上了"
            remove(player);
            return false;
        } finally {
            player.rmcEye(null);
        }
    }

    // ---- 界面 ----

    /** 造界面，返回 [宽, 高]；这种菜单没有登记过界面时是 null。 */
    static int[] screenOpen() {
        if (menu == null) {
            return null;
        }
        screen = MenuScreens.rmcCreate(menu, Player.rmcCurrent().getInventory(), title);
        if (screen instanceof AbstractContainerScreen<?> s) {
            return s.rmcSize();
        }
        screen = null;
        return null;
    }

    static void screenPaint(int width, int height, int mouseX, int mouseY, float partial) {
        if (screen == null) {
            return;
        }
        screen.rmcResize(width, height);
        GuiGraphicsExtractor g = new GuiGraphicsExtractor(width, height);
        screen.extractBackground(g, mouseX, mouseY, partial);
        screen.extractRenderState(g, mouseX, mouseY, partial);
    }
}
