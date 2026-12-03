package com.musicflow.navidrome.player

import java.nio.ByteBuffer

/**
 * Direct zero-copy JNI bridge to `navi-core`'s 10-band biquad DSP equalizer (`src/ffi/mod.rs`).
 * Operates directly on Media3's native direct `ByteBuffer` without heap allocations or GC pressure.
 */
object NaviRustEq {
    init {
        System.loadLibrary("navi_core")
    }

    @JvmStatic
    external fun nativeConfigureStream(sampleRate: Int)

    @JvmStatic
    external fun nativeResetState()

    @JvmStatic
    external fun nativeProcessDirectPcm16(
        directBuf: ByteBuffer,
        offsetBytes: Int,
        lenBytes: Int,
        channels: Int
    )

    @JvmStatic
    external fun nativeProcessDirectPcmFloat(
        directBuf: ByteBuffer,
        offsetBytes: Int,
        lenBytes: Int,
        channels: Int
    )
}
