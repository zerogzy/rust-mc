package rmctest.payloads;

import com.mojang.datafixers.util.Either;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.time.Instant;
import java.util.BitSet;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.HashSet;
import java.util.HexFormat;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;
import java.util.OptionalInt;
import java.util.Set;
import java.util.UUID;
import java.util.function.BiPredicate;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.UUIDUtil;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.item.DyeColor;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.phys.Vec3;

/** 编解码：写出来的字节 "bytes <哪个> <十六进制>"；写了再读 "back <哪个> <几个值> ok"，不同的 "differs <哪个> ..."。 */
final class Codecs {
    private Codecs() {}

    static void run() {
        bytes("VAR_INT", ByteBufCodecs.VAR_INT, 300);
        bytes("STRING_UTF8", ByteBufCodecs.STRING_UTF8, "é");
        bytes("BlockPos", BlockPos.STREAM_CODEC, new BlockPos(1, 2, 3));
        numbers();
        groups();
        game();
        friendly();
    }

    private static RegistryFriendlyByteBuf buffer() {
        return new RegistryFriendlyByteBuf(Unpooled.buffer(), RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY));
    }

    private static <V> void bytes(String name, StreamCodec<? super RegistryFriendlyByteBuf, V> codec, V value) {
        RegistryFriendlyByteBuf b = buffer();
        codec.encode(b, value);
        byte[] out = new byte[b.readableBytes()];
        b.readBytes(out);
        PayloadsMod.say("bytes " + name + " " + HexFormat.ofDelimiter(" ").withUpperCase().formatHex(out));
    }

    /** 数组也按内容比。 */
    @SafeVarargs
    private static <V> void back(String name, StreamCodec<? super RegistryFriendlyByteBuf, V> codec, V... values) {
        backBy(name, codec, Objects::deepEquals, values);
    }

    @SafeVarargs
    private static <V> void backBy(String name, StreamCodec<? super RegistryFriendlyByteBuf, V> codec, BiPredicate<V, V> same, V... values) {
        int ok = 0;
        for (V value : values) {
            try {
                RegistryFriendlyByteBuf b = buffer();
                codec.encode(b, value);
                V got = codec.decode(b);
                if (b.isReadable()) {
                    PayloadsMod.say("differs " + name + " " + value + "：剩下 " + b.readableBytes() + " 字节");
                } else if (!same.test(value, got)) {
                    PayloadsMod.say("differs " + name + " " + value + "：读出来是 " + got);
                } else {
                    ok++;
                }
            } catch (RuntimeException e) {
                PayloadsMod.say("differs " + name + " " + value + "：" + e);
            }
        }
        PayloadsMod.say("back " + name + " " + ok + " ok");
    }

    private static void numbers() {
        back("BOOL", ByteBufCodecs.BOOL, true, false);
        back("BYTE", ByteBufCodecs.BYTE, (byte) 0, Byte.MIN_VALUE, Byte.MAX_VALUE);
        // 一格是 360 / 256 度，只有整格的读得回来
        back("ROTATION_BYTE", ByteBufCodecs.ROTATION_BYTE, 0.0F, 90.0F, -180.0F);
        back("SHORT", ByteBufCodecs.SHORT, (short) -2, Short.MIN_VALUE, Short.MAX_VALUE);
        back("UNSIGNED_SHORT", ByteBufCodecs.UNSIGNED_SHORT, 0, 40000, 65535);
        back("INT", ByteBufCodecs.INT, -2, Integer.MIN_VALUE, Integer.MAX_VALUE);
        back("VAR_INT", ByteBufCodecs.VAR_INT, 0, 127, 128, -1, Integer.MIN_VALUE, Integer.MAX_VALUE);
        back("OPTIONAL_VAR_INT", ByteBufCodecs.OPTIONAL_VAR_INT, OptionalInt.empty(), OptionalInt.of(0), OptionalInt.of(300));
        back("LONG", ByteBufCodecs.LONG, -2L, Long.MIN_VALUE, Long.MAX_VALUE);
        back("VAR_LONG", ByteBufCodecs.VAR_LONG, 0L, 128L, -1L, Long.MIN_VALUE, Long.MAX_VALUE);
        back("FLOAT", ByteBufCodecs.FLOAT, 0.1F, -0.0F, Float.NaN, Float.NEGATIVE_INFINITY);
        back("DOUBLE", ByteBufCodecs.DOUBLE, 0.1, -0.0, Double.NaN, Double.MAX_VALUE);
        back("BYTE_ARRAY", ByteBufCodecs.BYTE_ARRAY, new byte[0], new byte[] {1, -1, 0});
        back("byteArray", ByteBufCodecs.byteArray(3), new byte[] {1, -1, 0});
        back("LONG_ARRAY", ByteBufCodecs.LONG_ARRAY, new long[0], new long[] {1, Long.MIN_VALUE});
        back("BIT_SET", ByteBufCodecs.BIT_SET, new BitSet(), BitSet.valueOf(new long[] {5, 1}));
        back("fixedBitSet", ByteBufCodecs.fixedBitSet(10), new BitSet(), BitSet.valueOf(new long[] {0x201}));
        back("STRING_UTF8", ByteBufCodecs.STRING_UTF8, "", "abc", "中文é😀");
        back("stringUtf8", ByteBufCodecs.stringUtf8(2), "中文");
        back("PLAYER_NAME", ByteBufCodecs.PLAYER_NAME, "Steve");
        back("CONTAINER_ID", ByteBufCodecs.CONTAINER_ID, 7);
        // 读出来总是不透明的
        back("RGB_COLOR", ByteBufCodecs.RGB_COLOR, 0xFF000000, 0xFF123456, 0xFFFFFFFF);
        back("INSTANT", ByteBufCodecs.INSTANT, Instant.ofEpochMilli(0), Instant.ofEpochMilli(1_700_000_000_123L));
    }

    private static void groups() {
        StreamCodec<ByteBuf, List<Integer>> list = ByteBufCodecs.VAR_INT.apply(ByteBufCodecs.list());
        StreamCodec<ByteBuf, List<Integer>> three = ByteBufCodecs.VAR_INT.apply(ByteBufCodecs.list(3));
        StreamCodec<ByteBuf, List<Integer>> two = ByteBufCodecs.VAR_INT.apply(ByteBufCodecs.fixedSizeList(2));
        StreamCodec<ByteBuf, Set<String>> set = ByteBufCodecs.collection(HashSet::new, ByteBufCodecs.STRING_UTF8);
        StreamCodec<ByteBuf, Map<String, Integer>> map = ByteBufCodecs.map(HashMap::new, ByteBufCodecs.STRING_UTF8, ByteBufCodecs.VAR_INT);
        StreamCodec<ByteBuf, Optional<String>> optional = ByteBufCodecs.optional(ByteBufCodecs.STRING_UTF8);
        StreamCodec<ByteBuf, Either<Integer, String>> either = ByteBufCodecs.either(ByteBufCodecs.VAR_INT, ByteBufCodecs.STRING_UTF8);
        StreamCodec<ByteBuf, String> prefixed = ByteBufCodecs.STRING_UTF8.apply(ByteBufCodecs.lengthPrefixed(100));
        back("list", list, List.of(), List.of(1, 300, -1));
        back("list-max", three, List.of(1, 2, 3));
        back("fixedSizeList", two, List.of(4, 5));
        back("collection", set, Set.of(), Set.of("a", "中"));
        back("map", map, Map.of(), Map.of("a", 1, "中", -1));
        back("optional", optional, Optional.empty(), Optional.of("中"));
        back("either", either, Either.left(300), Either.right("中"));
        back("lengthPrefixed", prefixed, "", "中文");
    }

    private static void game() {
        back("BlockPos", BlockPos.STREAM_CODEC, BlockPos.ZERO, new BlockPos(-1, -64, -1), new BlockPos(29999999, 319, -29999999));
        back("ChunkPos", ChunkPos.STREAM_CODEC, new ChunkPos(0, 0), new ChunkPos(-5, 7));
        back("Vec3", Vec3.STREAM_CODEC, new Vec3(0.1, -64.5, 3.0E7));
        back("Identifier", Identifier.STREAM_CODEC, Identifier.parse("stone"), Identifier.parse("rmc_test_payloads:a/b.c"));
        back("ResourceKey", ResourceKey.streamCodec(Registries.BLOCK), ResourceKey.create(Registries.BLOCK, Identifier.parse("stone")));
        back("Direction", Direction.STREAM_CODEC, Direction.values());
        back("InteractionHand", InteractionHand.STREAM_CODEC, InteractionHand.values());
        back("DyeColor", DyeColor.STREAM_CODEC, DyeColor.values());
        back("UUID", UUIDUtil.STREAM_CODEC, new UUID(0, 0), new UUID(0x8000000000000001L, -2L));
        StreamCodec<RegistryFriendlyByteBuf, Block> block = ByteBufCodecs.registry(Registries.BLOCK);
        back("registry", block, Blocks.STONE, Blocks.EMERALD_BLOCK);
        ItemStack sword = new ItemStack(BuiltInRegistries.ITEM.getValue(Identifier.parse("diamond_sword")));
        sword.set(DataComponents.DAMAGE, 5);
        backBy("ItemStack", ItemStack.STREAM_CODEC, Codecs::sameStack, new ItemStack(Items.STICK, 64), sword);
        backBy("ItemStack-optional", ItemStack.OPTIONAL_STREAM_CODEC, Codecs::sameStack, ItemStack.EMPTY, sword);
        PayloadsMod.say("sword " + sword.getDamageValue());
    }

    private static boolean sameStack(ItemStack a, ItemStack b) {
        return a.isEmpty() == b.isEmpty() && a.getItem() == b.getItem() && a.getCount() == b.getCount() && a.getDamageValue() == b.getDamageValue();
    }

    /** 直接用 FriendlyByteBuf 的方法读写。 */
    private static void friendly() {
        back("writeUtf", StreamCodec.<RegistryFriendlyByteBuf, String>of((b, v) -> b.writeUtf(v), b -> b.readUtf()), "中文");
        back("writeEnum", StreamCodec.<RegistryFriendlyByteBuf, Direction>of((b, v) -> b.writeEnum(v), b -> b.readEnum(Direction.class)), Direction.values());
        back("writeEnumSet", StreamCodec.<RegistryFriendlyByteBuf, EnumSet<Direction>>of(
                (b, v) -> b.writeEnumSet(v, Direction.class), b -> b.readEnumSet(Direction.class)), EnumSet.noneOf(Direction.class), EnumSet.of(Direction.UP, Direction.EAST));
        back("writeVarIntArray", StreamCodec.<RegistryFriendlyByteBuf, int[]>of((b, v) -> b.writeVarIntArray(v), b -> b.readVarIntArray()), new int[0], new int[] {300, -1});
        back("writeOptional", StreamCodec.<RegistryFriendlyByteBuf, Optional<BlockPos>>of(
                (b, v) -> b.writeOptional(v, BlockPos.STREAM_CODEC), b -> b.readOptional(BlockPos.STREAM_CODEC)), Optional.empty(), Optional.of(new BlockPos(1, 2, 3)));
        back("writeNullable", StreamCodec.<FriendlyByteBuf, String>of(
                (b, v) -> b.writeNullable(v, ByteBufCodecs.STRING_UTF8), b -> b.readNullable(ByteBufCodecs.STRING_UTF8)), "中", null);
        back("writeUUID", StreamCodec.<RegistryFriendlyByteBuf, UUID>of((b, v) -> b.writeUUID(v), b -> b.readUUID()), new UUID(1, -2));
        back("writeIdentifier", StreamCodec.<RegistryFriendlyByteBuf, Identifier>of(
                (b, v) -> b.writeIdentifier(v), b -> b.readIdentifier()), Identifier.parse("rmc_test_payloads:x"));
    }
}
