package com.musicflow.navidrome

import android.Manifest
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.musicflow.navidrome.ui.screens.*
import com.musicflow.navidrome.ui.theme.*
import com.musicflow.navidrome.viewmodel.MusicFlowViewModel
import uniffi.navi_core.AppLanguage
import uniffi.navi_core.ThemeVariant

class MainActivity : ComponentActivity() {

    private val vm: MusicFlowViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        )
        super.onCreate(savedInstanceState)

        setContent {
            val state by vm.state.collectAsStateWithLifecycle()

            // Request notification permission on Android 13+ for playback & download foreground notifications
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                val permLauncher = rememberLauncherForActivityResult(
                    ActivityResultContracts.RequestPermission()
                ) {}
                LaunchedEffect(Unit) {
                    permLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                }
            }

            MusicFlowCyberTheme(oledPureDark = state.settings.theme == ThemeVariant.OLED_PURE_DARK) {
                if (!state.loggedIn) {
                    MobileLoginScreen(
                        state = state,
                        onTestConnection = { u, usr, p, s -> vm.testConnection(u, usr, p, s) },
                        onConnect = { u, usr, p, s -> vm.saveAndConnect(u, usr, p, s) }
                    )
                } else {
                    MobileMainShell(state = state, vm = vm)
                }
            }
        }
    }
}

@Composable
private fun MobileMainShell(
    state: com.musicflow.navidrome.viewmodel.MobileUiState,
    vm: MusicFlowViewModel
) {
    val c = LocalCyberColors.current
    val itLang = state.settings.language == AppLanguage.ITALIAN
    var selectedTab by remember { mutableIntStateOf(0) } // 0=Home, 1=Cerca, 2=Libreria, 3=Impostazioni
    var libraryInitialSection by remember { mutableIntStateOf(0) }

    var showFullPlayer by remember { mutableStateOf(false) }
    var showQueueSheet by remember { mutableStateOf(false) }
    var showLyricsSheet by remember { mutableStateOf(false) }
    var showEqSheet by remember { mutableStateOf(false) }

    val tabTitles = listOf(
        "Home",
        if (itLang) "Cerca" else "Search",
        if (itLang) "Libreria" else "Library",
        if (itLang) "Impostazioni" else "Settings"
    )

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(c.surface)
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            // Fixed Top Header (`designmobile` h-16 top bar)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(c.surface.copy(alpha = 0.88f))
                    .statusBarsPadding()
                    .height(60.dp)
                    .padding(horizontal = 12.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Box(
                        modifier = Modifier
                            .size(36.dp)
                            .clip(CircleShape)
                            .background(c.primaryContainer.copy(alpha = 0.22f)),
                        contentAlignment = Alignment.Center
                    ) {
                        Icon(Icons.Default.GraphicEq, null, tint = c.primary, modifier = Modifier.size(20.dp))
                    }
                    Text(
                        tabTitles[selectedTab],
                        style = MaterialTheme.typography.titleMedium,
                        color = c.onSurface
                    )
                }

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    IconButton(onClick = { showEqSheet = true }) {
                        Icon(
                            Icons.Default.Equalizer,
                            contentDescription = "Equalizer",
                            tint = if (state.eqSettings.enabled) c.tertiary else c.onSurfaceVariant
                        )
                    }
                    Box(
                        modifier = Modifier
                            .size(32.dp)
                            .clip(CircleShape)
                            .background(c.primary),
                        contentAlignment = Alignment.Center
                    ) {
                        Icon(Icons.Default.Person, null, tint = c.onPrimary, modifier = Modifier.size(18.dp))
                    }
                }
            }

            // Tab Content Area
            Box(modifier = Modifier.weight(1f)) {
                when (selectedTab) {
                    0 -> MobileHomeScreen(
                        state = state,
                        vm = vm,
                        onOpenLibrarySongs = {
                            libraryInitialSection = 3
                            selectedTab = 2
                        }
                    )
                    1 -> MobileSearchScreen(state = state, vm = vm)
                    2 -> MobileLibraryScreen(
                        state = state,
                        vm = vm,
                        initialSection = libraryInitialSection
                    )
                    3 -> MobileSettingsScreen(
                        state = state,
                        vm = vm,
                        onOpenEqualizer = { showEqSheet = true }
                    )
                }
            }
        }

        // Bottom Floating Mini-Player + Bottom Tab Bar (`designmobile` exact docking)
        Column(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
        ) {
            val currentTrack = state.queue.getOrNull(state.currentIndex)
            if (currentTrack != null) {
                GlassSurfaceCard(
                    cornerRadius = 16.dp,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    onClick = { showFullPlayer = true }
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween
                    ) {
                        Row(
                            modifier = Modifier.weight(1f),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp)
                        ) {
                            CoverThumbnail(vm.coverUrlFor(currentTrack.coverArt, 128), 44.dp, 8.dp)
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    currentTrack.title,
                                    style = MaterialTheme.typography.labelMedium,
                                    color = c.onSurface,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis
                                )
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                                ) {
                                    AudioQualityBadge(vm.qualityBadge(currentTrack))
                                    Text(
                                        currentTrack.artist,
                                        style = MaterialTheme.typography.bodySmall,
                                        color = c.onSurfaceVariant,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis
                                    )
                                }
                            }
                        }

                        Row(verticalAlignment = Alignment.CenterVertically) {
                            IconButton(onClick = { vm.toggleStar(currentTrack) }) {
                                Icon(
                                    if (currentTrack.starred) Icons.Default.Favorite else Icons.Default.FavoriteBorder,
                                    contentDescription = "Favorite",
                                    tint = if (currentTrack.starred) c.primary else c.onSurfaceVariant
                                )
                            }
                            Box(
                                modifier = Modifier
                                    .size(44.dp)
                                    .clip(CircleShape)
                                    .background(c.primaryGradient)
                                    .clickable { vm.togglePlayPause() },
                                contentAlignment = Alignment.Center
                            ) {
                                Icon(
                                    if (state.isPlaying) Icons.Default.Pause else Icons.Default.PlayArrow,
                                    contentDescription = "Play/Pause",
                                    tint = c.onPrimaryContainer
                                )
                            }
                        }
                    }
                }
            }

            // Bottom Tab Dock (`Home`, `Cerca`, `Libreria`, `Impostazioni`)
            NavigationBar(
                containerColor = c.canvas.copy(alpha = 0.94f),
                tonalElevation = 0.dp
            ) {
                val items = listOf(
                    Triple(0, tabTitles[0], Icons.Default.Home),
                    Triple(1, tabTitles[1], Icons.Default.Search),
                    Triple(2, tabTitles[2], Icons.Default.QueueMusic),
                    Triple(3, tabTitles[3], Icons.Default.Settings)
                )
                items.forEach { (idx, title, icon) ->
                    val active = selectedTab == idx
                    NavigationBarItem(
                        selected = active,
                        onClick = {
                            if (idx == 2) vm.closeCollectionDetail()
                            selectedTab = idx
                        },
                        icon = { Icon(icon, contentDescription = title) },
                        label = {
                            Text(
                                title,
                                fontWeight = if (active) FontWeight.Bold else FontWeight.SemiBold
                            )
                        },
                        colors = NavigationBarItemDefaults.colors(
                            selectedIconColor = c.primary,
                            selectedTextColor = c.primary,
                            unselectedIconColor = c.onSurfaceVariant,
                            unselectedTextColor = c.onSurfaceVariant,
                            indicatorColor = Color.Transparent
                        )
                    )
                }
            }
        }
    }

    if (showFullPlayer) {
        FullScreenPlayerSheet(
            state = state,
            vm = vm,
            onDismiss = { showFullPlayer = false },
            onOpenQueue = { showQueueSheet = true },
            onOpenLyrics = { showLyricsSheet = true },
            onOpenEqualizer = { showEqSheet = true }
        )
    }
    if (showQueueSheet) {
        QueueBottomSheet(state = state, vm = vm, onDismiss = { showQueueSheet = false })
    }
    if (showLyricsSheet) {
        LyricsBottomSheet(state = state, onDismiss = { showLyricsSheet = false })
    }
    if (showEqSheet) {
        EqualizerBottomSheet(state = state, vm = vm, onDismiss = { showEqSheet = false })
    }
}
