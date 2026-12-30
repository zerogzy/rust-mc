package rmc.bridge;

import java.util.ArrayList;
import java.util.List;
import java.util.function.IntSupplier;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;
import net.minecraft.world.item.component.TooltipDisplay;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.item.context.UseOnContext;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;
import net.rmc.MobShell;

/** Rust 调 Java 的入口（design.md D9），参数只有编号和数字。只在方块重写了对应的方法时才会被调。 */
final class Callbacks {
    private Callbacks() {}

    /** 只在服务端调的那几个用；客户端预测也会调的用 Sides.level()。 */
    private static final ServerLevel LEVEL = ServerLevel.INSTANCE;

    /** 现在的玩家，朝向设成这次的。 */
    static Player player(float yaw, float pitch) {
        Player p = Player.rmcCurrent();
        p.setYRot(yaw);
        p.setXRot(pitch);
        return p;
    }

    /** 0 PASS，1 SUCCESS，2 CONSUME，3 FAIL，4 TRY_WITH_EMPTY_HAND。 */
    private static int code(InteractionResult r) {
        if (r == InteractionResult.SUCCESS || r == InteractionResult.SUCCESS_SERVER) {
            return 1;
        }
        if (r == InteractionResult.CONSUME) {
            return 2;
        }
        if (r == InteractionResult.FAIL) {
            return 3;
        }
        if (r == InteractionResult.TRY_WITH_EMPTY_HAND) {
            return 4;
        }
        return r.consumesAction() ? 1 : 0;
    }

    private static BlockHitResult hit(int x, int y, int z, int face, double px, double py, double pz, boolean inside) {
        return new BlockHitResult(new Vec3(px, py, pz), Direction.from3DDataValue(face), new BlockPos(x, y, z), inside);
    }

    /** 能写世界的回调都包在这里面：碰过的方块实体在最外层结束时写回引擎，中途抛异常也写回（compat-bridge-3 design.md D3、D8）。 */
    private static int world(IntSupplier body) {
        BlockEntities here = Side.now().blockEntities;
        here.enter();
        try {
            return body.getAsInt();
        } finally {
            here.leave();
        }
    }

    private static void run(Runnable body) {
        world(() -> {
            body.run();
            return 0;
        });
    }

    private static int use(IntSupplier body) {
        Side side = Side.now();
        boolean before = side.using;
        side.using = true;
        try {
            return world(body);
        } finally {
            side.using = before;
        }
    }

    static int use(int state, int x, int y, int z, boolean withItem, int hand, int face, double px, double py, double pz,
            boolean inside, float yaw, float pitch) {
        Player player = player(yaw, pitch);
        BlockState s = Ids.state(state);
        BlockHitResult hit = hit(x, y, z, face, px, py, pz, inside);
        Level level = Sides.level();
        return use(() -> code(
                withItem ? s.useItemOn(player.getItemInHand(hand(hand)), level, player, hand(hand), hit) : s.useWithoutItem(level, player, hit)));
    }

    /** x y z 是要放进去的格子，cx cy cz 是点到的格子。放不了是 -1。 */
    static int placement(int block, int x, int y, int z, int cx, int cy, int cz, int face, double px, double py, double pz,
            boolean inside, boolean replaceClicked, float yaw, float pitch, boolean sneaking) {
        BlockPlaceContext c = new BlockPlaceContext(
                hit(cx, cy, cz, face, px, py, pz, inside), new BlockPos(x, y, z), replaceClicked, yaw, pitch, sneaking,
                new ItemStack(Ids.block(block).asItem()));
        BlockState s = Ids.block(block).getStateForPlacement(c);
        return s == null ? -1 : Ids.id(s);
    }

    static void placedBy(int state, int x, int y, int z, float yaw, float pitch) {
        BlockState s = Ids.state(state);
        run(() -> s.getBlock().setPlacedBy(Sides.level(),new BlockPos(x, y, z), s, player(yaw, pitch), new ItemStack(s.getBlock().asItem())));
    }

    static int updateShape(int state, int x, int y, int z, int dir, int neighbor) {
        BlockPos pos = new BlockPos(x, y, z);
        Direction d = Direction.from3DDataValue(dir);
        Level level = Sides.level();
        return Ids.id(Ids.state(state).updateShape(level, level, pos, d, pos.relative(d), Ids.state(neighbor), level.getRandom()));
    }

    static void neighborChanged(int state, int x, int y, int z, int from) {
        run(() -> Ids.state(state).handleNeighborChanged(LEVEL, new BlockPos(x, y, z), Ids.state(from).getBlock(), null, false));
    }

    static void onPlace(int state, int x, int y, int z, int old) {
        run(() -> Ids.state(state).onPlace(LEVEL, new BlockPos(x, y, z), Ids.state(old), false));
    }

    static void afterRemoval(int state, int x, int y, int z) {
        run(() -> Ids.state(state).affectNeighborsAfterRemoval(LEVEL, new BlockPos(x, y, z), false));
    }

    static void tick(int state, int x, int y, int z, boolean random) {
        BlockState s = Ids.state(state);
        BlockPos pos = new BlockPos(x, y, z);
        run(() -> {
            if (random) {
                s.randomTick(LEVEL, pos, LEVEL.getRandom());
            } else {
                s.tick(LEVEL, pos, LEVEL.getRandom());
            }
        });
    }

    // ---- 方块实体、菜单、座位（compat-bridge-3 design.md D4～D7） ----

    static void beTick(int state, int x, int y, int z) {
        run(() -> BlockEntities.tick(state, x, y, z));
    }

    /** 比较器读数。只能看，改了不算。 */
    static int analog(int state, int x, int y, int z, int dir) {
        return Ids.state(state).getAnalogOutputSignal(LEVEL, new BlockPos(x, y, z), Direction.from3DDataValue(dir));
    }

    /** 这一格的界面关上了。 */
    static void closed(int x, int y, int z) {
        run(() -> menus().closed(new BlockPos(x, y, z)));
    }

    private static Menus menus() {
        return Side.now().menus;
    }

    static int stillValid(double x, double y, double z) {
        return world(() -> menus().stillValid(x, y, z) ? 1 : 0);
    }

    static boolean showMenu(String id) {
        return menus().show(id);
    }

    static int[] menuSlots(String id) {
        return menus().slots(id);
    }

    static int menuAccepts(int index, int item, int count, int damage, int tag, int title, int comps) {
        return menus().accepts(index, item, count, damage, tag, title, comps);
    }

    static int[] menuQuickMove(int index, int[] items) {
        return menus().quickMove(index, items);
    }

    static int[] screenOpen(String id) {
        return menus().screenOpen(id);
    }

    static void screenClose() {
        menus().screenClose();
    }

    static void screenPaint(int width, int height, int mouseX, int mouseY, float partial) {
        menus().screenPaint(width, height, mouseX, mouseY, partial);
    }

    static int entitiesTick(int riding, boolean world, float yaw, float pitch) {
        player(yaw, pitch);
        return Entities.tick(riding, world);
    }

    // ---- 物品（compat-bridge-2 design.md D7） ----

    private static InteractionHand hand(int hand) {
        return hand == 0 ? InteractionHand.MAIN_HAND : InteractionHand.OFF_HAND;
    }

    /** 结果的编号；带着"手上换成什么"的先告诉引擎。 */
    private static int itemCode(InteractionResult r) {
        if (r instanceof InteractionResult.Success s && s.heldItemTransformedTo() != null) {
            ItemStack to = s.heldItemTransformedTo();
            if (to.isEmpty()) {
                Native.transformHeld(-1, 0, 0, 0);
            } else {
                Native.transformHeld(Ids.id(to.getItem()), to.getCount(), to.getDamageValue(), to.rmcComps());
            }
        }
        // 带了换成什么的不是那几个常量，按挥不挥手分
        return r instanceof InteractionResult.Success s ? s.shouldSwing() ? 1 : 2 : code(r);
    }

    /** 吃完。手上这一叠的改动都直接写回引擎，返回的是别的一叠时换成它。 */
    static void itemFinish(float yaw, float pitch) {
        Player player = player(yaw, pitch);
        ItemStack held = player.getItemInHand(InteractionHand.MAIN_HAND);
        ItemStack left = held.getItem().finishUsingItem(held, Sides.level(), player);
        if (left != held) {
            Native.setHeld(0, left.isEmpty() ? -1 : Ids.id(left.getItem()), left.getCount(), left.getDamageValue(), left.rmcComps());
        }
    }

    static int itemUse(int hand, float yaw, float pitch) {
        Player player = player(yaw, pitch);
        return use(() -> itemCode(player.getItemInHand(hand(hand)).getItem().use(Sides.level(), player, hand(hand))));
    }

    static int itemUseOn(int hand, int x, int y, int z, int face, double px, double py, double pz, boolean inside, float yaw, float pitch) {
        UseOnContext c = new UseOnContext(player(yaw, pitch), hand(hand), hit(x, y, z, face, px, py, pz, inside));
        return use(() -> itemCode(c.getItemInHand().getItem().useOn(c)));
    }

    static int itemInteract(int hand, int id, String type, double x, double y, double z, float health, float yaw, float pitch) {
        Player player = player(yaw, pitch);
        ItemStack held = player.getItemInHand(hand(hand));
        MobShell target = new MobShell(EntityType.rmcOf(type), id, new Vec3(x, y, z), health);
        return world(() -> itemCode(held.getItem().interactLivingEntity(held, player, target, hand(hand))));
    }

    /** ChatFormatting 前 16 个的颜色。 */
    private static final int[] COLORS = {0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF, 0x55FF55,
        0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF};

    /** 每行依次是："k" 翻译键或 "t" 现成的文字、颜色、文字、参数个数、各个参数。 */
    @SuppressWarnings("deprecation")
    static String[] itemHover(int item, int count, int damage, boolean shift) {
        List<String> out = new ArrayList<>();
        ItemStack stack = new ItemStack(Ids.item(item), count, damage, -1);
        stack.getItem().appendHoverText(stack, Item.TooltipContext.EMPTY, TooltipDisplay.DEFAULT, line -> {
            int color = line.getStyle().rmcColor();
            // 有接在后面的，翻译键拼不起来，给兜底的文字
            boolean key = line.getContents() instanceof TranslatableContents && line.getSiblings().isEmpty();
            out.add(key ? "k" : "t");
            out.add(Integer.toString(0xFF000000 | (color < 0 ? 0xFFFFFF : COLORS[color])));
            if (key) {
                TranslatableContents t = (TranslatableContents) line.getContents();
                out.add(t.getKey());
                out.add(Integer.toString(t.getArgs().length));
                for (Object a : t.getArgs()) {
                    out.add(a instanceof Component c ? c.getString() : String.valueOf(a));
                }
            } else {
                out.add(line.getString());
                out.add("0");
            }
        }, NORMAL);
        return out.toArray(String[]::new);
    }

    private static final TooltipFlag NORMAL = new TooltipFlag() {
        @Override
        public boolean isAdvanced() {
            return false;
        }

        @Override
        public boolean isCreative() {
            return false;
        }
    };
}
