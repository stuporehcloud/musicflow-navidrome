package com.musicflow.navidrome

import android.app.Application
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import coil.ImageLoader
import coil.ImageLoaderFactory
import coil.disk.DiskCache
import coil.memory.MemoryCache
import com.musicflow.navidrome.security.SecureCredentialStore
import okhttp3.OkHttpClient
import uniffi.navi_core.NaviCoreRuntime
import java.security.SecureRandom
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.TrustManager
import javax.net.ssl.X509TrustManager

class MusicFlowApp : Application(), ImageLoaderFactory {

    lateinit var core: NaviCoreRuntime
        private set

    lateinit var credentialStore: SecureCredentialStore
        private set

    override fun onCreate() {
        super.onCreate()
        System.loadLibrary("navi_core")
        core = NaviCoreRuntime(filesDir.absolutePath)
        credentialStore = SecureCredentialStore(this)
        registerConnectivityObserver()
    }

    /**
     * Event-driven OS connectivity listener (zero polling).
     * Automatically pauses/resumes `navi-core` downloads and 3-track prefetching
     * according to network availability and the user's "Wi-Fi Only" preference.
     */
    private fun registerConnectivityObserver() {
        val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager

        fun syncCurrentNetwork() {
            val active = cm.activeNetwork
            val caps = active?.let { cm.getNetworkCapabilities(it) }
            val online = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
            val wifi = caps?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true ||
                caps?.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) == true
            runCatching { core.setConnectivity(online, wifi) }
        }

        syncCurrentNetwork()

        cm.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) = syncCurrentNetwork()
            override fun onLost(network: Network) = syncCurrentNetwork()
            override fun onCapabilitiesChanged(network: Network, networkCapabilities: NetworkCapabilities) {
                val online = networkCapabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                val wifi = networkCapabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                    networkCapabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)
                runCatching { core.setConnectivity(online, wifi) }
            }
        })
    }

    override fun newImageLoader(): ImageLoader {
        val allowSelfSigned = runCatching {
            core.getSavedServerConfig()?.acceptInvalidCerts == true
        }.getOrDefault(false)

        val okHttpBuilder = OkHttpClient.Builder()
        if (allowSelfSigned) {
            val trustAll = arrayOf<TrustManager>(object : X509TrustManager {
                override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) {}
                override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {}
                override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
            })
            val sslCtx = SSLContext.getInstance("TLS").apply {
                init(null, trustAll, SecureRandom())
            }
            okHttpBuilder.sslSocketFactory(sslCtx.socketFactory, trustAll[0] as X509TrustManager)
            okHttpBuilder.hostnameVerifier { _, _ -> true }
        }

        return ImageLoader.Builder(this)
            .okHttpClient(okHttpBuilder.build())
            .crossfade(true)
            .memoryCache {
                MemoryCache.Builder(this)
                    .maxSizePercent(0.15)
                    .build()
            }
            .diskCache {
                DiskCache.Builder()
                    .directory(cacheDir.resolve("coil_covers"))
                    .maxSizeBytes(128L * 1024L * 1024L)
                    .build()
            }
            .build()
    }
}
