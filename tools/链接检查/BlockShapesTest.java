// 兼容桥里照原版写的方块类（活板门、门、栅栏……）和原版对照：每个状态的排列、形状、碰撞、挡光。
// 原版那一边是 crates/world/data/blocks.bin（tools/方块导出 从 26.3 导出的），不用本机文件。
// 用法见同目录 README.md。全过退出 0，有不对的退出 1，读不了 blocks.bin 退出 2。

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Function;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.item.DyeColor;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.ChainBlock;
import net.minecraft.world.level.block.DoorBlock;
import net.minecraft.world.level.block.FenceBlock;
import net.minecraft.world.level.block.FenceGateBlock;
import net.minecraft.world.level.block.IronBarsBlock;
import net.minecraft.world.level.block.LanternBlock;
import net.minecraft.world.level.block.RotatedPillarBlock;
import net.minecraft.world.level.block.SlabBlock;
import net.minecraft.world.level.block.StainedGlassBlock;
import net.minecraft.world.level.block.StainedGlassPaneBlock;
import net.minecraft.world.level.block.StairBlock;
import net.minecraft.world.level.block.TrapDoorBlock;
import net.minecraft.world.level.block.WallBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockSetType;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.level.block.state.properties.WoodType;
import net.minecraft.world.phys.shapes.VoxelShape;

public final class BlockShapesTest {
    static final EmptyBlockGetter G = EmptyBlockGetter.INSTANCE;
    static final BlockPos Z = BlockPos.ZERO;
    /** 导出数据里六个面的顺序。 */
    static final Direction[] DIRS = {Direction.EAST, Direction.WEST, Direction.UP, Direction.DOWN, Direction.SOUTH, Direction.NORTH};

    /** props 的取值都把默认的放第一个，states 按这个顺序排。 */
    record Real(LinkedHashMap<String, List<String>> props, int first, int count) {}

    record RealState(int collision, int outline, int dampening, int flags, int fluid, int sturdy) {}

    static final class Data {
        final ByteBuffer in;
        final List<float[]> shapes = new ArrayList<>();
        final Map<String, Real> blocks = new HashMap<>();
        final List<RealState> states = new ArrayList<>();

        Data(byte[] bytes) {
            this.in = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN);
            if (this.in.getInt() != 0x4B4C4232) {
                throw new IllegalArgumentException("文件头不对");
            }
            for (int n = this.u16(); n > 0; n--) {
                this.str();
            }
            for (int n = this.u16(); n > 0; n--) {
                float[] boxes = new float[this.u8() * 6];
                for (int i = 0; i < boxes.length; i++) {
                    boxes[i] = this.in.getFloat();
                }
                this.shapes.add(boxes);
            }
            int faces = this.u16();
            this.skip(2 * faces * faces);
            int specials = this.u16();
            for (int n = this.u16(); n > 0; n--) {
                this.str();
            }
            for (; specials > 0; specials--) {
                this.skip(this.u16() * (2 + 4 + 23 * 4));
            }
            for (int n = this.u16(); n > 0; n--) {
                this.block();
            }
            for (int n = this.in.getInt(); n > 0; n--) {
                int collision = this.u16();
                int outline = this.u16();
                this.u8();
                int dampening = this.u8();
                int flags = this.in.getInt();
                int fluid = this.u8();
                this.skip(6);
                int sturdy = this.in.getInt();
                this.skip(2);
                this.states.add(new RealState(collision, outline, dampening, flags, fluid, sturdy));
            }
        }

        void block() {
            String name = this.str();
            this.str();
            LinkedHashMap<String, List<String>> props = new LinkedHashMap<>();
            for (int n = this.u8(); n > 0; n--) {
                String key = this.str();
                List<String> values = new ArrayList<>();
                for (int v = this.u8(); v > 0; v--) {
                    values.add(this.str());
                }
                props.put(key, values);
            }
            this.blocks.put(name, new Real(props, this.u16(), this.u16()));
            this.skip(4 + 1 + 5 * 4);
            for (int i = 0; i < 4; i++) {
                this.str();
            }
            this.skip(1 + 2 * 4);
            this.skip(2 * this.u16());
            this.u8();
            this.str();
            this.skip(2 + 4);
        }

        int u8() {
            return this.in.get() & 0xFF;
        }

        int u16() {
            return this.in.getShort() & 0xFFFF;
        }

        void skip(int n) {
            this.in.position(this.in.position() + n);
        }

        String str() {
            byte[] b = new byte[this.u16()];
            this.in.get(b);
            return new String(b, StandardCharsets.UTF_8);
        }
    }

    /** 原版的构造函数是 protected，模组都是这样继承的。 */
    static final class Bars extends IronBarsBlock {
        Bars(BlockBehaviour.Properties p) {
            super(p);
        }
    }

    static int states;
    static int failed;

    static void same(Object want, Object got, String what) {
        if (!want.equals(got)) {
            failed++;
            if (failed <= 40) {
                System.out.println("不对：" + what + "，原版 " + want + "，桥 " + got);
            }
        }
    }

    static String boxes(float[] b) {
        return java.util.Arrays.toString(b);
    }

    static <T extends Comparable<T>> BlockState with(BlockState s, Property<T> p, String value) {
        return s.setValue(p, p.getValue(value).orElseThrow(() -> new IllegalStateException(p + " 没有取值 " + value)));
    }

    static <T extends Comparable<T>> List<String> names(Property<T> p) {
        return p.getPossibleValues().stream().map(p::getName).toList();
    }

    static void compare(Data data, String name, Function<BlockBehaviour.Properties, Block> make) {
        Real real = data.blocks.get(name);
        if (real == null) {
            throw new IllegalStateException("blocks.bin 里没有 " + name);
        }
        BlockBehaviour.Properties p = BlockBehaviour.Properties.of()
                .setId(ResourceKey.create(Registries.BLOCK, Identifier.fromNamespaceAndPath("rmctest", name)));
        if ((data.states.get(real.first).flags & 1) == 0) {
            p.noOcclusion();
        }
        Block block = make.apply(p);

        // 属性的先后、取值的个数、默认值
        List<Property<?>> props = List.copyOf(block.stateDefinition.getProperties());
        same(List.copyOf(real.props.keySet()), props.stream().map(Property::getName).toList(), name + " 的属性顺序");
        same(real.count, block.stateDefinition.getPossibleStates().size(), name + " 的状态数");
        BlockState def = block.defaultBlockState();
        for (Property<?> q : props) {
            List<String> values = real.props.get(q.getName());
            same(List.copyOf(new java.util.TreeSet<>(values)), List.copyOf(new java.util.TreeSet<>(names(q))), name + " 的 " + q.getName() + " 取值");
            same(def, with(def, q, values.get(0)), name + " 的 " + q.getName() + " 默认值");
        }

        for (int i = 0; i < real.count; i++) {
            BlockState s = def;
            int rest = i;
            for (int k = props.size() - 1; k >= 0; k--) {
                List<String> values = real.props.get(props.get(k).getName());
                s = with(s, props.get(k), values.get(rest % values.size()));
                rest /= values.size();
            }
            RealState r = data.states.get(real.first + i);
            states++;
            same(boxes(data.shapes.get(r.outline)), boxes(s.getShape(G, Z).rmcBoxes()), s + " 的形状");
            same(boxes(data.shapes.get(r.collision)), boxes(s.getCollisionShape(G, Z).rmcBoxes()), s + " 的碰撞");
            same(r.dampening, s.getLightDampening(), s + " 的挡光");
            same((r.flags & 2) != 0, s.isSolidRender(), s + " 是不是实心");
            same((r.flags & 4) != 0, s.isCollisionShapeFullBlock(G, Z), s + " 的碰撞是不是整块");
            same((r.flags & 8) != 0, s.useShapeForLightOcclusion(), s + " 按形状挡光");
            same((r.flags & 128) != 0, s.propagatesSkylightDown(), s + " 透天光");
            same((r.fluid & 64) != 0, !s.getFluidState().isEmpty(), s + " 有没有水");
            VoxelShape support = s.getBlockSupportShape(G, Z);
            for (int k = 0; k < 6; k++) {
                same((r.sturdy >> k * 3 & 1) != 0, Block.isFaceFull(support, DIRS[k]), s + " 的 " + DIRS[k] + " 面撑不撑得住");
            }
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) {
            System.err.println("用法：BlockShapesTest <blocks.bin>");
            System.exit(2);
        }
        Data data = null;
        try {
            data = new Data(Files.readAllBytes(Path.of(args[0])));
        } catch (java.io.IOException | RuntimeException e) {
            System.err.println("读不了 " + args[0] + "：" + e);
            System.exit(2);
        }
        compare(data, "oak_trapdoor", p -> new TrapDoorBlock(BlockSetType.OAK, p));
        compare(data, "oak_door", p -> new DoorBlock(BlockSetType.OAK, p));
        compare(data, "oak_fence", FenceBlock::new);
        compare(data, "oak_fence_gate", p -> new FenceGateBlock(WoodType.OAK, p));
        compare(data, "oak_stairs", p -> new StairBlock(new Block(BlockBehaviour.Properties.of()
                .setId(ResourceKey.create(Registries.BLOCK, Identifier.fromNamespaceAndPath("rmctest", "base")))).defaultBlockState(), p));
        compare(data, "oak_slab", SlabBlock::new);
        compare(data, "cobblestone_wall", WallBlock::new);
        compare(data, "iron_bars", Bars::new);
        compare(data, "lantern", LanternBlock::new);
        compare(data, "iron_chain", ChainBlock::new);
        compare(data, "oak_log", RotatedPillarBlock::new);
        compare(data, "white_stained_glass", p -> new StainedGlassBlock(DyeColor.WHITE, p));
        compare(data, "white_stained_glass_pane", p -> new StainedGlassPaneBlock(DyeColor.WHITE, p));
        System.out.println("13 种方块、" + states + " 个状态，" + failed + " 处不对");
        System.exit(failed == 0 ? 0 : 1);
    }
}
