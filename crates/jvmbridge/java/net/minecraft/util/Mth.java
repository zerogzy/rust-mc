package net.minecraft.util;

/**
 * 原版 26.3 的数学工具，只有常用的一部分，每个方法的算法照原版逐字写。
 * sin、cos 和原版一样查 65536 项的表（表里是 float），不是 Math.sin：模组的动画拿它算角度，要和原版逐位一致。
 */
public class Mth {
    public static final float PI = (float) Math.PI;
    public static final float HALF_PI = (float) (Math.PI / 2);
    public static final float TWO_PI = (float) (Math.PI * 2);
    public static final float DEG_TO_RAD = (float) (Math.PI / 180.0);
    public static final float RAD_TO_DEG = 180.0F / (float) Math.PI;
    public static final float EPSILON = 1.0E-5F;
    public static final float SQRT_OF_TWO = sqrt(2.0F);
    private static final float[] SIN = new float[65536];

    static {
        for (int i = 0; i < SIN.length; i++) {
            SIN[i] = (float) Math.sin(i / 10430.378350470453);
        }
    }

    public static float sin(double i) {
        return SIN[(int) ((long) (i * 10430.378350470453) & 65535L)];
    }

    public static float cos(double i) {
        return SIN[(int) ((long) (i * 10430.378350470453 + 16384.0) & 65535L)];
    }

    public static float sqrt(float x) {
        return (float) Math.sqrt(x);
    }

    public static int floor(float v) {
        return (int) Math.floor(v);
    }

    public static int floor(double v) {
        return (int) Math.floor(v);
    }

    public static long lfloor(double v) {
        return (long) Math.floor(v);
    }

    public static float abs(float v) {
        return Math.abs(v);
    }

    public static int abs(int v) {
        return Math.abs(v);
    }

    public static int ceil(float v) {
        return (int) Math.ceil(v);
    }

    public static int ceil(double v) {
        return (int) Math.ceil(v);
    }

    public static int clamp(int value, int min, int max) {
        return Math.min(Math.max(value, min), max);
    }

    public static long clamp(long value, long min, long max) {
        return Math.min(Math.max(value, min), max);
    }

    public static float clamp(float value, float min, float max) {
        return value < min ? min : Math.min(value, max);
    }

    public static double clamp(double value, double min, double max) {
        return value < min ? min : Math.min(value, max);
    }

    public static double clampedLerp(double factor, double min, double max) {
        if (factor < 0.0) {
            return min;
        } else {
            return factor > 1.0 ? max : lerp(factor, min, max);
        }
    }

    public static float clampedLerp(float factor, float min, float max) {
        if (factor < 0.0F) {
            return min;
        } else {
            return factor > 1.0F ? max : lerp(factor, min, max);
        }
    }

    public static int floorDiv(int a, int b) {
        return Math.floorDiv(a, b);
    }

    public static int nextInt(RandomSource random, int minInclusive, int maxInclusive) {
        return minInclusive >= maxInclusive ? minInclusive : random.nextInt(maxInclusive - minInclusive + 1) + minInclusive;
    }

    public static float nextFloat(RandomSource random, float min, float max) {
        return min >= max ? min : random.nextFloat() * (max - min) + min;
    }

    public static boolean equal(float a, float b) {
        return Math.abs(b - a) < 1.0E-5F;
    }

    public static boolean equal(double a, double b) {
        return Math.abs(b - a) < 1.0E-5F;
    }

    public static float wrapDegrees(float angle) {
        float normalizedAngle = angle % 360.0F;
        if (normalizedAngle >= 180.0F) {
            normalizedAngle -= 360.0F;
        }

        if (normalizedAngle < -180.0F) {
            normalizedAngle += 360.0F;
        }

        return normalizedAngle;
    }

    public static int lerpInt(float alpha1, int p0, int p1) {
        return p0 + floor(alpha1 * (p1 - p0));
    }

    public static float lerp(float alpha1, float p0, float p1) {
        return p0 + alpha1 * (p1 - p0);
    }

    public static double lerp(double alpha1, double p0, double p1) {
        return p0 + alpha1 * (p1 - p0);
    }

    public static int randomBetweenInclusive(RandomSource random, int min, int maxInclusive) {
        return random.nextInt(maxInclusive - min + 1) + min;
    }

    public static float randomBetween(RandomSource random, float min, float maxExclusive) {
        return random.nextFloat() * (maxExclusive - min) + min;
    }
}
