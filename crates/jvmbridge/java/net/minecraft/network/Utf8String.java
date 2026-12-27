package net.minecraft.network;

import io.netty.buffer.ByteBuf;
import io.netty.handler.codec.DecoderException;
import io.netty.handler.codec.EncoderException;
import java.nio.charset.StandardCharsets;

public class Utf8String {
    /** ByteBufUtil.utf8MaxBytes：一个 char 最多三个字节。 */
    private static final int MAX_BYTES_PER_CHAR = 3;

    public static String read(ByteBuf input, int maxLength) {
        int maxEncodedLength = maxLength * MAX_BYTES_PER_CHAR;
        int length = VarInt.read(input);
        if (length > maxEncodedLength) {
            throw new DecoderException("The received encoded string buffer length is longer than maximum allowed (" + length + " > " + maxEncodedLength + ")");
        }
        if (length < 0) {
            throw new DecoderException("The received encoded string buffer length is less than zero! Weird string!");
        }
        if (length > input.readableBytes()) {
            throw new DecoderException("Not enough bytes in buffer, expected " + length + ", but got " + input.readableBytes());
        }
        String result = input.toString(input.readerIndex(), length, StandardCharsets.UTF_8);
        input.skipBytes(length);
        if (result.length() > maxLength) {
            throw new DecoderException("The received string length is longer than maximum allowed (" + result.length() + " > " + maxLength + ")");
        }
        return result;
    }

    public static void write(ByteBuf output, CharSequence value, int maxLength) {
        if (value.length() > maxLength) {
            throw new EncoderException("String too big (was " + value.length() + " characters, max " + maxLength + ")");
        }
        byte[] bytes = value.toString().getBytes(StandardCharsets.UTF_8);
        VarInt.write(output, bytes.length);
        output.writeBytes(bytes);
    }
}
