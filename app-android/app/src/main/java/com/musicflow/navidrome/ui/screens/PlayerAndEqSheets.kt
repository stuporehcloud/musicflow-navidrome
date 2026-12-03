package com.musicflow.navidrome.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import com.musicflow.navidrome.ui.theme.*
import com.musicflow.navidrome.viewmodel.MobileUiState
import com.musicflow.navidrome.viewmodel.MusicFlowViewModel
import uniffi.navi_core.RepeatMode
import kotlin.math.roundToInt

/**
 * Full-Screen Cyber-Glass Audio Player + Queue, Synced Lyrics & 10-Band Equalizer triggers.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FullScreenPlayerSheet(
    state: MobileUiState,
    vm: MusicFlowViewModel,
    onDismiss: () -> Unit,
    onOpenQueue: () -> Unit,
    onOpenLyrics: () -> Unit,
    onOpenEqualizer: () -> Unit
) {
    val c = LocalCyberColors.current
    val curTrack = state.queue.getOrNull(state.currentIndex) ?: return

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = c.surface,
        dragHandle = { BottomSheetDefaults.DragHandle(color = c.outline) }
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 24.dp, vertical = 12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(18.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                IconButton(onClick = onDismiss) {
                    Icon(Icons.Default.KeyboardArrowDown, null, tint = c.onSurface)
                }
                AudioQualityBadge(vm.qualityBadge(curTrack))
                IconButton(onClick = { vm.downloadTracks(listOf(curTrack)) }) {
                    Icon(
                        if (state.offlineTrackIds.contains(curTrack.id)) Icons.Default.OfflinePin else Icons.Default.Download,
                        null,
                        tint = if (state.offlineTrackIds.contains(curTrack.id)) c.tertiary else c.onSurfaceVariant
                    )
                }
            }

            // Large Album Cover Art
            CoverThumbnail(
                url = vm.coverUrlFor(curTrack.coverArt, 600),
                size = 280.dp,
                radius = 24.dp
            )

            // Title, Artist & Favorite Heart
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        curTrack.title,
                        style = MaterialTheme.typography.headlineMedium,
                        color = c.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                    Text(
                        "${curTrack.artist} • ${curTrack.album}",
                        style = MaterialTheme.typography.bodyMedium,
                        color = c.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                }
                IconButton(onClick = { vm.toggleStar(curTrack) }) {
                    Icon(
                        if (curTrack.starred) Icons.Default.Favorite else Icons.Default.FavoriteBorder,
                        contentDescription = "Favorite",
                        tint = if (curTrack.starred) c.primary else c.onSurfaceVariant
                    )
                }
            }

            // Scrubber Slider
            val progress = if (state.durationMs > 0L) {
                (state.positionMs.toFloat() / state.durationMs.toFloat()).coerceIn(0f, 1f)
            } else 0f

            Column(modifier = Modifier.fillMaxWidth()) {
                Slider(
                    value = progress,
                    onValueChange = { vm.seekToFraction(it) },
                    colors = SliderDefaults.colors(
                        thumbColor = c.primary,
                        activeTrackColor = c.primaryContainer,
                        inactiveTrackColor = c.surfaceHighest
                    )
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text(formatMs(state.positionMs), style = MaterialTheme.typography.labelSmall, color = c.onSurfaceVariant)
                    Text(formatMs(state.durationMs), style = MaterialTheme.typography.labelSmall, color = c.onSurfaceVariant)
                }
            }

            // Main Transport Controls
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically
            ) {
                IconButton(onClick = { vm.toggleShuffle() }) {
                    Icon(
                        Icons.Default.Shuffle,
                        null,
                        tint = if (state.shuffleOn) c.primary else c.onSurfaceVariant
                    )
                }
                IconButton(onClick = { vm.skipPrevious() }) {
                    Icon(Icons.Default.SkipPrevious, null, tint = c.onSurface, modifier = Modifier.size(34.dp))
                }
                Box(
                    modifier = Modifier
                        .size(64.dp)
                        .clip(CircleShape)
                        .background(c.primaryGradient)
                        .clickable { vm.togglePlayPause() },
                    contentAlignment = Alignment.Center
                ) {
                    Icon(
                        if (state.isPlaying) Icons.Default.Pause else Icons.Default.PlayArrow,
                        contentDescription = "Play/Pause",
                        tint = c.onPrimaryContainer,
                        modifier = Modifier.size(34.dp)
                    )
                }
                IconButton(onClick = { vm.skipNext() }) {
                    Icon(Icons.Default.SkipNext, null, tint = c.onSurface, modifier = Modifier.size(34.dp))
                }
                IconButton(onClick = { vm.cycleRepeatMode() }) {
                    Icon(
                        if (state.repeatMode == RepeatMode.ONE) Icons.Default.RepeatOne else Icons.Default.Repeat,
                        null,
                        tint = if (state.repeatMode != RepeatMode.OFF) c.primary else c.onSurfaceVariant
                    )
                }
            }

            // Bottom Auxiliary Pills (Queue, Lyrics, 10-Band EQ)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly
            ) {
                FilterPillChip("Coda (${state.queue.size})", false, Icons.Default.QueueMusic, onOpenQueue)
                FilterPillChip("Testi", false, Icons.Default.Lyrics, onOpenLyrics)
                FilterPillChip("EQ 10-Band", state.eqSettings.enabled, Icons.Default.Equalizer, onOpenEqualizer)
            }

            Spacer(Modifier.height(8.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueBottomSheet(
    state: MobileUiState,
    vm: MusicFlowViewModel,
    onDismiss: () -> Unit
) {
    val c = LocalCyberColors.current
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = c.surface) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .fillMaxHeight(0.75f)
                .padding(horizontal = 16.dp)
        ) {
            Text(
                "Coda di riproduzione (${state.queue.size})",
                style = MaterialTheme.typography.titleMedium,
                color = c.onSurface,
                modifier = Modifier.padding(bottom = 12.dp)
            )
            LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                itemsIndexed(state.queue) { idx, tr ->
                    val active = idx == state.currentIndex
                    val local = state.offlineTrackIds.contains(tr.id)
                    GlassSurfaceCard(
                        cornerRadius = 12.dp,
                        modifier = Modifier.fillMaxWidth(),
                        onClick = { vm.jumpToQueueIndex(idx) }
                    ) {
                        Row(
                            modifier = Modifier.padding(10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                                    Text(
                                        tr.title,
                                        style = MaterialTheme.typography.labelMedium,
                                        color = if (active) c.primary else c.onSurface,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis
                                    )
                                    if (local) {
                                        Icon(Icons.Default.OfflinePin, null, tint = c.tertiary, modifier = Modifier.size(13.dp))
                                    }
                                }
                                Text(tr.artist, style = MaterialTheme.typography.bodySmall, color = c.onSurfaceVariant, maxLines = 1)
                            }
                            IconButton(onClick = { vm.moveQueueItem(idx, (idx - 1).coerceAtLeast(0)) }, modifier = Modifier.size(28.dp)) {
                                Icon(Icons.Default.KeyboardArrowUp, null, tint = c.onSurfaceVariant)
                            }
                            IconButton(onClick = { vm.moveQueueItem(idx, (idx + 1).coerceAtMost(state.queue.lastIndex)) }, modifier = Modifier.size(28.dp)) {
                                Icon(Icons.Default.KeyboardArrowDown, null, tint = c.onSurfaceVariant)
                            }
                            IconButton(onClick = { vm.removeFromQueue(idx) }, modifier = Modifier.size(28.dp)) {
                                Icon(Icons.Default.Close, null, tint = c.error)
                            }
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LyricsBottomSheet(
    state: MobileUiState,
    onDismiss: () -> Unit
) {
    val c = LocalCyberColors.current
    val lyr = state.currentLyrics
    val activeLineIdx = remember(lyr, state.positionMs) {
        if (lyr == null || !lyr.synced) -1
        else lyr.lines.indexOfLast { (it.startMs ?: Long.MAX_VALUE) <= state.positionMs }
    }

    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = c.surface) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .fillMaxHeight(0.75f)
                .padding(horizontal = 20.dp)
        ) {
            Text("Testi (OpenSubsonic)", style = MaterialTheme.typography.titleMedium, color = c.onSurface)
            Spacer(Modifier.height(12.dp))
            if (lyr == null || lyr.lines.isEmpty()) {
                Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text("Nessun testo disponibile per questo brano.", color = c.onSurfaceVariant)
                }
            } else {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    itemsIndexed(lyr.lines) { idx, line ->
                        val active = idx == activeLineIdx
                        Text(
                            text = line.text,
                            style = if (active) MaterialTheme.typography.titleMedium else MaterialTheme.typography.bodyMedium,
                            fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
                            color = if (active) c.primary else c.onSurfaceVariant
                        )
                    }
                }
            }
        }
    }
}

/**
 * 10-Band Real-Time Graphic Equalizer Sheet (`31 Hz – 16 kHz`, `±12 dB` + Preamp + Custom Presets)
 * Drives `NaviRustEqAudioProcessor` (Rust biquad DSP) in real time without interrupting playback.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EqualizerBottomSheet(
    state: MobileUiState,
    vm: MusicFlowViewModel,
    onDismiss: () -> Unit
) {
    val c = LocalCyberColors.current
    val eq = state.eqSettings
    val bandLabels = listOf("31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k")
    var customName by remember { mutableStateOf("") }

    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = c.surface) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            // Header + On/Off + Reset
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column {
                    Text("Equalizzatore 10 Bande", style = MaterialTheme.typography.titleMedium, color = c.onSurface)
                    Text("Rust Biquad DSP • ±12 dB", style = MaterialTheme.typography.bodySmall, color = c.tertiary)
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TextButton(onClick = {
                        vm.updateEqualizer(
                            eq.copy(preampDb = 0f, gainsDb = List(10) { 0f }, activePresetId = "flat")
                        )
                    }) {
                        Text("Reset", color = c.onSurfaceVariant)
                    }
                    Switch(
                        checked = eq.enabled,
                        onCheckedChange = { vm.updateEqualizer(eq.copy(enabled = it)) }
                    )
                }
            }

            // Presets Horizontal Row
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                state.eqPresets.forEach { preset ->
                    FilterPillChip(
                        label = preset.name,
                        selected = eq.activePresetId == preset.id,
                        onClick = { vm.selectEqPreset(preset) }
                    )
                }
            }

            // Preamp Slider
            Column {
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text("Preamp", style = MaterialTheme.typography.labelMedium, color = c.onSurface)
                    Text(
                        String.format("%+.1f dB", eq.preampDb),
                        style = MaterialTheme.typography.labelMedium,
                        color = c.tertiary
                    )
                }
                Slider(
                    value = eq.preampDb,
                    onValueChange = {
                        val stepped = (it * 2f).roundToInt() / 2f
                        vm.updateEqualizer(eq.copy(preampDb = stepped))
                    },
                    valueRange = -12f..12f,
                    enabled = eq.enabled
                )
            }

            // 10 Vertical Sliders (31 Hz - 16 kHz)
            GlassSurfaceCard(cornerRadius = 16.dp, modifier = Modifier.fillMaxWidth()) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState())
                        .padding(horizontal = 10.dp, vertical = 14.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    bandLabels.forEachIndexed { idx, freq ->
                        val gain = eq.gainsDb.getOrElse(idx) { 0f }
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            modifier = Modifier.width(40.dp)
                        ) {
                            Text(
                                String.format("%+.0f", gain),
                                style = MaterialTheme.typography.labelSmall,
                                color = if (eq.enabled) c.tertiary else c.outline
                            )
                            VerticalComposeSlider(
                                value = gain,
                                enabled = eq.enabled,
                                onValueChange = { v ->
                                    val stepped = (v * 2f).roundToInt() / 2f
                                    val updated = eq.gainsDb.toMutableList().apply {
                                        if (idx in indices) this[idx] = stepped
                                    }
                                    vm.updateEqualizer(eq.copy(gainsDb = updated, activePresetId = "custom"))
                                }
                            )
                            Text(freq, style = MaterialTheme.typography.labelSmall, color = c.onSurfaceVariant)
                        }
                    }
                }
            }

            // Custom Preset Save / Delete
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                OutlinedTextField(
                    value = customName,
                    onValueChange = { customName = it },
                    placeholder = { Text("Nome preset custom", color = c.outline) },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(12.dp)
                )
                PrimaryGradientPillButton(
                    text = "Salva",
                    enabled = customName.isNotBlank(),
                    onClick = {
                        vm.saveCustomEqPreset(customName)
                        customName = ""
                    }
                )
                val activePreset = state.eqPresets.firstOrNull { it.id == eq.activePresetId }
                if (activePreset != null && !activePreset.isBuiltin) {
                    IconButton(onClick = { vm.deleteCustomEqPreset(activePreset.id) }) {
                        Icon(Icons.Default.Delete, null, tint = c.error)
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
        }
    }
}

@Composable
private fun VerticalComposeSlider(
    value: Float,
    enabled: Boolean,
    onValueChange: (Float) -> Unit
) {
    val c = LocalCyberColors.current
    Slider(
        value = value,
        onValueChange = onValueChange,
        valueRange = -12f..12f,
        enabled = enabled,
        colors = SliderDefaults.colors(
            thumbColor = c.primary,
            activeTrackColor = c.primaryContainer,
            inactiveTrackColor = c.surfaceHighest
        ),
        modifier = Modifier
            .graphicsLayer {
                rotationZ = 270f
                transformOrigin = TransformOrigin(0f, 0f)
            }
            .layout { measurable, constraints ->
                val placeable = measurable.measure(
                    Constraints(
                        minWidth = constraints.minHeight,
                        maxWidth = constraints.maxHeight,
                        minHeight = constraints.minWidth,
                        maxHeight = constraints.maxHeight
                    )
                )
                layout(placeable.height, placeable.width) {
                    placeable.place(-placeable.width, 0)
                }
            }
            .width(150.dp)
            .height(38.dp)
    )
}

fun formatMs(ms: Long): String {
    val totalSecs = (ms / 1000L).coerceAtLeast(0L)
    val mins = totalSecs / 60L
    val secs = totalSecs % 60L
    return "%d:%02d".format(mins, secs)
}
