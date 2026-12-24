package net.minecraft.util;

public interface RandomSource {
    int nextInt();

    int nextInt(int bound);

    long nextLong();

    boolean nextBoolean();

    float nextFloat();

    double nextDouble();

    double nextGaussian();

    default int nextIntBetweenInclusive(int min, int maxInclusive) {
        return min + this.nextInt(maxInclusive - min + 1);
    }

    default int nextInt(int origin, int bound) {
        if (origin >= bound) {
            throw new IllegalArgumentException("bound - origin is non positive");
        }
        return origin + this.nextInt(bound - origin);
    }

    default double triangle(double mean, double spread) {
        double first = this.nextDouble();
        return mean + spread * (first - this.nextDouble());
    }
}
