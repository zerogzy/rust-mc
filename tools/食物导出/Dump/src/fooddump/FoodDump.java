package fooddump;

import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import com.mojang.serialization.JsonOps;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.component.DataComponentMap;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BooleanProperty;
import net.minecraft.world.level.block.state.properties.IntegerProperty;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.server.ServerStartedEvent;

/**
 * 从零重写项目用：服务端起来后把几个食物模组的方块、物品、创造栏写成 food_facts.json，然后关服。
 * 字段同家具那次的 HorizonFactsProvider（tools\家具导出），另外加了物品组件（食物、堆叠、耐久……）。
 */
@Mod("fooddump")
public final class FoodDump {
    /** 导哪些命名空间：-Dfooddump.ns=a,b,c（不给就是六个食物模组）。科技模组那次也用它。 */
    static final Set<String> NS = System.getProperty("fooddump.ns") != null
        ? Set.of(System.getProperty("fooddump.ns").split(","))
        : Set.of("farmersdelight", "corn_delight", "kaleidoscope_cookery", "kaleidoscope_grilling", "kaleidoscope_tavern", "butchercraft");

    public FoodDump() {
        NeoForge.EVENT_BUS.addListener(ServerStartedEvent.class, e -> dump(e.getServer()));
    }

    static boolean ours(ResourceLocation id) {
        return NS.contains(id.getNamespace());
    }

    static void dump(MinecraftServer server) {
        try {
            RegistryAccess access = server.registryAccess();
            JsonObject root = new JsonObject();
            root.add("blocks", blocks());
            root.add("items", items(access));
            root.add("tabs", tabs(access));
            Path out = Path.of(System.getProperty("fooddump.out", "food_facts.json"));
            Files.writeString(out, new GsonBuilder().setPrettyPrinting().disableHtmlEscaping().create().toJson(root), StandardCharsets.UTF_8);
            System.out.println("FOODDUMP OK " + out.toAbsolutePath());
        } catch (Throwable t) {
            t.printStackTrace();
            System.out.println("FOODDUMP FAIL");
        }
        server.halt(false);
    }

    static Map<SoundType, String> soundBlocks() {
        Map<SoundType, String> map = new HashMap<>();
        for (Block block : BuiltInRegistries.BLOCK) {
            ResourceLocation id = BuiltInRegistries.BLOCK.getKey(block);
            if (id.getNamespace().equals("minecraft")) map.putIfAbsent(block.defaultBlockState().getSoundType(), id.toString());
        }
        return map;
    }

    static JsonArray boxes(VoxelShape shape) {
        JsonArray list = new JsonArray();
        for (AABB box : shape.toAabbs()) {
            JsonArray b = new JsonArray();
            b.add(box.minX); b.add(box.minY); b.add(box.minZ); b.add(box.maxX); b.add(box.maxY); b.add(box.maxZ);
            list.add(b);
        }
        return list;
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static String valueName(Property property, Comparable value) {
        return property.getName(value);
    }

    static JsonArray classes(Class<?> start) {
        JsonArray classes = new JsonArray();
        for (Class<?> c = start; c != null && c != Object.class; c = c.getSuperclass()) classes.add(c.getName());
        return classes;
    }

    static JsonArray blocks() {
        Map<SoundType, String> sounds = soundBlocks();
        JsonArray list = new JsonArray();
        for (Block block : BuiltInRegistries.BLOCK) {
            ResourceLocation id = BuiltInRegistries.BLOCK.getKey(block);
            if (!ours(id)) continue;
            BlockState def = block.defaultBlockState();
            JsonObject o = new JsonObject();
            o.addProperty("id", id.toString());
            o.add("classes", classes(block.getClass()));
            JsonArray interfaces = new JsonArray();
            for (Class<?> c = block.getClass(); c != null && c != Object.class; c = c.getSuperclass())
                for (Class<?> i : c.getInterfaces()) interfaces.add(i.getName());
            o.add("interfaces", interfaces);
            o.addProperty("destroy_time", block.defaultDestroyTime());
            o.addProperty("explosion_resistance", block.getExplosionResistance());
            o.addProperty("friction", block.getFriction());
            o.addProperty("speed_factor", block.getSpeedFactor());
            o.addProperty("jump_factor", block.getJumpFactor());
            o.addProperty("requires_tool", def.requiresCorrectToolForDrops());
            o.addProperty("sound", sounds.getOrDefault(def.getSoundType(), "?"));
            o.addProperty("map_color", def.getMapColor(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).id);
            o.addProperty("ignited_by_lava", def.ignitedByLava());
            o.addProperty("push_reaction", def.getPistonPushReaction().name());
            o.addProperty("instrument", def.instrument().getSerializedName());
            o.addProperty("replaceable", def.canBeReplaced());
            o.addProperty("offset", def.hasOffsetFunction());
            String be = "";
            for (var type : BuiltInRegistries.BLOCK_ENTITY_TYPE)
                if (type.isValid(def)) be = BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(type).toString();
            o.addProperty("block_entity", be);
            o.addProperty("item", block.asItem() != net.minecraft.world.item.Items.AIR ? BuiltInRegistries.ITEM.getKey(block.asItem()).toString() : "");
            JsonArray properties = new JsonArray();
            JsonObject defaults = new JsonObject();
            for (Property<?> p : block.getStateDefinition().getProperties()) {
                JsonObject po = new JsonObject();
                po.addProperty("name", p.getName());
                po.addProperty("type", p instanceof BooleanProperty ? "boolean" : p instanceof IntegerProperty ? "int" : "enum");
                JsonArray values = new JsonArray();
                for (Comparable<?> v : p.getPossibleValues()) values.add(valueName(p, v));
                po.add("values", values);
                properties.add(po);
                defaults.addProperty(p.getName(), valueName(p, def.getValue(p)));
            }
            o.add("properties", properties);
            o.add("default", defaults);
            JsonArray states = new JsonArray();
            for (BlockState state : block.getStateDefinition().getPossibleStates()) {
                JsonObject so = new JsonObject();
                JsonObject props = new JsonObject();
                for (Property<?> p : block.getStateDefinition().getProperties()) props.addProperty(p.getName(), valueName(p, state.getValue(p)));
                so.add("props", props);
                so.add("outline", boxes(state.getShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)));
                so.add("collision", boxes(state.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)));
                so.addProperty("light", state.getLightEmission());
                so.addProperty("occludes", state.canOcclude());
                so.addProperty("render", state.getRenderShape().name());
                so.addProperty("random_ticks", state.isRandomlyTicking());
                so.addProperty("signal_source", state.isSignalSource());
                states.add(so);
            }
            o.add("states", states);
            list.add(o);
        }
        return list;
    }

    static JsonElement components(RegistryAccess access, DataComponentMap map) {
        try {
            return DataComponentMap.CODEC.encodeStart(access.createSerializationContext(JsonOps.INSTANCE), map).getOrThrow();
        } catch (Throwable e) {
            return new JsonPrimitive("error: " + e.getMessage());
        }
    }

    static JsonArray items(RegistryAccess access) {
        JsonArray list = new JsonArray();
        for (Item item : BuiltInRegistries.ITEM) {
            ResourceLocation id = BuiltInRegistries.ITEM.getKey(item);
            if (!ours(id)) continue;
            JsonObject o = new JsonObject();
            o.addProperty("id", id.toString());
            o.add("classes", classes(item.getClass()));
            if (item instanceof BlockItem bi) o.addProperty("block", BuiltInRegistries.BLOCK.getKey(bi.getBlock()).toString());
            ItemStack stack = new ItemStack(item);
            o.add("components", components(access, stack.getComponents()));
            ItemStack rem = item.getCraftingRemainingItem(stack);
            if (!rem.isEmpty()) o.addProperty("remainder", BuiltInRegistries.ITEM.getKey(rem.getItem()).toString());
            list.add(o);
        }
        return list;
    }

    static JsonArray tabs(RegistryAccess access) {
        JsonArray list = new JsonArray();
        CreativeModeTab.ItemDisplayParameters params = new CreativeModeTab.ItemDisplayParameters(FeatureFlags.DEFAULT_FLAGS, false, access);
        for (CreativeModeTab tab : BuiltInRegistries.CREATIVE_MODE_TAB) {
            ResourceLocation id = BuiltInRegistries.CREATIVE_MODE_TAB.getKey(tab);
            if (!ours(id)) continue;
            try {
                tab.buildContents(params);
            } catch (Throwable t) {
                t.printStackTrace();
            }
            JsonObject o = new JsonObject();
            o.addProperty("id", id.toString());
            if (tab.getDisplayName().getContents() instanceof TranslatableContents t) o.addProperty("title", t.getKey());
            o.addProperty("icon", BuiltInRegistries.ITEM.getKey(tab.getIconItem().getItem()).toString());
            JsonArray items = new JsonArray();
            for (ItemStack stack : tab.getDisplayItems()) {
                JsonObject s = new JsonObject();
                s.addProperty("id", BuiltInRegistries.ITEM.getKey(stack.getItem()).toString());
                if (!stack.getComponentsPatch().isEmpty()) s.add("patch", components(access, stack.getComponents()));
                items.add(s);
            }
            o.add("items", items);
            list.add(o);
        }
        return list;
    }
}
