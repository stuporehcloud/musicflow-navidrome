package com.musicflow.navidrome.player

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor.AudioFormat
import androidx.media3.common.audio.AudioProcessor.UnhandledAudioFormatException
import androidx.media3.common.audio.BaseAudioProcessor
import androidx.media3.common.util.UnstableApi
import java.nio.ByteBuffer

/**
 * Custom Media3 `AudioProcessor` that passes decoded PCM frames through `navi-core`'s
 * 64-bit internal biquad 10-band equalizer, ensuring identical acoustic behavior on Android and Windows.
 */
@OptIn(UnstableApi::class)
class NaviRustEqAudioProcessor : BaseAudioProcessor() {

    override fun onConfigure(inputAudioFormat: AudioFormat): AudioFormat {
        if (inputAudioFormat.encoding != C.ENCODING_PCM_16BIT &&
            inputAudioFormat.encoding != C.ENCODING_PCM_FLOAT
        ) {
            throw UnhandledAudioFormatException(inputAudioFormat)
        }
        if (inputAudioFormat.channelCount !in 1..8) {
            throw UnhandledAudioFormatException(inputAudioFormat)
        }
        NaviRustEq.nativeConfigureStream(inputAudioFormat.sampleRate)
        return inputAudioFormat
    }

    override fun queueInput(inputBuffer: ByteBuffer) {
        val remaining = inputBuffer.remaining()
        if (remaining == 0) return

        val outBuf = replaceOutputBuffer(remaining)
        outBuf.put(inputBuffer)
        outBuf.flip()

        if (outBuf.isDirect) {
            val channels = inputAudioFormat.channelCount
            when (inputAudioFormat.encoding) {
                C.ENCODING_PCM_16BIT ->
                    NaviRustEq.nativeProcessDirectPcm16(outBuf, 0, remaining, channels)
                C.ENCODING_PCM_FLOAT ->
                    NaviRustEq.nativeProcessDirectPcmFloat(outBuf, 0, remaining, channels)
            }
        }
    }

    override fun onFlush() {
        NaviRustEq.nativeResetState()
    }

    override fun onReset() {
        NaviRustEq.nativeResetState()
    }
}
