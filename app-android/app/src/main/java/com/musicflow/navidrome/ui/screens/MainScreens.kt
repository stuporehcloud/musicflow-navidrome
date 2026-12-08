package com.musicflow.navidrome.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.AsyncImage
import com.musicflow.navidrome.ui.theme.*
import com.musicflow.navidrome.viewmodel.MobileUiState
import com.musicflow.navidrome.viewmodel.MusicFlowViewModel
import uniffi.navi_core.*

@Composable
fun MobileLoginScreen(
    state: MobileUiState,
    onTestConnection: (String, String, String, Boolean) -> Unit,
    onConnect: (String, String, String, Boolean) -> Unit
) {
    val c = LocalCyberColors.current
    var url by remember(state.serverUrl) { mutableStateOf(state.serverUrl) }
    var user by remember(state.username) { mutableStateOf(state.username) }
    var pass by remember { mutableStateOf("") }
    var showPass by remember { mutableStateOf(false) }
    var allowSelfSigned by remember(state.acceptInvalidCerts) { mutableStateOf(state.acceptInvalidCerts) }
    val itLang = state.settings.language == AppLanguage.ITALIAN

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(c.surface)
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(16.dp),
        contentAlignment = Alignment.Center
    ) {
        GlassSurfaceCard(
            cornerRadius = 22.dp,
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
        ) {
            Column(
                modifier = Modifier.padding(22.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    Box(
                        modifier = Modifier
                            .size(44.dp)
                            .clip(CircleShape)
                            .background(c.primaryGradient),
                        contentAlignment = Alignment.Center
                    ) {
                        Icon(Icons.Default.GraphicEq, null, tint = c.onPrimaryContainer)
                    }
                    Column {
                        Text("MusicFlow", style = MaterialTheme.typography.headlineMedium, color = c.onSurface)
                        Text(
                            if (itLang) "Sincronizzazione Server Navidrome" else "Navidrome Subsonic Login",
                            style = MaterialTheme.typography.bodySmall,
                            color = c.onSurfaceVariant
                        )
                    }
                }

                CyberTextField(
                    value = url,
                    onValueChange = { url = it },
                    label = if (itLang) "URL del server *" else "Server URL *",
                    placeholder = "https://navidrome.esempio.it",
                    leadingIcon = Icons.Default.Link
                )

                CyberTextField(
                    value = user,
                    onValueChange = { user = it },
                    label = if (itLang) "Utente *" else "Username *",
                    placeholder = "Username",
                    leadingIcon = Icons.Default.Person
                )

                CyberTextField(
                    value = pass,
                    onValueChange = { pass = it },
                    label = "Password *",
                    placeholder = "••••••••",
                    leadingIcon = Icons.Default.Lock,
                    isPassword = !showPass,
                    trailingIcon = {
                        IconButton(onClick = { showPass = !showPass }) {
                            Icon(
                                if (showPass) Icons.Default.Visibility else Icons.Default.VisibilityOff,
                                contentDescription = null,
                                tint = c.onSurfaceVariant
                            )
                        }
                    }
                )

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(12.dp))
                        .background(c.surfaceLow)
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            if (itLang) "Certificati HTTPS self-signed" else "Self-signed HTTPS",
                            style = MaterialTheme.typography.labelMedium,
                            color = c.onSurface
                        )
                        Text(
                            if (itLang) "Consenti certificati autofirmati" else "Allow untrusted TLS certs",
                            style = MaterialTheme.typography.bodySmall,
                            color = c.onSurfaceVariant
                        )
                    }
                    Switch(
                        checked = allowSelfSigned,
                        onCheckedChange = { allowSelfSigned = it }
                    )
                }

                if (state.statusMessage.isNotBlank()) {
                    Text(
                        text = state.statusMessage,
                        style = MaterialTheme.typography.bodySmall,
                        color = if (state.statusIsError) c.error else c.tertiary
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    OutlinedButton(
                        onClick = { onTestConnection(url, user, pass, allowSelfSigned) },
                        modifier = Modifier
                            .weight(1f)
                            .height(44.dp),
                        shape = CircleShape
                    ) {
                        Text(if (itLang) "Prova" else "Ping", color = c.onSurface)
                    }
                    PrimaryGradientPillButton(
                        text = if (itLang) "Salva" else "Connect",
                        icon = Icons.Default.Check,
                        enabled = !state.busy,
                        modifier = Modifier.weight(1f),
                        onClick = { onConnect(url, user, pass, allowSelfSigned) }
                    )
                }
            }
        }
    }
}

@Composable
fun CyberTextField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    placeholder: String,
    leadingIcon: androidx.compose.ui.graphics.vector.ImageVector,
    isPassword: Boolean = false,
    trailingIcon: @Composable (() -> Unit)? = null
) {
    val c = LocalCyberColors.current
    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
        Text(label, style = MaterialTheme.typography.labelMedium, color = c.onSurface)
        OutlinedTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = true,
            placeholder = { Text(placeholder, color = c.outline) },
            leadingIcon = { Icon(leadingIcon, null, tint = c.onSurfaceVariant) },
            trailingIcon = trailingIcon,
            visualTransformation = if (isPassword) PasswordVisualTransformation() else VisualTransformation.None,
            shape = RoundedCornerShape(12.dp),
            colors = OutlinedTextFieldDefaults.colors(
                focusedContainerColor = c.surfaceHigh,
                unfocusedContainerColor = c.surfaceLow,
                focusedBorderColor = c.primaryContainer,
                unfocusedBorderColor = c.glassStroke,
                focusedTextColor = c.onSurface,
                unfocusedTextColor = c.onSurface
            ),
            modifier = Modifier.fillMaxWidth()
        )
    }
}

/**
 * Mobile Home Tab (`designmobile/musicflow_mobile_home`)
 */
@Composable
fun MobileHomeScreen(
    state: MobileUiState,
    vm: MusicFlowViewModel,
    onOpenLibrarySongs: () -> Unit
) {
    val c = LocalCyberColors.current
    val itLang = state.settings.language == AppLanguage.ITALIAN
    var selectedChip by remember { mutableIntStateOf(0) }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 156.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp)
    ) {
        // Greeting + 96kHz badge + Mood filter chips
        item {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        if (itLang) "Buonasera" else "Good evening",
                        style = MaterialTheme.typography.headlineMedium,
                        color = c.onSurface
                    )
                    Row(
                        modifier = Modifier
                            .clip(CircleShape)
                            .background(c.surfaceHigh.copy(alpha = 0.85f))
                            .padding(horizontal = 10.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(5.dp)
                    ) {
                        Box(
                            modifier = Modifier
                                .size(6.dp)
                                .clip(CircleShape)
                                .background(if (state.isOnline) c.tertiary else c.error)
                        )
                        Text(
                            if (state.isOnline) "Hi-Res • Lossless" else "Offline Mode",
                            style = MaterialTheme.typography.labelSmall,
                            color = if (state.isOnline) c.tertiary else c.error
                        )
                    }
                }

                Row(
                    modifier = Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    val chips = listOf(if (itLang) "Tutti" else "All") + state.genres.take(4).map { it.name }
                    chips.forEachIndexed { idx, label ->
                        FilterPillChip(
                            label = label,
                            selected = selectedChip == idx,
                            onClick = {
                                selectedChip = idx
                                if (idx > 0) vm.openGenreTracks(label)
                            }
                        )
                    }
                }
            }
        }

        // 2-Column Quick Access Compact Cards
        if (state.quickTracks.isNotEmpty()) {
            item {
                val rows = state.quickTracks.take(6).chunked(2)
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    rows.forEach { pair ->
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            pair.forEach { tr ->
                                GlassSurfaceCard(
                                    cornerRadius = 14.dp,
                                    modifier = Modifier
                                        .weight(1f)
                                        .height(56.dp),
                                    onClick = {
                                        val start = state.quickTracks.indexOfFirst { it.id == tr.id }.coerceAtLeast(0)
                                        vm.playTracksQueue(state.quickTracks, start, false)
                                    }
                                ) {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        CoverThumbnail(vm.coverUrlFor(tr.coverArt, 140), 56.dp, 0.dp)
                                        Column(
                                            modifier = Modifier
                                                .padding(horizontal = 10.dp)
                                                .weight(1f)
                                        ) {
                                            Text(
                                                tr.title,
                                                style = MaterialTheme.typography.labelMedium,
                                                color = c.onSurface,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis
                                            )
                                            Text(
                                                tr.artist,
                                                style = MaterialTheme.typography.bodySmall,
                                                fontSize = 11.sp,
                                                color = c.tertiary,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis
                                            )
                                        }
                                    }
                                }
                            }
                            if (pair.size == 1) Spacer(Modifier.weight(1f))
                        }
                    }
                }
            }
        }

        // Active Sonic Capsule (`Sessione Attiva` delight card)
        item {
            GlassSurfaceCard(
                cornerRadius = 16.dp,
                modifier = Modifier.fillMaxWidth(),
                onClick = { vm.playTracksQueue(state.allTracks.ifEmpty { state.quickTracks }, 0, true) }
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(14.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Box(
                            modifier = Modifier
                                .size(38.dp)
                                .clip(CircleShape)
                                .background(c.primaryContainer.copy(alpha = 0.22f)),
                            contentAlignment = Alignment.Center
                        ) {
                            Icon(Icons.Default.Insights, null, tint = c.primary)
                        }
                        Column {
                            Text(
                                if (itLang) "SESSIONE ATTIVA" else "ACTIVE SESSION",
                                style = MaterialTheme.typography.labelSmall,
                                color = c.tertiary
                            )
                            Text(
                                if (itLang) "Mix Casuale Libreria Lossless" else "Shuffle Lossless Mix",
                                style = MaterialTheme.typography.labelMedium,
                                color = c.onSurface
                            )
                        }
                    }
                    Icon(Icons.Default.GraphicEq, null, tint = c.primary)
                }
            }
        }

        // Continua ad ascoltare (2-Column Album Cards)
        if (state.recentAlbums.isNotEmpty()) {
            item {
                SectionHeader(if (itLang) "Continua ad ascoltare" else "Continue Listening")
                Spacer(Modifier.height(8.dp))
                AlbumTwoColumnRow(state.recentAlbums.take(4), vm)
            }
        }

        // Ascoltati / Aggiunti di recente (Albums)
        if (state.newestAlbums.isNotEmpty()) {
            item {
                SectionHeader(if (itLang) "Album recenti" else "Recent Albums")
                Spacer(Modifier.height(8.dp))
                AlbumTwoColumnRow(state.newestAlbums.take(4), vm)
            }
        }

        // Aggiunti di recente (Minimalist Track Rows)
        if (state.allTracks.isNotEmpty()) {
            item {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        if (itLang) "Brani in libreria" else "Library Tracks",
                        style = MaterialTheme.typography.titleMedium,
                        color = c.onSurface
                    )
                    TextButton(onClick = onOpenLibrarySongs) {
                        Text(if (itLang) "Mostra tutto" else "See all", color = c.primary)
                    }
                }
            }
            itemsIndexed(state.allTracks.take(6)) { idx, tr ->
                MobileTrackRow(
                    track = tr,
                    coverUrl = vm.coverUrlFor(tr.coverArt, 128),
                    badge = vm.qualityBadge(tr),
                    isOffline = state.offlineTrackIds.contains(tr.id),
                    isCurrent = state.queue.getOrNull(state.currentIndex)?.id == tr.id,
                    onClick = { vm.playTracksQueue(state.allTracks, idx, false) },
                    onDownload = { vm.downloadTracks(listOf(tr)) }
                )
            }
        }
    }
}

/**
 * Mobile Search Tab (`designmobile/musicflow_mobile_cerca` - no Spotify, no Mic)
 */
@Composable
fun MobileSearchScreen(state: MobileUiState, vm: MusicFlowViewModel) {
    val c = LocalCyberColors.current
    val itLang = state.settings.language == AppLanguage.ITALIAN
    var queryText by remember(state.searchQuery) { mutableStateOf(state.searchQuery) }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 156.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp)
    ) {
        // Search Capsule Bar (No Mic, No Spotify!)
        item {
            OutlinedTextField(
                value = queryText,
                onValueChange = {
                    queryText = it
                    vm.submitSearch(it)
                },
                singleLine = true,
                placeholder = {
                    Text(
                        if (itLang) "Cosa vuoi ascoltare?" else "What do you want to listen to?",
                        color = c.outline
                    )
                },
                leadingIcon = { Icon(Icons.Default.Search, null, tint = c.primary) },
                trailingIcon = {
                    if (queryText.isNotEmpty()) {
                        IconButton(onClick = {
                            queryText = ""
                            vm.submitSearch("")
                        }) {
                            Icon(Icons.Default.Close, null, tint = c.onSurfaceVariant)
                        }
                    }
                },
                shape = CircleShape,
                colors = OutlinedTextFieldDefaults.colors(
                    focusedContainerColor = c.surfaceHigh,
                    unfocusedContainerColor = c.surfaceContainer,
                    focusedBorderColor = c.primaryContainer,
                    unfocusedBorderColor = c.glassStroke,
                    focusedTextColor = c.onSurface,
                    unfocusedTextColor = c.onSurface
                ),
                modifier = Modifier.fillMaxWidth()
            )
        }

        // Recent Searches Chips
        if (queryText.isBlank() && state.recentSearches.isNotEmpty()) {
            item {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(
                            if (itLang) "RICERCHE RECENTI" else "RECENT SEARCHES",
                            style = MaterialTheme.typography.labelSmall,
                            color = c.outline
                        )
                        Text(
                            if (itLang) "Cancella" else "Clear",
                            style = MaterialTheme.typography.bodySmall,
                            color = c.primary,
                            modifier = Modifier.clickable { vm.clearRecentSearches() }
                        )
                    }
                    Row(
                        modifier = Modifier.horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        state.recentSearches.forEach { rq ->
                            Row(
                                modifier = Modifier
                                    .clip(CircleShape)
                                    .background(c.surfaceLow)
                                    .clickable {
                                        queryText = rq
                                        vm.submitSearch(rq)
                                    }
                                    .padding(start = 12.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Icon(Icons.Default.History, null, tint = c.outline, modifier = Modifier.size(14.dp))
                                Text(rq, style = MaterialTheme.typography.labelMedium, color = c.onSurface)
                                Icon(
                                    Icons.Default.Close,
                                    null,
                                    tint = c.outline,
                                    modifier = Modifier
                                        .size(15.dp)
                                        .clickable { vm.removeRecentSearch(rq) }
                                )
                            }
                        }
                    }
                }
            }
        }

        // Browse by Genre Mosaic Grid (when query is empty)
        if (queryText.isBlank()) {
            item {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Text(
                        if (itLang) "Sfoglia per genere" else "Browse by Genre",
                        style = MaterialTheme.typography.headlineMedium,
                        color = c.onSurface
                    )
                    AudioQualityBadge("HI-RES FLOW")
                }
            }

            val palettePairs = listOf(
                listOf(Color(0xFFE63946), Color(0xFF6A040F)),
                listOf(Color(0xFF00B4D8), Color(0xFF023E8A)),
                listOf(Color(0xFF7209B7), Color(0xFF3A0CA3)),
                listOf(Color(0xFFF72585), Color(0xFF7209B7)),
                listOf(Color(0xFFF39C12), Color(0xFF962D00)),
                listOf(Color(0xFF06D6A0), Color(0xFF004B3E))
            )

            items(state.genres.take(12).chunked(2)) { pair ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    pair.forEachIndexed { idx, g ->
                        val colors = palettePairs[(g.name.hashCode().and(0x7fffffff) + idx) % palettePairs.size]
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .height(106.dp)
                                .clip(RoundedCornerShape(16.dp))
                                .background(Brush.linearGradient(colors))
                                .clickable { vm.openGenreTracks(g.name) }
                                .padding(12.dp)
                        ) {
                            Column {
                                Text(
                                    g.name,
                                    style = MaterialTheme.typography.titleMedium,
                                    fontWeight = FontWeight.Bold,
                                    color = Color.White,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis
                                )
                                Spacer(Modifier.height(4.dp))
                                Text(
                                    "• ${g.songCount} brani",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = Color.White.copy(alpha = 0.85f)
                                )
                            }
                            Box(
                                modifier = Modifier
                                    .align(Alignment.BottomEnd)
                                    .offset(x = 8.dp, y = 8.dp)
                                    .size(46.dp)
                                    .rotate(18f)
                                    .clip(RoundedCornerShape(8.dp))
                                    .background(Color.Black.copy(alpha = 0.28f)),
                                contentAlignment = Alignment.Center
                            ) {
                                Icon(Icons.Default.Album, null, tint = Color.White.copy(alpha = 0.75f))
                            }
                        }
                    }
                    if (pair.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        } else {
            // Search Results (Local Navidrome + Online Results)
            if (state.searchAlbums.isNotEmpty()) {
                item {
                    SectionHeader(if (itLang) "Album nella libreria" else "Library Albums")
                    Spacer(Modifier.height(8.dp))
                    AlbumTwoColumnRow(state.searchAlbums.take(4), vm)
                }
            }
            if (state.searchTracks.isNotEmpty()) {
                item {
                    SectionHeader(if (itLang) "Brani su Navidrome" else "Navidrome Tracks")
                }
            }
            itemsIndexed(state.searchTracks) { idx, tr ->
                MobileTrackRow(
                    track = tr,
                    coverUrl = vm.coverUrlFor(tr.coverArt, 128),
                    badge = vm.qualityBadge(tr),
                    isOffline = state.offlineTrackIds.contains(tr.id),
                    isCurrent = state.queue.getOrNull(state.currentIndex)?.id == tr.id,
                    onClick = { vm.playTracksQueue(state.searchTracks, idx, false) },
                    onDownload = { vm.downloadTracks(listOf(tr)) }
                )
            }
            if (state.searchAlbums.isEmpty() && state.searchTracks.isEmpty()) {
                item {
                    Text(
                        if (itLang) "Nessun brano trovato nella tua libreria Navidrome."
                        else "No matching tracks in your Navidrome library.",
                        style = MaterialTheme.typography.bodySmall,
                        color = c.onSurfaceVariant
                    )
                }
            }

            // Dedicated "Risultati online" section
            if (state.onlineSearching || state.onlineSearchTracks.isNotEmpty() || state.onlineSearchError != null) {
                item {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        SectionHeader(if (itLang) "Risultati online" else "Online Results")
                        AudioQualityBadge(if (itLang) "ONLINE" else "ONLINE")
                        if (state.onlineSearching) {
                            Spacer(Modifier.weight(1f))
                            CircularProgressIndicator(
                                modifier = Modifier.size(16.dp),
                                strokeWidth = 2.dp,
                                color = c.tertiary
                            )
                        }
                    }
                }
            }
            state.onlineSearchError?.let { errMsg ->
                item {
                    GlassSurfaceCard(cornerRadius = 12.dp, modifier = Modifier.fillMaxWidth()) {
                        Text(
                            text = errMsg,
                            style = MaterialTheme.typography.bodySmall,
                            color = c.error,
                            modifier = Modifier.padding(12.dp)
                        )
                    }
                }
            }
            items(state.onlineSearchTracks, key = { "online_${it.id}" }) { ot ->
                MobileOnlineTrackRow(
                    track = ot,
                    itLang = itLang,
                    errorText = state.onlineTrackErrors[ot.id],
                    onAdd = { vm.enqueueOnlineTrack(ot) },
                    onPlay = { vm.playOnlineTrack(ot) }
                )
            }
        }
    }
}

/**
 * Mobile Library Tab (`designmobile/musicflow_mobile_libreria` + Downloads + Wishlist + Collection Detail)
 */
@Composable
fun MobileLibraryScreen(
    state: MobileUiState,
    vm: MusicFlowViewModel,
    initialSection: Int = 0
) {
    val c = LocalCyberColors.current
    val itLang = state.settings.language == AppLanguage.ITALIAN
    var activeTab by remember(initialSection) { mutableIntStateOf(initialSection) }
    // 0=Playlist, 1=Album, 2=Artisti, 3=Brani, 4=Preferiti, 5=Download, 6=Desiderati
    var showCreatePlaylistDialog by remember { mutableStateOf(false) }
    var newPlName by remember { mutableStateOf("") }
    var wishTitle by remember { mutableStateOf("") }
    var wishArtist by remember { mutableStateOf("") }

    // If a specific Album / Playlist / Artist / Genre collection is open, render `brani_preferiti` Hero + Track list!
    state.activeCollection?.let { col ->
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 156.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            item {
                GlassSurfaceCard(cornerRadius = 20.dp, modifier = Modifier.fillMaxWidth()) {
                    Column(
                        modifier = Modifier.padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp)
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            IconButton(onClick = { vm.closeCollectionDetail() }) {
                                Icon(Icons.Default.ArrowBack, null, tint = c.onSurface)
                            }
                            AudioQualityBadge(col.badge)
                        }
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(14.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            CoverThumbnail(vm.coverUrlFor(col.coverId, 300), 88.dp, 16.dp)
                            Column(modifier = Modifier.weight(1f)) {
                                Text(col.title, style = MaterialTheme.typography.headlineMedium, color = c.onSurface)
                                Text(col.subtitle, style = MaterialTheme.typography.bodySmall, color = c.onSurfaceVariant, maxLines = 2)
                                Text("${col.tracks.size} brani", style = MaterialTheme.typography.labelMedium, color = c.primary)
                            }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            PrimaryGradientPillButton(
                                text = if (itLang) "Riproduci" else "Play",
                                icon = Icons.Default.PlayArrow,
                                onClick = { vm.playTracksQueue(col.tracks, 0, false) }
                            )
                            OutlinedButton(
                                onClick = { vm.playTracksQueue(col.tracks, 0, true) },
                                shape = CircleShape
                            ) {
                                Icon(Icons.Default.Shuffle, null, tint = c.primary, modifier = Modifier.size(18.dp))
                            }
                            OutlinedButton(
                                onClick = { vm.downloadTracks(col.tracks, col.title) },
                                shape = CircleShape
                            ) {
                                Icon(Icons.Default.Download, null, tint = c.tertiary, modifier = Modifier.size(18.dp))
                            }
                        }
                    }
                }
            }
            itemsIndexed(col.tracks) { idx, tr ->
                MobileTrackRow(
                    track = tr,
                    coverUrl = vm.coverUrlFor(tr.coverArt, 128),
                    badge = vm.qualityBadge(tr),
                    isOffline = state.offlineTrackIds.contains(tr.id),
                    isCurrent = state.queue.getOrNull(state.currentIndex)?.id == tr.id,
                    onClick = { vm.playTracksQueue(col.tracks, idx, false) },
                    onDownload = { vm.downloadTracks(listOf(tr)) }
                )
            }
        }
        return
    }

    if (showCreatePlaylistDialog) {
        AlertDialog(
            onDismissRequest = { showCreatePlaylistDialog = false },
            title = { Text(if (itLang) "Nuova Playlist" else "New Playlist") },
            text = {
                OutlinedTextField(
                    value = newPlName,
                    onValueChange = { newPlName = it },
                    placeholder = { Text("Nome playlist") },
                    singleLine = true
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    vm.createPlaylist(newPlName)
                    newPlName = ""
                    showCreatePlaylistDialog = false
                }) { Text(if (itLang) "Crea" else "Create") }
            },
            dismissButton = {
                TextButton(onClick = { showCreatePlaylistDialog = false }) { Text("Annulla") }
            }
        )
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 156.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        // Header + Quick Add Playlist button
        item {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text(
                    if (itLang) "La tua libreria" else "Your Library",
                    style = MaterialTheme.typography.headlineMedium,
                    color = c.onSurface
                )
                Box(
                    modifier = Modifier
                        .size(38.dp)
                        .clip(CircleShape)
                        .background(c.primaryGradient)
                        .clickable { showCreatePlaylistDialog = true },
                    contentAlignment = Alignment.Center
                ) {
                    Icon(Icons.Default.Add, contentDescription = "Nuova Playlist", tint = c.onPrimaryContainer)
                }
            }
        }

        // Filter Pills Bar (Download replaces Importa; includes Desiderati!)
        item {
            val pills = listOf(
                "Playlist",
                "Album",
                if (itLang) "Artisti" else "Artists",
                if (itLang) "Brani" else "Tracks",
                if (itLang) "Preferiti" else "Favorites",
                "Download",
                if (itLang) "Desiderati" else "Wishlist"
            )
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                pills.forEachIndexed { idx, label ->
                    FilterPillChip(
                        label = label,
                        selected = activeTab == idx,
                        onClick = {
                            activeTab = idx
                            if (idx == 5) vm.refreshDownloadsList()
                        }
                    )
                }
            }
        }

        // Pinned "Brani preferiti" Card
        item {
            GlassSurfaceCard(
                cornerRadius = 16.dp,
                modifier = Modifier.fillMaxWidth(),
                onClick = { activeTab = 4 }
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(12.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Box(
                            modifier = Modifier
                                .size(52.dp)
                                .clip(RoundedCornerShape(14.dp))
                                .background(c.primaryGradient),
                            contentAlignment = Alignment.Center
                        ) {
                            Icon(Icons.Default.Favorite, null, tint = c.onPrimaryContainer)
                        }
                        Column {
                            Text(
                                if (itLang) "Brani preferiti" else "Liked Songs",
                                style = MaterialTheme.typography.titleMedium,
                                color = c.onSurface
                            )
                            Text(
                                "Playlist • ${state.starredTracks.size} brani",
                                style = MaterialTheme.typography.bodySmall,
                                color = c.primary
                            )
                        }
                    }
                    IconButton(onClick = { vm.playTracksQueue(state.starredTracks, 0, false) }) {
                        Icon(Icons.Default.PlayArrow, null, tint = c.primary)
                    }
                }
            }
        }

        when (activeTab) {
            0 -> items(state.playlists) { pl ->
                GlassSurfaceCard(
                    cornerRadius = 14.dp,
                    modifier = Modifier.fillMaxWidth(),
                    onClick = { vm.openPlaylistDetail(pl.id) }
                ) {
                    Row(
                        modifier = Modifier.padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp)
                    ) {
                        CoverThumbnail(vm.coverUrlFor(pl.coverArt, 140), 50.dp, 12.dp)
                        Column(modifier = Modifier.weight(1f)) {
                            Text(pl.name, style = MaterialTheme.typography.titleMedium, color = c.onSurface)
                            Text("Playlist • ${pl.songCount} brani", style = MaterialTheme.typography.bodySmall, color = c.onSurfaceVariant)
                        }
                        Icon(Icons.Default.ChevronRight, null, tint = c.outline)
                    }
                }
            }
            1 -> item { AlbumTwoColumnRow(state.allAlbums, vm) }
            2 -> items(state.artists) { ar ->
                GlassSurfaceCard(
                    cornerRadius = 14.dp,
                    modifier = Modifier.fillMaxWidth(),
                    onClick = { vm.openArtistDetail(ar.id) }
                ) {
                    Row(
                        modifier = Modifier.padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp)
                    ) {
                        Box(
                            modifier = Modifier
                                .size(46.dp)
                                .clip(CircleShape)
                                .background(c.surfaceHighest),
                            contentAlignment = Alignment.Center
                        ) {
                            Text(ar.name.take(1).uppercase(), fontWeight = FontWeight.Bold, color = c.primary)
                        }
                        Column(modifier = Modifier.weight(1f)) {
                            Text(ar.name, style = MaterialTheme.typography.titleMedium, color = c.onSurface)
                            Text("${ar.albumCount} Album", style = MaterialTheme.typography.bodySmall, color = c.onSurfaceVariant)
                        }
                    }
                }
            }
            3 -> {
                val displaySongs = if (state.isOnline) state.allTracks else state.allTracks.filter { state.offlineTrackIds.contains(it.id) }
                itemsIndexed(displaySongs) { idx, tr ->
                    MobileTrackRow(
                        track = tr,
                        coverUrl = vm.coverUrlFor(tr.coverArt, 128),
                        badge = vm.qualityBadge(tr),
                        isOffline = state.offlineTrackIds.contains(tr.id),
                        isCurrent = state.queue.getOrNull(state.currentIndex)?.id == tr.id,
                        onClick = { vm.playTracksQueue(displaySongs, idx, false) },
                        onDownload = { vm.downloadTracks(listOf(tr)) }
                    )
                }
            }
            4 -> itemsIndexed(state.starredTracks) { idx, tr ->
                MobileTrackRow(
                    track = tr,
                    coverUrl = vm.coverUrlFor(tr.coverArt, 128),
                    badge = vm.qualityBadge(tr),
                    isOffline = state.offlineTrackIds.contains(tr.id),
                    isCurrent = state.queue.getOrNull(state.currentIndex)?.id == tr.id,
                    onClick = { vm.playTracksQueue(state.starredTracks, idx, false) },
                    onDownload = { vm.downloadTracks(listOf(tr)) }
                )
            }
            5 -> {
                // Offline Downloads Manager
                item {
                    val mbOffline = (state.storageStats?.offlineDownloadsBytes?.toDouble() ?: 0.0) / (1024.0 * 1024.0)
                    Text(
                        String.format("Spazio download offline: %.1f MB (%d brani)", mbOffline, state.downloads.size),
                        style = MaterialTheme.typography.bodySmall,
                        color = c.tertiary
                    )
                }
                items(state.downloads) { dl ->
                    val pct = if (dl.status == DownloadStatus.COMPLETED) 1f
                    else if (dl.totalBytes > 0uL) (dl.bytesDownloaded.toFloat() / dl.totalBytes.toFloat()).coerceIn(0f, 1f)
                    else 0f

                    GlassSurfaceCard(cornerRadius = 14.dp, modifier = Modifier.fillMaxWidth()) {
                        Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(dl.track.title, style = MaterialTheme.typography.labelMedium, color = c.onSurface, maxLines = 1)
                                    Text("${dl.track.artist} • ${dl.status.name}", style = MaterialTheme.typography.bodySmall, color = c.onSurfaceVariant)
                                }
                                Row {
                                    when (dl.status) {
                                        DownloadStatus.COMPLETED -> {
                                            IconButton(onClick = { vm.playTracksQueue(listOf(dl.track), 0, false) }) {
                                                Icon(Icons.Default.PlayArrow, null, tint = c.primary)
                                            }
                                            IconButton(onClick = { vm.deleteOfflineDownload(dl.trackId) }) {
                                                Icon(Icons.Default.Delete, null, tint = c.error)
                                            }
                                        }
                                        DownloadStatus.DOWNLOADING, DownloadStatus.QUEUED -> {
                                            IconButton(onClick = { vm.pauseDownload(dl.trackId) }) {
                                                Icon(Icons.Default.Pause, null, tint = c.onSurface)
                                            }
                                            IconButton(onClick = { vm.cancelDownload(dl.trackId) }) {
                                                Icon(Icons.Default.Close, null, tint = c.error)
                                            }
                                        }
                                        else -> {
                                            IconButton(onClick = { vm.resumeDownload(dl.trackId) }) {
                                                Icon(Icons.Default.Refresh, null, tint = c.tertiary)
                                            }
                                            IconButton(onClick = { vm.cancelDownload(dl.trackId) }) {
                                                Icon(Icons.Default.Close, null, tint = c.error)
                                            }
                                        }
                                    }
                                }
                            }
                            LinearProgressIndicator(
                                progress = { pct },
                                color = c.tertiary,
                                trackColor = c.surfaceHighest,
                                modifier = Modifier.fillMaxWidth()
                            )
                        }
                    }
                }
            }
            6 -> {
                // Wishlist ("Desiderati" local SQLite + Navidrome `search3` check)
                item {
                    GlassSurfaceCard(cornerRadius = 16.dp, modifier = Modifier.fillMaxWidth()) {
                        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            Text(
                                if (itLang) "Aggiungi ai Desiderati (verifica disponibilità su Navidrome)"
                                else "Add to Wishlist (checks availability on Navidrome)",
                                style = MaterialTheme.typography.labelMedium,
                                color = c.onSurface
                            )
                            CyberTextField(wishTitle, { wishTitle = it }, "Titolo", "Es. Soldi Puliti", Icons.Default.MusicNote)
                            CyberTextField(wishArtist, { wishArtist = it }, "Artista", "Es. Shiva", Icons.Default.Person)
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                PrimaryGradientPillButton(
                                    text = if (itLang) "Aggiungi" else "Add",
                                    icon = Icons.Default.BookmarkAdd,
                                    onClick = {
                                        vm.addWishlistItem(wishTitle, wishArtist)
                                        wishTitle = ""
                                        wishArtist = ""
                                    }
                                )
                                OutlinedButton(onClick = { vm.checkWishlistAvailability() }, shape = CircleShape) {
                                    Text(if (itLang) "Verifica ora" else "Check server", color = c.tertiary)
                                }
                            }
                        }
                    }
                }
                items(state.wishlist) { w ->
                    val available = w.status == WishlistStatus.AVAILABLE_ON_SERVER
                    GlassSurfaceCard(cornerRadius = 14.dp, modifier = Modifier.fillMaxWidth()) {
                        Row(
                            modifier = Modifier.padding(12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp)
                        ) {
                            Icon(
                                if (available) Icons.Default.CheckCircle else Icons.Default.BookmarkBorder,
                                null,
                                tint = if (available) c.tertiary else c.outline
                            )
                            Column(modifier = Modifier.weight(1f)) {
                                Text(w.title, style = MaterialTheme.typography.labelMedium, color = c.onSurface)
                                Text(w.artist, style = MaterialTheme.typography.bodySmall, color = c.onSurfaceVariant)
                                if (available) AudioQualityBadge("DISPONIBILE SU NAVIDROME")
                            }
                            if (available && w.matchedAlbumId != null) {
                                IconButton(onClick = { vm.openAlbumDetail(w.matchedAlbumId!!, true) }) {
                                    Icon(Icons.Default.PlayArrow, null, tint = c.primary)
                                }
                            }
                            IconButton(onClick = { vm.removeWishlistItem(w.id) }) {
                                Icon(Icons.Default.Delete, null, tint = c.outline)
                            }
                        }
                    }
                }
            }
        }
    }
}

/**
 * Mobile Settings Tab (`designmobile/musicflow_mobile_impostazioni`)
 */
@Composable
fun MobileSettingsScreen(
    state: MobileUiState,
    vm: MusicFlowViewModel,
    onOpenEqualizer: () -> Unit
) {
    val c = LocalCyberColors.current
    val itLang = state.settings.language == AppLanguage.ITALIAN
    var url by remember(state.serverUrl) { mutableStateOf(state.serverUrl) }
    var user by remember(state.username) { mutableStateOf(state.username) }
    var pass by remember { mutableStateOf("") }
    var allowSelfSigned by remember(state.acceptInvalidCerts) { mutableStateOf(state.acceptInvalidCerts) }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 156.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp)
    ) {
        item {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column {
                    Text("CONFIGURAZIONE CORE", style = MaterialTheme.typography.labelSmall, color = c.primary)
                    Text(if (itLang) "Impostazioni" else "Settings", style = MaterialTheme.typography.headlineMedium, color = c.onSurface)
                }
                AudioQualityBadge(if (state.isOnline) "Online • ${state.latencyMs}ms" else "Offline")
            }
        }

        // Card 1: Server Navidrome (`mobile_impostazioni` exact section)
        item {
            GlassSurfaceCard(cornerRadius = 16.dp, modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text("Server Navidrome", style = MaterialTheme.typography.titleMedium, color = c.onSurface)
                        TextButton(onClick = { vm.logout() }) {
                            Text(if (itLang) "Esci" else "Logout", color = c.error)
                        }
                    }
                    CyberTextField(url, { url = it }, "URL del server *", "http://navidrome:4533", Icons.Default.Link)
                    CyberTextField(user, { user = it }, "Utente", "Username", Icons.Default.Person)
                    CyberTextField(pass, { pass = it }, "Password", "•••••••• (invariata)", Icons.Default.Lock, isPassword = true)

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(
                            if (itLang) "Certificati HTTPS self-signed" else "Self-signed HTTPS",
                            style = MaterialTheme.typography.labelMedium,
                            color = c.onSurface
                        )
                        Switch(checked = allowSelfSigned, onCheckedChange = { allowSelfSigned = it })
                    }

                    if (state.statusMessage.isNotBlank()) {
                        Text(
                            state.statusMessage,
                            style = MaterialTheme.typography.bodySmall,
                            color = if (state.statusIsError) c.error else c.tertiary
                        )
                    }

                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(
                            onClick = { vm.testConnection(url, user, pass, allowSelfSigned) },
                            modifier = Modifier.weight(1f).height(44.dp),
                            shape = CircleShape
                        ) {
                            Text(if (itLang) "Prova connessione" else "Test", color = c.onSurface)
                        }
                        PrimaryGradientPillButton(
                            text = if (itLang) "Salva" else "Save",
                            icon = Icons.Default.Check,
                            modifier = Modifier.weight(1f),
                            onClick = { vm.saveAndConnect(url, user, pass, allowSelfSigned) }
                        )
                    }
                }
            }
        }

        // Card 2: Qualità Audio, Streaming, Equalizzatore & Prefetch
        item {
            GlassSurfaceCard(cornerRadius = 16.dp, modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(
                        if (itLang) "Qualità Audio & Streaming" else "Audio Quality & Streaming",
                        style = MaterialTheme.typography.titleMedium,
                        color = c.onSurface
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        val presets = listOf(
                            AudioQualityPreset.LOSSLESS_ORIGINAL to "FLAC",
                            AudioQualityPreset.HIGH320 to "320 kbps",
                            AudioQualityPreset.AUTO192 to "Auto"
                        )
                        presets.forEach { (preset, label) ->
                            FilterPillChip(
                                label = label,
                                selected = state.settings.streamQuality == preset,
                                onClick = {
                                    vm.updateSettings { it.copy(streamQuality = preset, downloadQuality = preset) }
                                }
                            )
                        }
                    }

                    SettingToggleRow(
                        title = if (itLang) "Precaricamento (Prefetch 3 brani)" else "Prefetch next 3 tracks",
                        subtitle = if (itLang) "Scarica in anticipo i 3 brani successivi della coda" else "Caches next 3 queue tracks on disk",
                        checked = state.settings.prefetchEnabled,
                        onToggle = { v -> vm.updateSettings { it.copy(prefetchEnabled = v) } }
                    )

                    SettingToggleRow(
                        title = if (itLang) "Solo Wi-Fi" else "Wi-Fi Only",
                        subtitle = if (itLang) "Sospende download e prefetch su rete dati mobile" else "Restricts downloads & prefetch to Wi-Fi",
                        checked = state.settings.wifiOnly,
                        onToggle = { v -> vm.updateSettings { it.copy(wifiOnly = v) } }
                    )

                    PrimaryGradientPillButton(
                        text = if (itLang) "Equalizzatore Grafico a 10 Bande" else "10-Band Graphic Equalizer",
                        icon = Icons.Default.Equalizer,
                        modifier = Modifier.fillMaxWidth(),
                        onClick = onOpenEqualizer
                    )
                }
            }
        }

        // Card 3: Cache LRU & Archiviazione
        item {
            val usedMb = (state.storageStats?.cacheUsedBytes?.toDouble() ?: 0.0) / (1024.0 * 1024.0)
            val limitMb = state.settings.cacheLimitMb.toDouble().coerceAtLeast(1.0)
            val ratio = (usedMb / limitMb).toFloat().coerceIn(0f, 1f)

            GlassSurfaceCard(cornerRadius = 16.dp, modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(
                            if (itLang) "Cache & Archiviazione" else "Cache & Storage",
                            style = MaterialTheme.typography.titleMedium,
                            color = c.onSurface
                        )
                        TextButton(onClick = { vm.clearTemporaryCache() }) {
                            Text(if (itLang) "Svuota cache" else "Clear cache", color = c.error)
                        }
                    }
                    Text(
                        String.format("Memoria cache occupata: %.1f MB / %.0f MB", usedMb, limitMb),
                        style = MaterialTheme.typography.labelMedium,
                        color = c.onSurface
                    )
                    LinearProgressIndicator(
                        progress = { ratio },
                        color = c.tertiary,
                        trackColor = c.surfaceHighest,
                        modifier = Modifier.fillMaxWidth()
                    )
                    Row(
                        modifier = Modifier.horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        listOf(512uL, 1024uL, 2048uL, 4096uL).forEach { mb ->
                            FilterPillChip(
                                label = "${mb} MB",
                                selected = state.settings.cacheLimitMb == mb,
                                onClick = { vm.updateSettings { it.copy(cacheLimitMb = mb) } }
                            )
                        }
                    }
                }
            }
        }

        // Card 4: Tema (Cyber-Glass #131317 vs OLED Pure Dark #08070D) & Lingua (IT / EN)
        item {
            GlassSurfaceCard(cornerRadius = 16.dp, modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(
                        if (itLang) "Tema & Lingua" else "Theme & Language",
                        style = MaterialTheme.typography.titleMedium,
                        color = c.onSurface
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterPillChip(
                            label = "Cyber-Glass (#131317)",
                            selected = state.settings.theme == ThemeVariant.CYBER_GLASS,
                            onClick = { vm.updateSettings { it.copy(theme = ThemeVariant.CYBER_GLASS) } }
                        )
                        FilterPillChip(
                            label = "OLED Pure Dark (#08070D)",
                            selected = state.settings.theme == ThemeVariant.OLED_PURE_DARK,
                            onClick = { vm.updateSettings { it.copy(theme = ThemeVariant.OLED_PURE_DARK) } }
                        )
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterPillChip(
                            label = "Italiano",
                            selected = state.settings.language == AppLanguage.ITALIAN,
                            onClick = { vm.updateSettings { it.copy(language = AppLanguage.ITALIAN) } }
                        )
                        FilterPillChip(
                            label = "English",
                            selected = state.settings.language == AppLanguage.ENGLISH,
                            onClick = { vm.updateSettings { it.copy(language = AppLanguage.ENGLISH) } }
                        )
                    }
                    Text(
                        "MusicFlow Android v1.0.0 • Rust navi-core + Media3 + Jetpack Compose",
                        style = MaterialTheme.typography.bodySmall,
                        color = c.outline
                    )
                }
            }
        }
    }
}

@Composable
private fun SettingToggleRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    onToggle: (Boolean) -> Unit
) {
    val c = LocalCyberColors.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(c.surfaceLow.copy(alpha = 0.65f))
            .padding(12.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
            Text(title, style = MaterialTheme.typography.labelMedium, color = c.onSurface)
            Text(subtitle, style = MaterialTheme.typography.bodySmall, color = c.onSurfaceVariant)
        }
        Switch(checked = checked, onCheckedChange = onToggle)
    }
}

@Composable
private fun SectionHeader(title: String) {
    val c = LocalCyberColors.current
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp)
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, color = c.onSurface)
        Box(modifier = Modifier.size(6.dp).clip(CircleShape).background(c.tertiary))
    }
}

@Composable
private fun AlbumTwoColumnRow(albums: List<Album>, vm: MusicFlowViewModel) {
    val c = LocalCyberColors.current
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        albums.chunked(2).forEach { pair ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                pair.forEach { alb ->
                    GlassSurfaceCard(
                        cornerRadius = 16.dp,
                        modifier = Modifier.weight(1f),
                        onClick = { vm.openAlbumDetail(alb.id, false) }
                    ) {
                        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .aspectRatio(1f)
                                    .clip(RoundedCornerShape(12.dp))
                                    .background(c.surfaceHighest)
                            ) {
                                CoverThumbnail(vm.coverUrlFor(alb.coverArt, 300), 220.dp, 0.dp, Modifier.fillMaxSize())
                                AudioQualityBadge(
                                    "FLAC",
                                    modifier = Modifier.align(Alignment.TopStart).padding(8.dp)
                                )
                                Box(
                                    modifier = Modifier
                                        .align(Alignment.BottomEnd)
                                        .padding(8.dp)
                                        .size(38.dp)
                                        .clip(CircleShape)
                                        .background(c.primaryGradient)
                                        .clickable { vm.openAlbumDetail(alb.id, true) },
                                    contentAlignment = Alignment.Center
                                ) {
                                    Icon(Icons.Default.PlayArrow, null, tint = c.onPrimaryContainer)
                                }
                            }
                            Text(
                                alb.name,
                                style = MaterialTheme.typography.labelMedium,
                                fontWeight = FontWeight.Bold,
                                color = c.onSurface,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis
                            )
                            Text(
                                alb.artist,
                                style = MaterialTheme.typography.bodySmall,
                                color = c.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis
                            )
                        }
                    }
                }
                if (pair.size == 1) Spacer(Modifier.weight(1f))
            }
        }
    }
}

@Composable
fun MobileTrackRow(
    track: Track,
    coverUrl: String?,
    badge: String,
    isOffline: Boolean,
    isCurrent: Boolean,
    onClick: () -> Unit,
    onDownload: () -> Unit
) {
    val c = LocalCyberColors.current
    GlassSurfaceCard(
        cornerRadius = 12.dp,
        modifier = Modifier.fillMaxWidth(),
        onClick = onClick
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            CoverThumbnail(coverUrl, 48.dp, 8.dp)
            Column(modifier = Modifier.weight(1f)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(5.dp)
                ) {
                    Text(
                        track.title,
                        style = MaterialTheme.typography.labelMedium,
                        color = if (isCurrent) c.primary else c.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false)
                    )
                    if (isOffline) {
                        Icon(Icons.Default.OfflinePin, null, tint = c.tertiary, modifier = Modifier.size(14.dp))
                    }
                }
                Text(
                    track.artist,
                    style = MaterialTheme.typography.bodySmall,
                    color = c.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
            }
            AudioQualityBadge(badge)
            IconButton(onClick = onDownload, modifier = Modifier.size(34.dp)) {
                Icon(
                    if (isOffline) Icons.Default.DownloadDone else Icons.Default.Download,
                    contentDescription = "Download",
                    tint = if (isOffline) c.tertiary else c.onSurfaceVariant,
                    modifier = Modifier.size(18.dp)
                )
            }
        }
    }
}

@Composable
fun MobileOnlineTrackRow(
    track: OnlineTrack,
    itLang: Boolean,
    errorText: String?,
    onAdd: () -> Unit,
    onPlay: () -> Unit
) {
    val c = LocalCyberColors.current
    val isReady = track.alreadyInLibrary || track.jobStatus == BridgeJobStatus.COMPLETED
    val isBusy = track.jobStatus == BridgeJobStatus.QUEUED ||
        track.jobStatus == BridgeJobStatus.DOWNLOADING ||
        track.jobStatus == BridgeJobStatus.SCANNING
    val isError = track.jobStatus == BridgeJobStatus.ERROR
    val mins = track.durationSecs.toInt() / 60
    val secs = track.durationSecs.toInt() % 60
    val durText = if (track.durationSecs > 0u) "%d:%02d".format(mins, secs) else ""

    GlassSurfaceCard(
        cornerRadius = 12.dp,
        modifier = Modifier.fillMaxWidth(),
        onClick = {
            if (isReady) onPlay() else if (!isBusy) onAdd()
        }
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                CoverThumbnail(track.coverUrl.ifBlank { null }, 48.dp, 8.dp)
                Column(modifier = Modifier.weight(1f)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Text(
                            track.title,
                            style = MaterialTheme.typography.labelMedium,
                            color = c.onSurface,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false)
                        )
                        AudioQualityBadge(
                            if (isReady) (if (itLang) "IN LIBRERIA" else "IN LIBRARY") else "ONLINE"
                        )
                    }
                    val subtitle = buildString {
                        append(track.artist)
                        if (track.album.isNotBlank()) {
                            if (isNotEmpty()) append(" • ")
                            append(track.album)
                        }
                        if (durText.isNotBlank()) {
                            if (isNotEmpty()) append(" • ")
                            append(durText)
                        }
                    }
                    Text(
                        subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = c.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                }

                when {
                    isReady -> {
                        Box(
                            modifier = Modifier
                                .height(34.dp)
                                .clip(CircleShape)
                                .background(c.primaryGradient)
                                .clickable { onPlay() }
                                .padding(horizontal = 12.dp),
                            contentAlignment = Alignment.Center
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(4.dp)
                            ) {
                                Icon(
                                    Icons.Default.PlayArrow,
                                    contentDescription = "Play",
                                    tint = c.onPrimaryContainer,
                                    modifier = Modifier.size(16.dp)
                                )
                                Text(
                                    "Play",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = c.onPrimaryContainer
                                )
                            }
                        }
                    }
                    isBusy -> {
                        val label = when (track.jobStatus) {
                            BridgeJobStatus.QUEUED -> if (itLang) "In coda" else "Queued"
                            BridgeJobStatus.DOWNLOADING -> if (itLang) "Download..." else "Downloading..."
                            BridgeJobStatus.SCANNING -> if (itLang) "Scansione..." else "Scanning..."
                            else -> "..."
                        }
                        Row(
                            modifier = Modifier
                                .height(34.dp)
                                .clip(CircleShape)
                                .background(c.surfaceHigh)
                                .border(1.dp, c.tertiary.copy(alpha = 0.45f), CircleShape)
                                .padding(horizontal = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp)
                        ) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(12.dp),
                                strokeWidth = 1.8.dp,
                                color = c.tertiary
                            )
                            Text(
                                label,
                                style = MaterialTheme.typography.labelSmall,
                                color = c.tertiary
                            )
                        }
                    }
                    else -> {
                        Box(
                            modifier = Modifier
                                .height(34.dp)
                                .clip(CircleShape)
                                .background(if (isError) Brush.linearGradient(listOf(c.errorContainer, c.errorContainer)) else c.primaryGradient)
                                .clickable { onAdd() }
                                .padding(horizontal = 12.dp),
                            contentAlignment = Alignment.Center
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(4.dp)
                            ) {
                                Icon(
                                    if (isError) Icons.Default.Refresh else Icons.Default.Add,
                                    contentDescription = null,
                                    tint = if (isError) c.error else c.onPrimaryContainer,
                                    modifier = Modifier.size(15.dp)
                                )
                                Text(
                                    if (isError) (if (itLang) "Riprova" else "Retry")
                                    else (if (itLang) "Aggiungi" else "Add"),
                                    style = MaterialTheme.typography.labelMedium,
                                    color = if (isError) c.error else c.onPrimaryContainer
                                )
                            }
                        }
                    }
                }
            }

            if (!errorText.isNullOrBlank()) {
                Text(
                    text = errorText,
                    style = MaterialTheme.typography.bodySmall,
                    color = c.error,
                    modifier = Modifier.padding(start = 4.dp)
                )
            }
        }
    }
}

@Composable
fun CoverThumbnail(
    url: String?,
    size: androidx.compose.ui.unit.Dp,
    radius: androidx.compose.ui.unit.Dp,
    modifier: Modifier = Modifier
) {
    val c = LocalCyberColors.current
    val context = androidx.compose.ui.platform.LocalContext.current
    val imageRequest = remember(url) {
        if (url.isNullOrBlank()) {
            null
        } else {
            coil.request.ImageRequest.Builder(context)
                .data(url)
                .memoryCacheKey(url)
                .diskCacheKey(url)
                .crossfade(false)
                .build()
        }
    }
    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(radius))
            .background(c.surfaceHighest),
        contentAlignment = Alignment.Center
    ) {
        if (imageRequest != null) {
            AsyncImage(
                model = imageRequest,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize()
            )
        } else {
            Icon(Icons.Default.Album, null, tint = c.primary)
        }
    }
}
