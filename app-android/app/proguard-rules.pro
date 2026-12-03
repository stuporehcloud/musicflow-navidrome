# Preserve JNA & UniFFI FFI bridges under R8 minification
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-dontwarn java.awt.**
-keep class uniffi.** { *; }
-keep interface uniffi.** { *; }

# Preserve direct JNI audio DSP entrypoint
-keep class com.musicflow.navidrome.player.NaviRustEq { *; }
