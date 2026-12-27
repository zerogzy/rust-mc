package net.minecraft.network;

import io.netty.buffer.ByteBuf;

public class VarLong {
    private static final int MAX_VARLONG_SIZE = 10;

    public static int getByteSize(long value) {
        for (int i = 1; i < MAX_VARLONG_SIZE; i++) {
            if ((value & -1L << i * 7) == 0L) {
                return i;
            }
        }
        return MAX_VARLONG_SIZE;
    }

    public static boolean hasContinuationBit(byte in) {
        return (in & 128) == 128;
    }

    public static long read(ByteBuf input) {
        long out = 0L;
        int bytes = 0;
        byte in;
        do {
            in = input.readByte();
            out |= (long) (in & 127) << bytes++ * 7;
            if (bytes > MAX_VARLONG_SIZE) {
                throw new RuntimeException("VarLong too big");
            }
        } while (hasContinuationBit(in));
        return out;
    }

    public static ByteBuf write(ByteBuf output, long value) {
        while ((value & -128L) != 0L) {
            output.writeByte((int) (value & 127L) | 128);
            value >>>= 7;
        }
        output.writeByte((int) value);
        return output;
    }
}
