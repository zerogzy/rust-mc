package rmc.bridge;

import java.util.LinkedHashMap;
import java.util.List;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.material.PushReaction;

/** 引擎里一个方块的定义，用来建它在 Java 这边的壳（design.md D6 第 4 条）。 */
public final class VanillaDef {
    private final BlockBehaviour.Properties properties;
    private final LinkedHashMap<String, List<String>> props = new LinkedHashMap<>();
    /** 从自己到基类的类名。 */
    final String[] chain;

    VanillaDef(int block) {
        String[] def = Native.blockDef(block);
        int[] ints = Native.blockInts(block);
        float[] nums = Native.blockNums(block);
        this.chain = def[1].split(">");
        for (int i = 8; i + 1 < def.length; i += 2) {
            this.props.put(def[i], List.of(def[i + 1].split(",")));
        }
        BlockBehaviour.Properties p = BlockBehaviour.Properties.of();
        p.setId(ResourceKey.create(Registries.BLOCK, Identifier.parse(def[0])));
        p.instrument = def[2];
        p.pushReaction = PushReaction.valueOf(def[3]);
        // 掉落声引擎没有，用踩的
        p.soundType = new SoundType(nums[5], nums[6], sound(def[4]), sound(def[5]), sound(def[6]), sound(def[7]), sound(def[5]));
        p.destroyTime = nums[0];
        p.explosionResistance = nums[1];
        p.friction = nums[2];
        p.speedFactor = nums[3];
        p.jumpFactor = nums[4];
        p.requiresCorrectToolForDrops = ints[2] != 0;
        p.canOcclude = ints[3] != 0;
        p.hasCollision = ints[4] != 0;
        p.isRandomlyTicking = ints[5] != 0;
        p.ignitedByLava = ints[6] != 0;
        p.replaceable = ints[8] != 0;
        int light = ints[7];
        p.lightEmission = state -> light;
        p.isAir = def[0].equals("minecraft:air");
        this.properties = p;
    }

    private static SoundEvent sound(String name) {
        return SoundEvent.createVariableRangeEvent(Identifier.parse(name.isEmpty() ? "intentionally_empty" : name));
    }

    public BlockBehaviour.Properties properties() {
        return this.properties;
    }

    /** 属性名 → 取值，都按引擎的顺序，第一个值是默认值。 */
    public LinkedHashMap<String, List<String>> props() {
        return this.props;
    }
}
