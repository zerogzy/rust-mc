// 导出原版按固定种子掷出来的战利品（openspec 变更 commands-items，tasks 3.2）。用法见 战利品.sh
// 每行用制表符分开：
//   roll <表> <方块，没有写 -> <工具，没有写 -> <种子> <SNBT：掷出来的物品>       LootTable.getRandomItems
//   fill <表> - - <种子> <SNBT：27 格箱子里的东西，带 Slot>                       LootTable.fill
// 不建世界：ServerLevel、服务器是跳过构造函数的空壳，只答注册表和配方；用到别的（地图、结构、群系）的表会抛异常，
// 列在标准输出里，不写进文件。
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.function.Function;
import com.mojang.serialization.Lifecycle;
import net.minecraft.SharedConstants;
import net.minecraft.commands.Commands;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.resources.*;
import net.minecraft.server.*;
import net.minecraft.server.dedicated.DedicatedServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.packs.repository.*;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.util.Util;
import net.minecraft.util.context.ContextKeySet;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.SimpleContainer;
import net.minecraft.world.flag.*;
import net.minecraft.world.item.*;
import net.minecraft.world.item.crafting.RecipeManager;
import net.minecraft.world.item.enchantment.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.dimension.LevelStem;
import net.minecraft.world.level.storage.loot.*;
import net.minecraft.world.level.storage.loot.parameters.LootContextParams;
import net.minecraft.world.phys.Vec3;

public class LootDump {
    static ReloadableServerResources managers;
    static HolderLookup.Provider lookup;
    static RegistryAccess registries;

    static class Server extends DedicatedServer {
        Server() { super(null, null, null, null, null, null, null, null, null, null); }
        @Override public ReloadableServerRegistries.Holder reloadableRegistries() { return managers.fullRegistries(); }
    }

    static class World extends ServerLevel {
        static MinecraftServer shell;
        World() { super(null, null, null, null, null, null, false, 0L, null, false); }
        @Override public MinecraftServer getServer() { return shell; }
        @Override public RegistryAccess registryAccess() { return registries; }
        @Override public RecipeManager recipeAccess() { return managers.getRecipeManager(); }
        @Override public FeatureFlagSet enabledFeatures() { return FeatureFlags.VANILLA_SET; }
    }

    @SuppressWarnings("unchecked")
    static <T> T shell(Class<T> c) throws Exception {
        Field f = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        f.setAccessible(true);
        return (T) ((sun.misc.Unsafe) f.get(null)).allocateInstance(c);
    }

    static ItemStack tool(String name) {
        ItemStack s = new ItemStack(Items.DIAMOND_PICKAXE);
        var all = registries.lookupOrThrow(Registries.ENCHANTMENT);
        if (name.equals("silk")) s.enchant(all.getOrThrow(Enchantments.SILK_TOUCH), 1);
        if (name.equals("fortune")) s.enchant(all.getOrThrow(Enchantments.FORTUNE), 3);
        return name.equals("hand") ? ItemStack.EMPTY : s;
    }

    static class Local extends DifficultyInstance {
        final float k;
        Local(float k) { super(Difficulty.HARD, 0L, 0L, 0.0F); this.k = k; }
        @Override public float getSpecialMultiplier() { return k; }
    }

    // 生物生成时的装备照 minecraft:mob_spawn_equipment 附魔（EnchantmentHelper.enchantItemFromProvider）。每行：
    //   <物品> <区域难度的系数> <种子> <附魔=等级，逗号分开，按 id 排；没有写 ->
    static String spawnEnchants() {
        List<String> items = new ArrayList<>(List.of("bow", "iron_sword", "iron_spear", "iron_shovel"));
        for (String m : new String[] {"leather", "copper", "golden", "chainmail", "iron", "diamond"})
            for (String p : new String[] {"helmet", "chestplate", "leggings", "boots"}) items.add(m + "_" + p);
        StringBuilder out = new StringBuilder();
        for (String item : items) for (float k : new float[] {0.0F, 0.3F, 0.5F, 0.77F, 1.0F}) for (long seed = 1; seed <= 12; seed++) {
            Item kind = BuiltInRegistries.ITEM.getOptional(Identifier.parse(item)).orElseThrow();
            ItemStack s = new ItemStack(kind);
            EnchantmentHelper.enchantItemFromProvider(s, registries, net.minecraft.world.item.enchantment.providers.VanillaEnchantmentProviders.MOB_SPAWN_EQUIPMENT,
                new Local(k), net.minecraft.util.RandomSource.create(seed));
            TreeSet<String> have = new TreeSet<>();
            for (var e : s.getEnchantments().entrySet()) have.add(e.getKey().unwrapKey().orElseThrow().identifier() + "=" + e.getIntValue());
            out.append("minecraft:").append(item).append('\t').append(k).append('\t').append(seed).append('\t').append(have.isEmpty() ? "-" : String.join(",", have)).append('\n');
        }
        return out.toString();
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PackRepository packs = ServerPacksSource.createVanillaTrustedRepository();
        packs.reload();
        var config = new WorldDataConfiguration(new DataPackConfig(List.of("vanilla"), List.of()), FeatureFlags.VANILLA_SET);
        var init = new WorldLoader.InitConfig(new WorldLoader.PackConfig(packs, config, false, true), Commands.CommandSelection.DEDICATED, LevelBasedPermissionSet.OWNER);
        Util.blockUntilDone(main -> WorldLoader.load(init,
            context -> {
                Registry<LevelStem> none = new MappedRegistry<>(Registries.LEVEL_STEM, Lifecycle.stable()).freeze();
                return new WorldLoader.DataLoadOutput<>(0, new RegistryAccess.ImmutableRegistryAccess(List.of(none)).freeze());
            },
            (resources, m, layers, cookie) -> {
                managers = m;
                registries = layers.compositeAccess();
                return 0;
            },
            Util.backgroundExecutor(), main)).get();
        lookup = managers.fullRegistries().lookup();
        World.shell = shell(Server.class);
        World level = shell(World.class);
        ContextKeySet keys = new ContextKeySet.Builder().optional(LootContextParams.ORIGIN).optional(LootContextParams.BLOCK_STATE).optional(LootContextParams.TOOL).build();
        var ops = registries.createSerializationContext(NbtOps.INSTANCE);

        StringBuilder out = new StringBuilder();
        int lines = 0;
        TreeMap<String, String> skipped = new TreeMap<>();
        List<Holder.Reference<LootTable>> tables = lookup.lookupOrThrow(Registries.LOOT_TABLE).listElements()
            .sorted(Comparator.comparing(h -> h.key().identifier().toString())).toList();
        for (var h : tables) {
            Identifier id = h.key().identifier();
            LootTable table = h.value();
            Block block = null;
            if (id.getPath().startsWith("blocks/")) {
                Identifier name = Identifier.parse(id.getNamespace() + ":" + id.getPath().substring("blocks/".length()));
                block = BuiltInRegistries.BLOCK.getOptional(name).orElse(null);
                if (block == null) { skipped.put(id.toString(), "没有这种方块"); continue; }
            }
            StringBuilder mine = new StringBuilder();
            int n = 0;
            try {
                for (String tool : block == null ? new String[] {"-"} : new String[] {"hand", "silk", "fortune"}) {
                    for (long seed = 1; seed <= (block == null ? 6 : 2); seed++) {
                        LootParams.Builder b = new LootParams.Builder(level).withParameter(LootContextParams.ORIGIN, new Vec3(0.5, 64.5, 0.5));
                        if (block != null) b.withParameter(LootContextParams.BLOCK_STATE, block.defaultBlockState()).withParameter(LootContextParams.TOOL, tool(tool));
                        ListTag list = new ListTag();
                        for (ItemStack s : table.getRandomItems(b.create(keys), seed)) if (!s.isEmpty()) list.add(ItemStack.CODEC.encodeStart(ops, s).getOrThrow());
                        mine.append("roll\t").append(id).append('\t').append(block == null ? "-" : BuiltInRegistries.BLOCK.getKey(block)).append('\t').append(tool)
                            .append('\t').append(seed).append('\t').append(list).append('\n');
                        n++;
                    }
                }
                if (id.getPath().startsWith("chests/")) {
                    for (long seed = 1; seed <= 3; seed++) {
                        SimpleContainer c = new SimpleContainer(27);
                        table.fill(c, new LootParams.Builder(level).withParameter(LootContextParams.ORIGIN, new Vec3(0.5, 64.5, 0.5)).create(keys), seed);
                        ListTag list = new ListTag();
                        for (int i = 0; i < 27; i++) {
                            if (c.getItem(i).isEmpty()) continue;
                            CompoundTag t = (CompoundTag) ItemStack.CODEC.encodeStart(ops, c.getItem(i)).getOrThrow();
                            t.putByte("Slot", (byte) i);
                            list.add(t);
                        }
                        mine.append("fill\t").append(id).append("\t-\t-\t").append(seed).append('\t').append(list).append('\n');
                        n++;
                    }
                }
            } catch (Exception e) {
                skipped.put(id.toString(), e.toString());
                continue;
            }
            out.append(mine);
            lines += n;
        }
        for (var s : skipped.entrySet()) System.out.println("跳过 " + s.getKey() + "：" + s.getValue());
        if (tables.size() < 1400 || skipped.size() > 20) {
            System.err.println("只有 " + tables.size() + " 张表、跳过 " + skipped.size() + " 张，和 26.3 对不上，不写");
            System.exit(1);
        }
        String spawned = spawnEnchants();
        if (spawned.lines().filter(l -> !l.endsWith("\t-")).count() < 1000) {
            System.err.println("生成时的附魔几乎都是空的，不写");
            System.exit(1);
        }
        Files.write(Path.of(a[1]), spawned.getBytes(StandardCharsets.UTF_8));
        Files.write(Path.of(a[0]), out.toString().getBytes(StandardCharsets.UTF_8));
        System.out.println(tables.size() + " 张表，写了 " + lines + " 行，跳过 " + skipped.size() + " 张");
        System.exit(0);
    }
}
