package rmc.bridge;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.OptionalInt;
import java.util.concurrent.ConcurrentHashMap;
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

/**
 * 现在这个玩家开着的菜单和它的界面（compat-bridge-3 design.md D5、D6）；别人的在 {@link #others}。
 *
 * 两边各有一份（openspec 变更 bridge-threading，design.md D9）。服务端的由 createMenu 造，对着方块实体；客户端的在开界面时用
 * 模组登记的客户端构造函数另造，它的容器只是个空架子，里面的东西由引擎在用到时抄进来。
 */
public final class Menus {
    private static final int PER_SLOT = 5;

    private final Side side;
    private AbstractContainerMenu menu;
    private Component title;
    private BlockPos pos;
    /** 引擎的第几格是菜单的第几格。 */
    private int[] shown = {};
    private Screen screen;
    private int counter;
    private boolean moving;

    Menus(Side side) {
        this.side = side;
    }

    /** 正在 Shift 点击，没有世界的上下文。 */
    boolean moving() {
        return this.moving;
    }

    /** 服务端给谁开着哪种菜单、标题是什么，按玩家的编号：同一个进程里的客户端造自己那份时来拿。 */
    private record Opened(MenuType<?> type, Component title) {}

    private static final Map<Integer, Opened> OPENED = new ConcurrentHashMap<>();

    /** Player.openMenu。 */
    public static OptionalInt open(Player player, MenuProvider provider) {
        return Side.now().menus.openFor(player, provider);
    }

    private OptionalInt openFor(Player player, MenuProvider provider) {
        if (!this.side.using) {
            Todo.once("右键以外打开菜单（Player.openMenu）");
            return OptionalInt.empty();
        }
        // 开着界面时点不到方块；到这里还有没关的，是上一个引擎没能打开
        if (this.menu != null) {
            this.remove(player);
        }
        this.counter = this.counter % 100 + 1;
        AbstractContainerMenu m = provider.createMenu(this.counter, player.getInventory(), player);
        if (m == null) {
            return OptionalInt.empty();
        }
        BlockEntity at = target(provider, m);
        String why = null;
        boolean ok = false;
        if (at == null) {
            why = "不是对着方块实体的";
        } else {
            this.menu = m;
            this.title = provider.getDisplayName();
            this.pos = at.getBlockPos();
            player.containerMenu = m;
            // 引擎一打开，客户端那边就可能来拿
            OPENED.put(this.side.person.id, new Opened(m.getType(), this.title));
            // 引擎要按打开以后的样子排格子
            BlockEntities.beforeChange();
            if (m instanceof ChestMenu chest) {
                if (chest.getContainer() == at && at.rmcSize() == chest.getRowCount() * 9) {
                    ok = Native.openContainer(this.pos.getX(), this.pos.getY(), this.pos.getZ());
                } else {
                    why = "箱子界面的格子不是整个方块实体的";
                }
            } else if (m.getType().rmcId() == null) {
                why = "菜单类型没有注册";
            } else if (!MenuScreens.rmcScreens().containsKey(m.getType())) {
                why = "菜单类型 " + m.getType() + " 没有登记界面";
            } else {
                ok = Native.openMenu(this.pos.getX(), this.pos.getY(), this.pos.getZ(), m.getType().rmcId().toString());
            }
        }
        if (ok) {
            return OptionalInt.of(this.counter);
        }
        if (why != null) {
            Native.log(1, "兼容桥：菜单 " + m.getClass().getName() + " 打不开：" + why);
        }
        if (this.menu == m) {
            this.remove(player);
        } else {
            m.removed(player);
        }
        return OptionalInt.empty();
    }

    /**
     * 不经过方块，直接打开一种登记过界面的菜单（用客户端那个构造函数）。模组自己走不到这里，给测试视图用：
     * 有的 jar 登记了菜单，但没有方块打开它。没有这种菜单时返回 false。
     */
    boolean show(String id) {
        MenuType<?> type = type(id);
        if (type == null) {
            return false;
        }
        this.create(type);
        return true;
    }

    /** 登记过界面的菜单类型；没有是 null。 */
    private static MenuType<?> type(String id) {
        for (MenuType<?> type : MenuScreens.rmcScreens().keySet()) {
            if (type.rmcId() != null && type.rmcId().toString().equals(id)) {
                return type;
            }
        }
        return null;
    }

    /** 用客户端那个构造函数造一个，不对着方块；上一个还在的先关掉。 */
    private void create(MenuType<?> type) {
        Player player = this.side.person.now();
        if (this.menu != null) {
            this.remove(player);
        }
        this.counter = this.counter % 100 + 1;
        this.menu = type.create(this.counter, player.getInventory());
        Opened o = this.side.client() ? OPENED.get(this.side.person.id) : null;
        // 连着别人的服务器时没有：引擎的包里只有自定义的名字
        this.title = o != null && o.type == type ? o.title : Component.empty();
        this.pos = null;
        player.containerMenu = this.menu;
    }

    /**
     * 客户端那一份换成 id 这种。引擎开一次界面要问几遍格子，有的在造好界面以后，所以同一种的接着用；
     * 开界面时（fresh）上一个界面还没收掉的才重造。
     */
    private void ensure(String id, boolean fresh) {
        if (!this.side.client()) {
            return;
        }
        MenuType<?> type = type(id);
        if (type == null) {
            if (this.menu != null) {
                this.remove(this.side.person.now());
            }
        } else if (this.menu == null || this.menu.getType() != type || fresh && this.screen != null) {
            this.create(type);
        }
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

    private void remove(Player player) {
        AbstractContainerMenu m = this.menu;
        this.menu = null;
        this.title = null;
        this.shown = new int[0];
        if (!this.side.client()) {
            OPENED.remove(this.side.person.id);
        }
        if (this.screen != null) {
            Screen s = this.screen;
            this.screen = null;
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
    void closed(BlockPos at) {
        if (this.menu != null && at.equals(this.pos)) {
            this.remove(this.side.person.now());
        }
    }

    /** 换世界：来不及好好关，直接丢掉。 */
    void clear() {
        this.menu = null;
        this.screen = null;
        this.shown = new int[0];
        if (!this.side.client()) {
            OPENED.remove(this.side.person.id);
        }
        Player player = this.side.person.now();
        player.containerMenu = player.inventoryMenu;
    }

    /** 不是现在这个人的，按玩家的编号；没开着的不在里面。 */
    private record Open(AbstractContainerMenu menu, Component title, BlockPos pos, int[] shown, Screen screen) {}

    private final Map<Integer, Open> others = new HashMap<>();

    /** 换人：上面几个字段换成他的。 */
    void turn(int from, int to) {
        if (this.menu != null) {
            this.others.put(from, new Open(this.menu, this.title, this.pos, this.shown, this.screen));
        }
        Open his = this.others.remove(to);
        if (his == null) {
            his = new Open(null, null, null, new int[0], null);
        }
        this.menu = his.menu;
        this.title = his.title;
        this.pos = his.pos;
        this.shown = his.shown;
        this.screen = his.screen;
    }

    /** 走了，来不及好好关的直接丢掉。 */
    void left(int who, boolean current) {
        if (current) {
            this.clear();
        } else {
            this.others.remove(who);
            if (!this.side.client()) {
                OPENED.remove(who);
            }
        }
    }

    /** 每格 [0 方块实体的 / 1 玩家的, 第几格, x, y]。没有菜单时是 null。id 是菜单类型，客户端按它造。 */
    int[] slots(String id) {
        this.ensure(id, false);
        if (this.menu == null) {
            return null;
        }
        List<int[]> out = new ArrayList<>();
        List<Integer> index = new ArrayList<>();
        int lost = 0;
        for (Slot s : this.menu.slots) {
            // 客户端的容器不是方块实体，不是物品栏的就算它的，格号两端本来就要对得上
            boolean mine = this.side.client()
                ? !(s.container instanceof Inventory)
                : s.container instanceof BlockEntity be && be.getBlockPos().equals(this.pos);
            boolean player = s.container instanceof Inventory && s.getContainerSlot() < Inventory.INVENTORY_SIZE;
            if (!mine && !player) {
                lost++;
                continue;
            }
            out.add(new int[] {mine ? 0 : 1, s.getContainerSlot(), s.x, s.y});
            index.add(s.index);
        }
        if (lost > 0) {
            Native.log(1, "兼容桥：菜单 " + this.menu.getClass().getName() + " 有 " + lost + " 个格子不是方块实体的、也不是玩家物品栏的，不显示");
        }
        this.shown = index.stream().mapToInt(Integer::intValue).toArray();
        return out.stream().flatMapToInt(java.util.Arrays::stream).toArray();
    }

    private Slot slot(int index) {
        return this.menu.slots.get(this.shown[index]);
    }

    /** 放得进时是这一格最多放几个，放不进是 0。 */
    int accepts(int index, int item, int count, int damage, int tag, int data) {
        ItemStack stack = ItemStack.rmcOf(new int[] {item, count, damage, tag, data}, 0, ItemData.of(data));
        if (this.menu == null) {
            return 0;
        }
        Slot s = this.slot(index);
        return s.mayPlace(stack) ? s.getMaxStackSize(stack) : 0;
    }

    /** Shift 点第 index 格。items 是全部格子现在的东西，每格五个数；返回 [搬完以后的, 这些物品]，
     * 后一个只为了让句柄活到引擎读完。 */
    Object[] quickMove(int index, int[] items) {
        ItemData[] data = ItemData.all(items, PER_SLOT - 1, PER_SLOT, null);
        if (this.menu == null) {
            return new Object[] {items, data};
        }
        Player player = this.side.person.now();
        Inventory inventory = player.getInventory();
        this.moving = true;
        try {
            for (int i = 0; i < this.shown.length; i++) {
                this.put(this.slot(i), ItemStack.rmcOf(items, i * PER_SLOT, ItemData.at(data, i)), inventory);
            }
            inventory.rmcLoaded(true);
            int real = this.shown[index];
            Slot s = this.menu.slots.get(real);
            if (s.mayPickup(player)) {
                // AbstractContainerMenu.doClick 的 QUICK_MOVE
                ItemStack clicked = this.menu.quickMoveStack(player, real);
                while (!clicked.isEmpty() && s.getItem().getItem() == clicked.getItem()) {
                    clicked = this.menu.quickMoveStack(player, real);
                }
            }
            int[] out = new int[items.length];
            ItemStack[] moved = new ItemStack[this.shown.length];
            for (int i = 0; i < this.shown.length; i++) {
                moved[i] = this.slot(i).getItem();
                System.arraycopy(moved[i].rmcNumbers(), 0, out, i * PER_SLOT, PER_SLOT);
            }
            return new Object[] {out, moved};
        } finally {
            inventory.rmcLoaded(false);
            this.moving = false;
            // 搬完的结果由引擎写；抛了异常的这一下不算。都以引擎那边为准，下次整个重抄
            this.side.blockEntities.reread(this.pos);
        }
    }

    /** 服务端的不经过 setItem：抄进来不算改动。客户端的容器是模组自己的类，只有 setItem。 */
    private void put(Slot s, ItemStack stack, Inventory inventory) {
        if (s.container == inventory) {
            inventory.rmcSet(s.getContainerSlot(), stack);
        } else if (this.side.client()) {
            s.container.setItem(s.getContainerSlot(), stack);
        } else {
            ((BlockEntity) s.container).rmcSetItem(s.getContainerSlot(), stack);
        }
    }

    boolean stillValid(double x, double y, double z) {
        if (this.menu == null) {
            return false;
        }
        Player player = this.side.person.now();
        player.rmcEye(new Vec3(x, y, z));
        try {
            // 碰一下：上次 Shift 点击记下的改动这次写回
            if (this.pos != null) {
                BlockEntities.get(this.pos);
            }
            if (this.menu.stillValid(player)) {
                return true;
            }
            // 当场关（ServerPlayer.tick 里的 closeContainer）：方块已经没了的话，引擎不会再说"关上了"
            this.remove(player);
            return false;
        } finally {
            player.rmcEye(null);
        }
    }

    // ---- 界面 ----

    /** 造界面，返回 [宽, 高]；这种菜单没有登记过界面时是 null。 */
    int[] screenOpen(String id) {
        this.ensure(id, true);
        if (this.menu == null) {
            return null;
        }
        this.screen = MenuScreens.rmcCreate(this.menu, this.side.person.now().getInventory(), this.title);
        if (this.screen instanceof AbstractContainerScreen<?> s) {
            return s.rmcSize();
        }
        this.screen = null;
        return null;
    }

    /** 界面关上了。客户端的菜单跟着没了；服务端的等引擎说那一格关上了（{@link #closed}）。 */
    void screenClose() {
        if (this.side.client() && this.menu != null) {
            this.remove(this.side.person.now());
        }
    }

    void screenPaint(int width, int height, int mouseX, int mouseY, float partial) {
        if (this.screen == null) {
            return;
        }
        this.screen.rmcResize(width, height);
        GuiGraphicsExtractor g = new GuiGraphicsExtractor(width, height);
        this.screen.extractBackground(g, mouseX, mouseY, partial);
        this.screen.extractRenderState(g, mouseX, mouseY, partial);
    }
}
