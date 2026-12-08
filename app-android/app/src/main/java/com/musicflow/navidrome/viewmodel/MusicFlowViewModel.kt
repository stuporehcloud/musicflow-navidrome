package com.musicflow.navidrome.viewmodel

import android.app.Application
import android.content.ComponentName
import android.net.Uri
import androidx.core.content.ContextCompat
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import com.musicflow.navidrome.MusicFlowApp
import com.musicflow.navidrome.download.OfflineDownloadForegroundService
import com.musicflow.navidrome.player.MusicFlowPlaybackService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.navi_core.Album
import uniffi.navi_core.AlbumListType
import uniffi.navi_core.AppLanguage
import uniffi.navi_core.AppSettings
import uniffi.navi_core.Artist
import uniffi.navi_core.AudioQualityPreset
import uniffi.navi_core.BridgeJobStatus
import uniffi.navi_core.DownloadItem
import uniffi.navi_core.EqPreset
import uniffi.navi_core.EqSettings
import uniffi.navi_core.GenreItem
import uniffi.navi_core.NaviException
import uniffi.navi_core.OnlineTrack
import uniffi.navi_core.PlaybackSourceKind
import uniffi.navi_core.PlaylistSummary
import uniffi.navi_core.RepeatMode
import uniffi.navi_core.ServerConfig
import uniffi.navi_core.StorageStats
import uniffi.navi_core.ThemeVariant
import uniffi.navi_core.Track
import uniffi.navi_core.TrackLyrics
import uniffi.navi_core.WishlistItem
import java.io.File

data class CollectionDetailState(
    val title: String,
    val subtitle: String,
    val badge: String,
    val coverId: String?,
    val tracks: List<Track>
)

data class MobileUiState(
    val loggedIn: Boolean = false,
    val serverUrl: String = "http://10.0.2.2:4533",
    val username: String = "",
    val acceptInvalidCerts: Boolean = false,
    val statusMessage: String = "",
    val statusIsError: Boolean = false,
    val busy: Boolean = false,
    val isOnline: Boolean = true,
    val latencyMs: Long = 0L,

    // Settings & Theme
    val settings: AppSettings = AppSettings(
        streamQuality = AudioQualityPreset.LOSSLESS_ORIGINAL,
        downloadQuality = AudioQualityPreset.LOSSLESS_ORIGINAL,
        downloadOriginalFile = true,
        cacheLimitMb = 2048uL,
        downloadDir = "",
        wifiOnly = false,
        replayGain = true,
        prefetchEnabled = true,
        crossfadeSecs = 0u,
        theme = ThemeVariant.CYBER_GLASS,
        language = AppLanguage.ITALIAN
    ),

    // Home & Library Data
    val quickTracks: List<Track> = emptyList(),
    val recentAlbums: List<Album> = emptyList(),
    val newestAlbums: List<Album> = emptyList(),
    val allAlbums: List<Album> = emptyList(),
    val artists: List<Artist> = emptyList(),
    val playlists: List<PlaylistSummary> = emptyList(),
    val allTracks: List<Track> = emptyList(),
    val starredTracks: List<Track> = emptyList(),
    val genres: List<GenreItem> = emptyList(),
    val activeCollection: CollectionDetailState? = null,

    // Search
    val searchQuery: String = "",
    val recentSearches: List<String> = emptyList(),
    val searchAlbums: List<Album> = emptyList(),
    val searchTracks: List<Track> = emptyList(),
    val onlineSearchTracks: List<OnlineTrack> = emptyList(),
    val onlineSearching: Boolean = false,
    val onlineSearchError: String? = null,
    val onlineTrackErrors: Map<String, String> = emptyMap(),

    // Player, Queue & Lyrics
    val queue: List<Track> = emptyList(),
    val currentIndex: Int = -1,
    val isPlaying: Boolean = false,
    val shuffleOn: Boolean = false,
    val repeatMode: RepeatMode = RepeatMode.OFF,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val currentLyrics: TrackLyrics? = null,
    val offlineTrackIds: Set<String> = emptySet(),

    // Equalizer
    val eqSettings: EqSettings = EqSettings(
        enabled = false,
        preampDb = 0f,
        gainsDb = List(10) { 0f },
        activePresetId = "flat"
    ),
    val eqPresets: List<EqPreset> = emptyList(),

    // Downloads & Wishlist
    val downloads: List<DownloadItem> = emptyList(),
    val storageStats: StorageStats? = null,
    val wishlist: List<WishlistItem> = emptyList()
)

class MusicFlowViewModel(application: Application) : AndroidViewModel(application) {

    private val app = application as MusicFlowApp
    private val core get() = app.core
    private val creds get() = app.credentialStore

    private val _state = MutableStateFlow(MobileUiState())
    val state: StateFlow<MobileUiState> = _state.asStateFlow()

    private var controllerFuture: ListenableFuture<MediaController>? = null
    private var mediaController: MediaController? = null
    private var originalQueue: List<Track> = emptyList()
    private var scrobbledCurrent = false
    private var progressTickerJob: Job? = null
    private var onlineSearchJob: Job? = null
    private val onlinePollJobs = mutableMapOf<String, Job>()
    private val onlineMatchedTracks = java.util.concurrent.ConcurrentHashMap<String, Track>()

    init {
        connectMediaSession()
        bootstrapFromStorage()
    }

    private fun connectMediaSession() {
        val token = SessionToken(app, ComponentName(app, MusicFlowPlaybackService::class.java))
        val future = MediaController.Builder(app, token).buildAsync()
        controllerFuture = future
        future.addListener({
            val ctrl = runCatching { future.get() }.getOrNull() ?: return@addListener
            mediaController = ctrl
            ctrl.addListener(object : Player.Listener {
                override fun onIsPlayingChanged(isPlaying: Boolean) {
                    _state.update { it.copy(isPlaying = isPlaying) }
                    if (isPlaying) startProgressTicker() else stopProgressTicker()
                }

                override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                    val newIdx = ctrl.currentMediaItemIndex
                    val q = _state.value.queue
                    if (newIdx in q.indices) {
                        scrobbledCurrent = false
                        _state.update {
                            it.copy(
                                currentIndex = newIdx,
                                positionMs = 0L,
                                durationMs = (q[newIdx].durationSecs.toLong() * 1000L)
                            )
                        }
                        onActiveTrackChanged(q[newIdx], newIdx)
                    }
                }
            })
        }, ContextCompat.getMainExecutor(app))
    }

    /**
     * Progress ticker runs ONLY while `isPlaying == true` (0 wakeups when paused or idle!).
     */
    private fun startProgressTicker() {
        if (progressTickerJob?.isActive == true) return
        progressTickerJob = viewModelScope.launch {
            while (isActive) {
                val ctrl = mediaController
                if (ctrl != null && ctrl.isPlaying) {
                    val pos = ctrl.currentPosition.coerceAtLeast(0L)
                    val dur = ctrl.duration.takeIf { it > 0L } ?: _state.value.durationMs
                    _state.update { it.copy(positionMs = pos, durationMs = dur) }

                    val curTrack = _state.value.queue.getOrNull(_state.value.currentIndex)
                    if (!scrobbledCurrent && curTrack != null && dur >= 30_000L &&
                        (pos >= dur / 2L || pos >= 240_000L)
                    ) {
                        scrobbledCurrent = true
                        val tid = curTrack.id
                        launch(Dispatchers.IO) { runCatching { core.scrobble(tid, true) } }
                    }
                }
                delay(500)
            }
        }
    }

    private fun stopProgressTicker() {
        progressTickerJob?.cancel()
        progressTickerJob = null
    }

    private fun bootstrapFromStorage() {
        viewModelScope.launch(Dispatchers.IO) {
            val savedSettings = runCatching { core.getAppSettings() }.getOrNull()
            val eqSet = runCatching { core.getEqSettings() }.getOrNull()
            val presets = runCatching { core.getEqPresets() }.getOrDefault(emptyList())
            val savedCfg = runCatching { core.getSavedServerConfig() }.getOrNull()
            val savedPass = creds.loadPassword()

            var restored = false
            if (savedCfg != null && !savedPass.isNullOrEmpty()) {
                restored = runCatching { core.restoreSession(savedPass) }.getOrDefault(false)
            }

            _state.update { st ->
                st.copy(
                    loggedIn = restored,
                    serverUrl = savedCfg?.baseUrl ?: st.serverUrl,
                    username = savedCfg?.username ?: "",
                    acceptInvalidCerts = savedCfg?.acceptInvalidCerts ?: false,
                    settings = savedSettings ?: st.settings,
                    eqSettings = eqSet ?: st.eqSettings,
                    eqPresets = presets
                )
            }

            if (restored) {
                refreshAllLibrary()
            }
        }
    }

    fun testConnection(url: String, user: String, passInput: String, allowSelfSigned: Boolean) {
        viewModelScope.launch {
            _state.update { it.copy(busy = true, statusMessage = "Verifica connessione...", statusIsError = false) }
            val pass = passInput.ifEmpty { creds.loadPassword().orEmpty() }
            val cfg = ServerConfig(url.trim(), user.trim(), allowSelfSigned)
            val res = withContext(Dispatchers.IO) {
                runCatching { core.testConnection(cfg, pass) }
            }
            res.fold(
                onSuccess = { info ->
                    _state.update {
                        it.copy(
                            busy = false,
                            statusIsError = false,
                            latencyMs = info.latencyMs.toLong(),
                            statusMessage = "Online • ${info.serverVersion ?: info.apiVersion} • ${info.latencyMs}ms"
                        )
                    }
                },
                onFailure = { err ->
                    _state.update {
                        it.copy(
                            busy = false,
                            statusIsError = true,
                            statusMessage = err.localizedMessage ?: "Errore di connessione"
                        )
                    }
                }
            )
        }
    }

    fun saveAndConnect(url: String, user: String, passInput: String, allowSelfSigned: Boolean) {
        viewModelScope.launch {
            _state.update { it.copy(busy = true, statusMessage = "", statusIsError = false) }
            val pass = passInput.ifEmpty { creds.loadPassword().orEmpty() }
            val cfg = ServerConfig(url.trim(), user.trim(), allowSelfSigned)
            val res = withContext(Dispatchers.IO) {
                runCatching { core.connectAndSave(cfg, pass) }
            }
            res.fold(
                onSuccess = { info ->
                    coverUrlCache.clear()
                    if (passInput.isNotEmpty()) creds.savePassword(passInput)
                    _state.update {
                        it.copy(
                            busy = false,
                            loggedIn = true,
                            serverUrl = cfg.baseUrl,
                            username = cfg.username,
                            acceptInvalidCerts = cfg.acceptInvalidCerts,
                            latencyMs = info.latencyMs.toLong(),
                            statusIsError = false,
                            statusMessage = "Salvato • ${info.latencyMs}ms"
                        )
                    }
                    refreshAllLibrary()
                },
                onFailure = { err ->
                    _state.update {
                        it.copy(
                            busy = false,
                            statusIsError = true,
                            statusMessage = err.localizedMessage ?: "Autenticazione fallita"
                        )
                    }
                }
            )
        }
    }

    fun logout() {
        mediaController?.stop()
        creds.clearPassword()
        coverUrlCache.clear()
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.logout() }
            _state.update { it.copy(loggedIn = false, statusMessage = "") }
        }
    }

    fun refreshAllLibrary() {
        viewModelScope.launch(Dispatchers.IO) {
            val online = core.isEffectivelyOnline()
            val quick = runCatching { core.getRandomSongs(6u, null) }.getOrDefault(emptyList())
            val recent = runCatching { core.getAlbumList(AlbumListType.RECENT, 10u, 0u, null) }.getOrDefault(emptyList())
            val newest = runCatching { core.getAlbumList(AlbumListType.NEWEST, 12u, 0u, null) }.getOrDefault(emptyList())
            val allAlb = runCatching { core.getAlbumList(AlbumListType.ALPHABETICAL_BY_NAME, 60u, 0u, null) }.getOrDefault(emptyList())
            val artists = runCatching { core.getArtists() }.getOrDefault(emptyList())
            val pls = runCatching { core.getPlaylists() }.getOrDefault(emptyList())
            val songs = runCatching { core.getSongs(200u) }.getOrDefault(emptyList())
            val starred = runCatching { core.getStarred().songs }.getOrDefault(emptyList())
            val genres = runCatching { core.getGenres() }.getOrDefault(emptyList())
            val recSearches = runCatching { core.getRecentSearches() }.getOrDefault(emptyList())
            val dls = runCatching { core.listDownloads() }.getOrDefault(emptyList())
            val stats = runCatching { core.getStorageStats() }.getOrNull()
            val wish = runCatching { core.listWishlist() }.getOrDefault(emptyList())
            val offlineIds = runCatching { core.listOfflineTracks().map { it.id }.toSet() }.getOrDefault(emptySet())

            _state.update {
                it.copy(
                    isOnline = online,
                    quickTracks = quick,
                    recentAlbums = recent,
                    newestAlbums = newest,
                    allAlbums = allAlb,
                    artists = artists,
                    playlists = pls,
                    allTracks = songs,
                    starredTracks = starred,
                    genres = genres,
                    recentSearches = recSearches,
                    downloads = dls,
                    storageStats = stats,
                    wishlist = wish,
                    offlineTrackIds = offlineIds
                )
            }
        }
    }

    private val coverUrlCache = java.util.concurrent.ConcurrentHashMap<String, String>()

    fun coverUrlFor(coverId: String?, sizePx: Int = 300): String? {
        if (coverId.isNullOrBlank()) return null
        val key = "${coverId}_$sizePx"
        val cached = coverUrlCache.getOrPut(key) {
            runCatching { core.getCoverUrl(coverId, sizePx.toUInt()) }.getOrNull().orEmpty()
        }
        return cached.ifEmpty { null }
    }

    fun qualityBadge(track: Track): String {
        val sr = track.samplingRate?.toInt() ?: 0
        if (sr >= 88200) return "HI-RES"
        val bd = track.bitDepth?.toInt() ?: 0
        if (bd >= 24) return "24-BIT"
        val ext = track.suffix?.uppercase().orEmpty()
        if (ext == "FLAC" || ext == "WAV" || ext == "ALAC") return ext
        val br = track.bitRate?.toInt() ?: 0
        return if (br > 0) "${br}k" else ext.ifEmpty { "AUDIO" }
    }

    // --- Playback, Queue & 3-Track Sliding Window Prefetch ---

    fun playTracksQueue(tracks: List<Track>, startIndex: Int = 0, shuffle: Boolean = false) {
        if (tracks.isEmpty()) return
        val chosen = tracks.getOrElse(startIndex) { tracks.first() }
        originalQueue = tracks
        val effective = if (shuffle && tracks.size > 1) {
            listOf(chosen) + tracks.filter { it.id != chosen.id }.shuffled()
        } else {
            tracks
        }
        val targetIdx = if (shuffle) 0 else startIndex.coerceIn(0, effective.lastIndex)

        _state.update {
            it.copy(
                queue = effective,
                currentIndex = targetIdx,
                shuffleOn = shuffle,
                durationMs = effective[targetIdx].durationSecs.toLong() * 1000L
            )
        }

        viewModelScope.launch {
            val mediaItems = withContext(Dispatchers.IO) {
                // Trigger 3-track sliding window prefetch immediately!
                core.notifyQueueState(effective, targetIdx.toUInt(), _state.value.repeatMode)
                effective.mapNotNull { buildMediaItemForTrack(it) }
            }
            val ctrl = mediaController ?: return@launch
            if (mediaItems.isNotEmpty()) {
                ctrl.setMediaItems(mediaItems, targetIdx.coerceIn(0, mediaItems.lastIndex), 0L)
                ctrl.prepare()
                ctrl.play()
                onActiveTrackChanged(effective[targetIdx], targetIdx)
            }
        }
    }

    private fun buildMediaItemForTrack(track: Track): MediaItem? {
        val src = runCatching { core.resolvePlaybackSource(track) }.getOrNull() ?: return null
        val uri = when (src) {
            is PlaybackSourceKind.OfflineDownload -> Uri.fromFile(File(src.path))
            is PlaybackSourceKind.DiskCache -> Uri.fromFile(File(src.path))
            is PlaybackSourceKind.RemoteStream -> Uri.parse(src.url)
        }
        val artworkUri = coverUrlFor(track.coverArt, 512)?.let { Uri.parse(it) }
        val meta = MediaMetadata.Builder()
            .setTitle(track.title)
            .setArtist(track.artist)
            .setAlbumTitle(track.album)
            .setArtworkUri(artworkUri)
            .build()
        return MediaItem.Builder()
            .setMediaId(track.id)
            .setUri(uri)
            .setMediaMetadata(meta)
            .build()
    }

    private fun onActiveTrackChanged(track: Track, activeIdx: Int) {
        viewModelScope.launch(Dispatchers.IO) {
            // Advance the 3-track prefetch sliding window!
            runCatching {
                core.notifyQueueState(_state.value.queue, activeIdx.toUInt(), _state.value.repeatMode)
                core.recordPlay(track)
                core.scrobble(track.id, false)
            }
            val lyrics = runCatching { core.getLyrics(track) }.getOrNull()
            val offlineIds = runCatching { core.listOfflineTracks().map { it.id }.toSet() }.getOrDefault(emptySet())
            _state.update { it.copy(currentLyrics = lyrics, offlineTrackIds = offlineIds) }
        }
    }

    fun togglePlayPause() {
        val ctrl = mediaController ?: return
        if (ctrl.isPlaying) ctrl.pause() else ctrl.play()
    }

    fun skipNext() {
        mediaController?.seekToNextMediaItem()
    }

    fun skipPrevious() {
        val ctrl = mediaController ?: return
        if (ctrl.currentPosition > 3500L) {
            ctrl.seekTo(0L)
        } else {
            ctrl.seekToPreviousMediaItem()
        }
    }

    fun seekToFraction(fraction: Float) {
        val dur = _state.value.durationMs
        if (dur > 0L) {
            mediaController?.seekTo((dur * fraction.coerceIn(0f, 1f)).toLong())
        }
    }

    fun toggleShuffle() {
        val nextShuf = !_state.value.shuffleOn
        val curTrack = _state.value.queue.getOrNull(_state.value.currentIndex)
        if (originalQueue.isNotEmpty() && curTrack != null) {
            playTracksQueue(originalQueue, originalQueue.indexOfFirst { it.id == curTrack.id }.coerceAtLeast(0), nextShuf)
        } else {
            _state.update { it.copy(shuffleOn = nextShuf) }
        }
    }

    fun cycleRepeatMode() {
        val next = when (_state.value.repeatMode) {
            RepeatMode.OFF -> RepeatMode.ALL
            RepeatMode.ALL -> RepeatMode.ONE
            RepeatMode.ONE -> RepeatMode.OFF
        }
        mediaController?.repeatMode = when (next) {
            RepeatMode.OFF -> Player.REPEAT_MODE_OFF
            RepeatMode.ALL -> Player.REPEAT_MODE_ALL
            RepeatMode.ONE -> Player.REPEAT_MODE_ONE
        }
        _state.update { it.copy(repeatMode = next) }
        viewModelScope.launch(Dispatchers.IO) {
            val cur = _state.value.currentIndex.takeIf { it >= 0 }?.toUInt()
            runCatching { core.notifyQueueState(_state.value.queue, cur, next) }
        }
    }

    fun moveQueueItem(fromIdx: Int, toIdx: Int) {
        val q = _state.value.queue.toMutableList()
        if (fromIdx !in q.indices || toIdx !in q.indices) return
        val item = q.removeAt(fromIdx)
        q.add(toIdx, item)
        mediaController?.moveMediaItem(fromIdx, toIdx)
        val newCur = mediaController?.currentMediaItemIndex ?: _state.value.currentIndex
        _state.update { it.copy(queue = q, currentIndex = newCur) }
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.notifyQueueState(q, newCur.takeIf { it >= 0 }?.toUInt(), _state.value.repeatMode) }
        }
    }

    fun removeFromQueue(idx: Int) {
        val q = _state.value.queue.toMutableList()
        if (idx !in q.indices) return
        q.removeAt(idx)
        mediaController?.removeMediaItem(idx)
        val newCur = mediaController?.currentMediaItemIndex ?: -1
        _state.update { it.copy(queue = q, currentIndex = newCur) }
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.notifyQueueState(q, newCur.takeIf { it >= 0 }?.toUInt(), _state.value.repeatMode) }
        }
    }

    fun jumpToQueueIndex(idx: Int) {
        val ctrl = mediaController ?: return
        if (idx in _state.value.queue.indices) {
            ctrl.seekTo(idx, 0L)
            ctrl.play()
        }
    }

    // --- Search, Collections & Favorites ---

    fun submitSearch(query: String) {
        _state.update { it.copy(searchQuery = query) }
        onlineSearchJob?.cancel()
        if (query.isBlank()) {
            _state.update {
                it.copy(
                    searchAlbums = emptyList(),
                    searchTracks = emptyList(),
                    onlineSearchTracks = emptyList(),
                    onlineSearching = false,
                    onlineSearchError = null,
                    onlineTrackErrors = emptyMap()
                )
            }
            return
        }
        viewModelScope.launch(Dispatchers.IO) {
            val res = runCatching { core.search(query) }.getOrNull()
            val rec = runCatching { core.getRecentSearches() }.getOrDefault(emptyList())
            _state.update {
                it.copy(
                    searchAlbums = res?.albums ?: emptyList(),
                    searchTracks = res?.songs ?: emptyList(),
                    recentSearches = rec
                )
            }
        }

        val trimmed = query.trim()
        if (trimmed.length >= 2) {
            onlineSearchJob = viewModelScope.launch {
                delay(500L)
                _state.update {
                    it.copy(
                        onlineSearching = true,
                        onlineSearchError = null
                    )
                }
                val onlineRes = withContext(Dispatchers.IO) {
                    runCatching { core.searchOnline(trimmed, 10u) }
                }
                onlineRes.fold(
                    onSuccess = { items ->
                        _state.update {
                            it.copy(
                                onlineSearching = false,
                                onlineSearchError = null,
                                onlineSearchTracks = items
                            )
                        }
                        items.forEach { ot ->
                            val jid = ot.jobId
                            if (jid != null && (
                                    ot.jobStatus == BridgeJobStatus.QUEUED ||
                                    ot.jobStatus == BridgeJobStatus.DOWNLOADING ||
                                    ot.jobStatus == BridgeJobStatus.SCANNING
                                )
                            ) {
                                startOnlineJobPolling(ot.id, jid, ot.title, ot.artist)
                            }
                        }
                    },
                    onFailure = { err ->
                        _state.update {
                            it.copy(
                                onlineSearching = false,
                                onlineSearchError = err.localizedMessage ?: "Ricerca online non disponibile"
                            )
                        }
                    }
                )
            }
        } else {
            _state.update {
                it.copy(
                    onlineSearching = false,
                    onlineSearchError = null,
                    onlineSearchTracks = emptyList()
                )
            }
        }
    }

    fun enqueueOnlineTrack(track: OnlineTrack) {
        if (track.alreadyInLibrary || track.jobStatus == BridgeJobStatus.COMPLETED) {
            playOnlineTrack(track)
            return
        }
        if (track.jobStatus == BridgeJobStatus.QUEUED ||
            track.jobStatus == BridgeJobStatus.DOWNLOADING ||
            track.jobStatus == BridgeJobStatus.SCANNING
        ) {
            return
        }

        _state.update { st ->
            st.copy(
                onlineSearchTracks = st.onlineSearchTracks.map {
                    if (it.id == track.id) it.copy(jobStatus = BridgeJobStatus.QUEUED) else it
                },
                onlineTrackErrors = st.onlineTrackErrors - track.id
            )
        }

        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching { core.enqueueOnlineDownload(track) }
            }
            res.fold(
                onSuccess = { job ->
                    if (job.status == BridgeJobStatus.COMPLETED) {
                        val resolved = withContext(Dispatchers.IO) {
                            resolveNavidromeTrack(job.matchedTrackId, track.title, track.artist)
                        }
                        if (resolved != null) {
                            onlineMatchedTracks[track.id] = resolved
                        }
                    }
                    _state.update { st ->
                        st.copy(
                            onlineSearchTracks = st.onlineSearchTracks.map {
                                if (it.id == track.id) {
                                    it.copy(
                                        jobId = job.jobId,
                                        jobStatus = job.status,
                                        matchedTrackId = job.matchedTrackId ?: it.matchedTrackId,
                                        alreadyInLibrary = job.status == BridgeJobStatus.COMPLETED || it.alreadyInLibrary
                                    )
                                } else it
                            }
                        )
                    }
                    if (job.status == BridgeJobStatus.QUEUED ||
                        job.status == BridgeJobStatus.DOWNLOADING ||
                        job.status == BridgeJobStatus.SCANNING
                    ) {
                        startOnlineJobPolling(track.id, job.jobId, track.title, track.artist)
                    }
                },
                onFailure = { err ->
                    _state.update { st ->
                        st.copy(
                            onlineSearchTracks = st.onlineSearchTracks.map {
                                if (it.id == track.id) it.copy(jobStatus = BridgeJobStatus.ERROR) else it
                            },
                            onlineTrackErrors = st.onlineTrackErrors + (
                                track.id to (err.localizedMessage ?: "Errore durante l'aggiunta")
                            )
                        )
                    }
                }
            )
        }
    }

    private fun startOnlineJobPolling(
        onlineTrackId: String,
        jobId: String,
        fallbackTitle: String,
        fallbackArtist: String
    ) {
        onlinePollJobs[onlineTrackId]?.cancel()
        onlinePollJobs[onlineTrackId] = viewModelScope.launch {
            repeat(160) {
                delay(1200L)
                val statusRes = withContext(Dispatchers.IO) {
                    runCatching { core.getOnlineDownloadStatus(jobId) }
                }
                val job = statusRes.getOrElse { err ->
                    _state.update { st ->
                        st.copy(
                            onlineSearchTracks = st.onlineSearchTracks.map {
                                if (it.id == onlineTrackId) it.copy(jobStatus = BridgeJobStatus.ERROR) else it
                            },
                            onlineTrackErrors = st.onlineTrackErrors + (
                                onlineTrackId to (err.localizedMessage ?: "Errore stato download")
                            )
                        )
                    }
                    return@launch
                }

                var resolvedTrack: Track? = null
                var refreshedLocalAlbums: List<Album>? = null
                var refreshedLocalTracks: List<Track>? = null

                if (job.status == BridgeJobStatus.COMPLETED) {
                    withContext(Dispatchers.IO) {
                        resolvedTrack = resolveNavidromeTrack(job.matchedTrackId, fallbackTitle, fallbackArtist)
                        val curQ = _state.value.searchQuery.trim()
                        if (curQ.isNotEmpty()) {
                            runCatching { core.search(curQ) }.getOrNull()?.let { sr ->
                                refreshedLocalAlbums = sr.albums
                                refreshedLocalTracks = sr.songs
                            }
                        }
                    }
                    resolvedTrack?.let { onlineMatchedTracks[onlineTrackId] = it }
                }

                _state.update { st ->
                    val nextErrs = if (job.status == BridgeJobStatus.ERROR) {
                        st.onlineTrackErrors + (onlineTrackId to (job.error ?: "Download fallito"))
                    } else {
                        st.onlineTrackErrors - onlineTrackId
                    }
                    st.copy(
                        searchAlbums = refreshedLocalAlbums ?: st.searchAlbums,
                        searchTracks = refreshedLocalTracks ?: st.searchTracks,
                        onlineSearchTracks = st.onlineSearchTracks.map {
                            if (it.id == onlineTrackId) {
                                it.copy(
                                    jobStatus = job.status,
                                    matchedTrackId = resolvedTrack?.id ?: job.matchedTrackId ?: it.matchedTrackId,
                                    alreadyInLibrary = job.status == BridgeJobStatus.COMPLETED || it.alreadyInLibrary
                                )
                            } else it
                        },
                        onlineTrackErrors = nextErrs
                    )
                }

                if (job.status == BridgeJobStatus.COMPLETED || job.status == BridgeJobStatus.ERROR) {
                    return@launch
                }
            }
        }
    }

    private fun resolveNavidromeTrack(
        matchedTrackId: String?,
        title: String,
        artist: String
    ): Track? {
        if (!matchedTrackId.isNullOrBlank()) {
            runCatching { core.getSongById(matchedTrackId) }.getOrNull()?.let { return it }
        }
        val q = if (artist.isBlank()) title else "$title $artist"
        return runCatching { core.search(q).songs.firstOrNull() }.getOrNull()
    }

    fun playOnlineTrack(track: OnlineTrack) {
        onlineMatchedTracks[track.id]?.let { cached ->
            playTracksQueue(listOf(cached), 0, false)
            return
        }
        viewModelScope.launch {
            val resolved = withContext(Dispatchers.IO) {
                resolveNavidromeTrack(track.matchedTrackId, track.title, track.artist)
            }
            if (resolved != null) {
                onlineMatchedTracks[track.id] = resolved
                playTracksQueue(listOf(resolved), 0, false)
            } else {
                _state.update { st ->
                    st.copy(
                        onlineTrackErrors = st.onlineTrackErrors + (
                            track.id to "Brano non ancora indicizzato su Navidrome. Riprova tra qualche secondo."
                        )
                    )
                }
            }
        }
    }

    fun removeRecentSearch(q: String) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.removeRecentSearch(q) }
            val rec = runCatching { core.getRecentSearches() }.getOrDefault(emptyList())
            _state.update { it.copy(recentSearches = rec) }
        }
    }

    fun clearRecentSearches() {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.clearRecentSearches() }
            _state.update { it.copy(recentSearches = emptyList()) }
        }
    }

    fun openAlbumDetail(albumId: String, autoplay: Boolean = false) {
        viewModelScope.launch(Dispatchers.IO) {
            val det = runCatching { core.getAlbumDetail(albumId) }.getOrNull() ?: return@launch
            if (autoplay) {
                withContext(Dispatchers.Main) { playTracksQueue(det.songs, 0, false) }
            } else {
                _state.update {
                    it.copy(
                        activeCollection = CollectionDetailState(
                            title = det.album.name,
                            subtitle = det.album.artist,
                            badge = "ALBUM",
                            coverId = det.album.coverArt,
                            tracks = det.songs
                        )
                    )
                }
            }
        }
    }

    fun openPlaylistDetail(playlistId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val det = runCatching { core.getPlaylistDetail(playlistId) }.getOrNull() ?: return@launch
            _state.update {
                it.copy(
                    activeCollection = CollectionDetailState(
                        title = det.summary.name,
                        subtitle = "${det.songs.size} brani",
                        badge = "PLAYLIST",
                        coverId = det.summary.coverArt,
                        tracks = det.songs
                    )
                )
            }
        }
    }

    fun openArtistDetail(artistId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val det = runCatching { core.getArtistDetail(artistId) }.getOrNull() ?: return@launch
            val songs = det.albums.take(8).flatMap { alb ->
                runCatching { core.getAlbumDetail(alb.id).songs }.getOrDefault(emptyList())
            }
            _state.update {
                it.copy(
                    activeCollection = CollectionDetailState(
                        title = det.artist.name,
                        subtitle = det.biography ?: "${det.albums.size} album",
                        badge = "ARTISTA",
                        coverId = det.artist.coverArt,
                        tracks = songs
                    )
                )
            }
        }
    }

    fun openGenreTracks(genre: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val songs = runCatching { core.getRandomSongs(60u, genre) }.getOrDefault(emptyList())
            _state.update {
                it.copy(
                    activeCollection = CollectionDetailState(
                        title = genre,
                        subtitle = "${songs.size} brani",
                        badge = "GENERE",
                        coverId = songs.firstOrNull()?.coverArt,
                        tracks = songs
                    )
                )
            }
        }
    }

    fun closeCollectionDetail() {
        _state.update { it.copy(activeCollection = null) }
    }

    fun createPlaylist(name: String) {
        if (name.isBlank()) return
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.createPlaylist(name.trim(), emptyList()) }
            refreshAllLibrary()
        }
    }

    fun toggleStar(track: Track) {
        val next = !track.starred
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.setTrackStarred(track.id, next) }
            refreshAllLibrary()
            _state.update { st ->
                st.copy(
                    queue = st.queue.map { if (it.id == track.id) it.copy(starred = next) else it }
                )
            }
        }
    }

    // --- 10-Band Real-Time Equalizer ---

    fun updateEqualizer(newEq: EqSettings) {
        _state.update { it.copy(eqSettings = newEq) }
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.updateEqSettings(newEq) }
        }
    }

    fun selectEqPreset(preset: EqPreset) {
        updateEqualizer(
            EqSettings(
                enabled = true,
                preampDb = preset.preampDb,
                gainsDb = preset.gainsDb,
                activePresetId = preset.id
            )
        )
    }

    fun saveCustomEqPreset(name: String) {
        if (name.isBlank()) return
        val cur = _state.value.eqSettings
        val id = "custom_" + name.trim().lowercase().replace(Regex("[^a-z0-9]+"), "_")
        val preset = EqPreset(id, name.trim(), cur.preampDb, cur.gainsDb, false)
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.saveCustomEqPreset(preset) }
            val presets = runCatching { core.getEqPresets() }.getOrDefault(emptyList())
            _state.update {
                it.copy(
                    eqPresets = presets,
                    eqSettings = cur.copy(activePresetId = id)
                )
            }
        }
    }

    fun deleteCustomEqPreset(id: String) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.deleteCustomEqPreset(id) }
            val presets = runCatching { core.getEqPresets() }.getOrDefault(emptyList())
            _state.update { it.copy(eqPresets = presets) }
        }
    }

    // --- Offline Downloads & Foreground Service ---

    fun downloadTracks(tracks: List<Track>, groupName: String? = null) {
        if (tracks.isEmpty()) return
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.enqueueDownloadTracks(tracks, groupName) }
            withContext(Dispatchers.Main) {
                OfflineDownloadForegroundService.start(app)
            }
            refreshDownloadsList()
        }
    }

    fun pauseDownload(trackId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.pauseDownload(trackId) }
            refreshDownloadsList()
        }
    }

    fun resumeDownload(trackId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.resumeDownload(trackId) }
            withContext(Dispatchers.Main) {
                OfflineDownloadForegroundService.start(app)
            }
            refreshDownloadsList()
        }
    }

    fun cancelDownload(trackId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.cancelDownload(trackId) }
            refreshDownloadsList()
        }
    }

    fun deleteOfflineDownload(trackId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.deleteOfflineDownload(trackId) }
            refreshDownloadsList()
        }
    }

    fun refreshDownloadsList() {
        viewModelScope.launch(Dispatchers.IO) {
            val dls = runCatching { core.listDownloads() }.getOrDefault(emptyList())
            val stats = runCatching { core.getStorageStats() }.getOrNull()
            val offlineIds = runCatching { core.listOfflineTracks().map { it.id }.toSet() }.getOrDefault(emptySet())
            _state.update { it.copy(downloads = dls, storageStats = stats, offlineTrackIds = offlineIds) }
        }
    }

    // --- Wishlist ("Desiderati") ---

    fun addWishlistItem(title: String, artist: String) {
        if (title.isBlank()) return
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.addWishlistItem(title.trim(), artist.trim(), "Brano/Album", "") }
            val updated = runCatching { core.refreshWishlistAvailability() }.getOrDefault(emptyList())
            _state.update { it.copy(wishlist = updated) }
        }
    }

    fun removeWishlistItem(id: Long) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.removeWishlistItem(id) }
            val list = runCatching { core.listWishlist() }.getOrDefault(emptyList())
            _state.update { it.copy(wishlist = list) }
        }
    }

    fun checkWishlistAvailability() {
        viewModelScope.launch(Dispatchers.IO) {
            val updated = runCatching { core.refreshWishlistAvailability() }.getOrDefault(emptyList())
            _state.update { it.copy(wishlist = updated) }
        }
    }

    // --- App Settings ---

    fun updateSettings(transform: (AppSettings) -> AppSettings) {
        val next = transform(_state.value.settings)
        _state.update { it.copy(settings = next) }
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.saveAppSettings(next) }
            refreshDownloadsList()
        }
    }

    fun clearTemporaryCache() {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { core.clearTemporaryCache() }
            refreshDownloadsList()
        }
    }

    override fun onCleared() {
        stopProgressTicker()
        onlineSearchJob?.cancel()
        onlinePollJobs.values.forEach { it.cancel() }
        onlinePollJobs.clear()
        controllerFuture?.let { MediaController.releaseFuture(it) }
        super.onCleared()
    }
}
