package net.minecraft.world.level.block.state.properties;

import java.util.function.Predicate;
import net.minecraft.core.Direction;
import net.minecraft.util.StringRepresentable;

/** 取值是原版专用枚举的（铁轨、红石线、床……）没有写，模组用到时再加。 */
public class BlockStateProperties {
    public static final BooleanProperty ATTACHED = bool("attached");
    public static final BooleanProperty BERRIES = bool("berries");
    public static final BooleanProperty BLOOM = bool("bloom");
    public static final BooleanProperty BOTTOM = bool("bottom");
    public static final BooleanProperty CONDITIONAL = bool("conditional");
    public static final BooleanProperty DISARMED = bool("disarmed");
    public static final BooleanProperty DRAG = bool("drag");
    public static final BooleanProperty ENABLED = bool("enabled");
    public static final BooleanProperty EXTENDED = bool("extended");
    public static final BooleanProperty EYE = bool("eye");
    public static final BooleanProperty FALLING = bool("falling");
    public static final BooleanProperty HANGING = bool("hanging");
    public static final BooleanProperty HAS_RECORD = bool("has_record");
    public static final BooleanProperty HAS_BOOK = bool("has_book");
    public static final BooleanProperty INVERTED = bool("inverted");
    public static final BooleanProperty IN_WALL = bool("in_wall");
    public static final BooleanProperty LIT = bool("lit");
    public static final BooleanProperty LOCKED = bool("locked");
    public static final BooleanProperty OCCUPIED = bool("occupied");
    public static final BooleanProperty OPEN = bool("open");
    public static final BooleanProperty PERSISTENT = bool("persistent");
    public static final BooleanProperty POWERED = bool("powered");
    public static final BooleanProperty SHORT = bool("short");
    public static final BooleanProperty SIGNAL_FIRE = bool("signal_fire");
    public static final BooleanProperty SNOWY = bool("snowy");
    public static final BooleanProperty TRIGGERED = bool("triggered");
    public static final BooleanProperty UNSTABLE = bool("unstable");
    public static final BooleanProperty WATERLOGGED = bool("waterlogged");
    public static final EnumProperty<Direction.Axis> HORIZONTAL_AXIS = of("axis", Direction.Axis.class, Direction.Axis::isHorizontal);
    public static final EnumProperty<Direction.Axis> AXIS = of("axis", Direction.Axis.class);
    public static final BooleanProperty UP = bool("up");
    public static final BooleanProperty DOWN = bool("down");
    public static final BooleanProperty NORTH = bool("north");
    public static final BooleanProperty EAST = bool("east");
    public static final BooleanProperty SOUTH = bool("south");
    public static final BooleanProperty WEST = bool("west");
    public static final EnumProperty<Direction> FACING = vanilla(EnumProperty.create(
            "facing", Direction.class, Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST, Direction.UP, Direction.DOWN));
    public static final EnumProperty<Direction> FACING_HOPPER = of("facing", Direction.class, direction -> direction != Direction.UP);
    public static final EnumProperty<Direction> HORIZONTAL_FACING = of("facing", Direction.class, Direction.Plane.HORIZONTAL);
    public static final IntegerProperty FLOWER_AMOUNT = range("flower_amount", 1, 4);
    public static final IntegerProperty SEGMENT_AMOUNT = range("segment_amount", 1, 4);
    public static final EnumProperty<AttachFace> ATTACH_FACE = of("face", AttachFace.class);
    public static final EnumProperty<WallSide> EAST_WALL = of("east", WallSide.class);
    public static final EnumProperty<WallSide> NORTH_WALL = of("north", WallSide.class);
    public static final EnumProperty<WallSide> SOUTH_WALL = of("south", WallSide.class);
    public static final EnumProperty<WallSide> WEST_WALL = of("west", WallSide.class);
    public static final EnumProperty<DoubleBlockHalf> DOUBLE_BLOCK_HALF = of("half", DoubleBlockHalf.class);
    public static final EnumProperty<Half> HALF = of("half", Half.class);
    public static final IntegerProperty AGE_1 = range("age", 0, 1);
    public static final IntegerProperty AGE_2 = range("age", 0, 2);
    public static final IntegerProperty AGE_3 = range("age", 0, 3);
    public static final IntegerProperty AGE_4 = range("age", 0, 4);
    public static final IntegerProperty AGE_5 = range("age", 0, 5);
    public static final IntegerProperty AGE_7 = range("age", 0, 7);
    public static final IntegerProperty AGE_15 = range("age", 0, 15);
    public static final IntegerProperty AGE_25 = range("age", 0, 25);
    public static final IntegerProperty BITES = range("bites", 0, 6);
    public static final IntegerProperty CANDLES = range("candles", 1, 4);
    public static final IntegerProperty DELAY = range("delay", 1, 4);
    public static final IntegerProperty DISTANCE = range("distance", 1, 7);
    public static final IntegerProperty EGGS = range("eggs", 1, 4);
    public static final IntegerProperty HATCH = range("hatch", 0, 2);
    public static final IntegerProperty LAYERS = range("layers", 1, 8);
    public static final IntegerProperty LEVEL_CAULDRON = range("level", 1, 3);
    public static final IntegerProperty LEVEL_COMPOSTER = range("level", 0, 8);
    public static final IntegerProperty LEVEL_FLOWING = range("level", 1, 8);
    public static final IntegerProperty LEVEL_HONEY = range("honey_level", 0, 5);
    public static final IntegerProperty LEVEL = range("level", 0, 15);
    public static final IntegerProperty MOISTURE = range("moisture", 0, 7);
    public static final IntegerProperty NOTE = range("note", 0, 24);
    public static final IntegerProperty PICKLES = range("pickles", 1, 4);
    public static final IntegerProperty POWER = range("power", 0, 15);
    public static final IntegerProperty STAGE = range("stage", 0, 1);
    public static final IntegerProperty STABILITY_DISTANCE = range("distance", 0, 7);
    public static final IntegerProperty RESPAWN_ANCHOR_CHARGES = range("charges", 0, 4);
    public static final IntegerProperty ROTATION_16 = range("rotation", 0, 15);
    public static final EnumProperty<DoorHingeSide> DOOR_HINGE = of("hinge", DoorHingeSide.class);
    public static final EnumProperty<SlabType> SLAB_TYPE = of("type", SlabType.class);
    public static final EnumProperty<StairsShape> STAIRS_SHAPE = of("shape", StairsShape.class);

    private static <P extends Property<?>> P vanilla(P property) {
        property.rmcVanilla = true;
        return property;
    }

    private static BooleanProperty bool(String name) {
        return vanilla(BooleanProperty.create(name));
    }

    private static IntegerProperty range(String name, int min, int max) {
        return vanilla(IntegerProperty.create(name, min, max));
    }

    private static <T extends Enum<T> & StringRepresentable> EnumProperty<T> of(String name, Class<T> type) {
        return vanilla(EnumProperty.create(name, type));
    }

    private static <T extends Enum<T> & StringRepresentable> EnumProperty<T> of(String name, Class<T> type, Predicate<T> filter) {
        return vanilla(EnumProperty.create(name, type, filter));
    }
}
