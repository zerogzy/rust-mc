package net.rmc;

import net.minecraft.util.RandomSource;
import rmc.bridge.Native;

/** 世界的随机数：数都从引擎取，别的类型由 nextInt、nextFloat 拼出来。 */
public final class GameRandom implements RandomSource {
    public static final GameRandom INSTANCE = new GameRandom();

    private GameRandom() {}

    private static long bits(int count) {
        long value = 0;
        for (int left = count; left > 0; ) {
            int take = Math.min(left, 16);
            value = value << take | Native.nextInt(1 << take);
            left -= take;
        }
        return value;
    }

    @Override
    public int nextInt() {
        return (int) bits(32);
    }

    @Override
    public int nextInt(int bound) {
        if (bound <= 0) {
            throw new IllegalArgumentException("Bound must be positive");
        }
        return Native.nextInt(bound);
    }

    @Override
    public long nextLong() {
        return bits(64);
    }

    @Override
    public boolean nextBoolean() {
        return Native.nextInt(2) != 0;
    }

    @Override
    public float nextFloat() {
        return Native.nextFloat();
    }

    @Override
    public double nextDouble() {
        return bits(53) * 0x1.0p-53;
    }

    @Override
    public double nextGaussian() {
        double u = 1.0 - this.nextDouble();
        return Math.sqrt(-2.0 * Math.log(u)) * Math.cos(2.0 * Math.PI * this.nextDouble());
    }
}
