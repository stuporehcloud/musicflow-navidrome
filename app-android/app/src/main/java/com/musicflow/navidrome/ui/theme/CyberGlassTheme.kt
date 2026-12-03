package com.musicflow.navidrome.ui.theme

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.material3.Icon
import androidx.compose.material3.Text

@Immutable
data class CyberGlassColors(
    val canvas: Color,
    val surface: Color,
    val surfaceLow: Color,
    val surfaceContainer: Color,
    val surfaceHigh: Color,
    val surfaceHighest: Color,
    val primary: Color = Color(0xFFE0B6FF),
    val onPrimary: Color = Color(0xFF4C007D),
    val primaryContainer: Color = Color(0xFF9D4EDD),
    val onPrimaryContainer: Color = Color(0xFFFFFDFF),
    val secondary: Color = Color(0xFFDBB8FF),
    val secondaryContainer: Color = Color(0xFF6807BA),
    val tertiary: Color = Color(0xFF00DFC1),
    val tertiaryContainer: Color = Color(0xFF008471),
    val error: Color = Color(0xFFFFB4AB),
    val errorContainer: Color = Color(0xFF93000A),
    val onSurface: Color = Color(0xFFE4E1E7),
    val onSurfaceVariant: Color = Color(0xFFD0C2D5),
    val outline: Color = Color(0xFF998D9E),
    val outlineVariant: Color = Color(0xFF4D4353),
    val glassStroke: Color = Color(0x1AFFFFFF),
    val primaryGradient: Brush = Brush.linearGradient(
        listOf(Color(0xFF9D4EDD), Color(0xFF6807BA))
    ),
    val cacheGradient: Brush = Brush.horizontalGradient(
        listOf(Color(0xFFE0B6FF), Color(0xFF00DFC1))
    )
)

val DefaultCyberGlassColors = CyberGlassColors(
    canvas = Color(0xFF0E0E12),
    surface = Color(0xFF131317),
    surfaceLow = Color(0xFF1B1B1F),
    surfaceContainer = Color(0xFF1F1F24),
    surfaceHigh = Color(0xFF2A292E),
    surfaceHighest = Color(0xFF353439)
)

val OledPureDarkColors = CyberGlassColors(
    canvas = Color(0xFF000000),
    surface = Color(0xFF08070D),
    surfaceLow = Color(0xFF0E0D15),
    surfaceContainer = Color(0xFF14121D),
    surfaceHigh = Color(0xFF1E1C29),
    surfaceHighest = Color(0xFF282636)
)

val LocalCyberColors = staticCompositionLocalOf { DefaultCyberGlassColors }

val CyberTypography = Typography(
    displaySmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.ExtraBold,
        fontSize = 34.sp,
        lineHeight = 40.sp,
        letterSpacing = (-0.5).sp
    ),
    headlineMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Bold,
        fontSize = 24.sp,
        lineHeight = 32.sp,
        letterSpacing = (-0.25).sp
    ),
    titleMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 18.sp,
        lineHeight = 24.sp
    ),
    bodyMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 14.sp,
        lineHeight = 20.sp
    ),
    bodySmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 12.sp,
        lineHeight = 16.sp
    ),
    labelMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 13.sp,
        lineHeight = 16.sp
    ),
    labelSmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Bold,
        fontSize = 10.sp,
        lineHeight = 12.sp,
        letterSpacing = 0.8.sp
    )
)

@Composable
fun MusicFlowCyberTheme(
    oledPureDark: Boolean = false,
    content: @Composable () -> Unit
) {
    val palette = if (oledPureDark) OledPureDarkColors else DefaultCyberGlassColors
    val m3Scheme = darkColorScheme(
        background = palette.surface,
        surface = palette.surface,
        surfaceVariant = palette.surfaceHigh,
        primary = palette.primary,
        onPrimary = palette.onPrimary,
        primaryContainer = palette.primaryContainer,
        onPrimaryContainer = palette.onPrimaryContainer,
        secondary = palette.secondary,
        secondaryContainer = palette.secondaryContainer,
        tertiary = palette.tertiary,
        error = palette.error,
        onBackground = palette.onSurface,
        onSurface = palette.onSurface,
        onSurfaceVariant = palette.onSurfaceVariant,
        outline = palette.outline
    )

    CompositionLocalProvider(LocalCyberColors provides palette) {
        MaterialTheme(
            colorScheme = m3Scheme,
            typography = CyberTypography,
            content = content
        )
    }
}

@Composable
fun GlassSurfaceCard(
    modifier: Modifier = Modifier,
    cornerRadius: Dp = 16.dp,
    onClick: (() -> Unit)? = null,
    content: @Composable () -> Unit
) {
    val c = LocalCyberColors.current
    val shape = RoundedCornerShape(cornerRadius)
    val baseMod = modifier
        .clip(shape)
        .background(c.surfaceContainer.copy(alpha = 0.82f))
        .border(BorderStroke(1.dp, c.glassStroke), shape)
        .let { if (onClick != null) it.clickable(onClick = onClick) else it }

    Box(modifier = baseMod) {
        content()
    }
}

@Composable
fun PrimaryGradientPillButton(
    text: String,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    modifier: Modifier = Modifier,
    onClick: () -> Unit
) {
    val c = LocalCyberColors.current
    val shape = CircleShape
    Box(
        modifier = modifier
            .height(44.dp)
            .clip(shape)
            .background(
                if (enabled) c.primaryGradient
                else Brush.linearGradient(listOf(c.surfaceHigh, c.surfaceHigh))
            )
            .clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 18.dp),
        contentAlignment = Alignment.Center
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.Center
        ) {
            if (icon != null) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    tint = if (enabled) c.onPrimaryContainer else c.outline,
                    modifier = Modifier.size(18.dp)
                )
                Spacer(Modifier.width(6.dp))
            }
            Text(
                text = text,
                style = MaterialTheme.typography.labelMedium,
                color = if (enabled) c.onPrimaryContainer else c.outline
            )
        }
    }
}

@Composable
fun FilterPillChip(
    label: String,
    selected: Boolean,
    icon: ImageVector? = null,
    onClick: () -> Unit
) {
    val c = LocalCyberColors.current
    Box(
        modifier = Modifier
            .height(34.dp)
            .clip(CircleShape)
            .background(
                if (selected) c.primaryGradient
                else Brush.linearGradient(listOf(c.surfaceHigh.copy(alpha = 0.7f), c.surfaceHigh.copy(alpha = 0.7f)))
            )
            .border(
                width = if (selected) 0.dp else 1.dp,
                color = c.glassStroke,
                shape = CircleShape
            )
            .clickable(onClick = onClick)
            .padding(horizontal = 15.dp),
        contentAlignment = Alignment.Center
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (icon != null) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    tint = if (selected) c.onPrimaryContainer else c.onSurfaceVariant,
                    modifier = Modifier.size(15.dp)
                )
                Spacer(Modifier.width(5.dp))
            }
            Text(
                text = label,
                style = MaterialTheme.typography.labelMedium,
                color = if (selected) c.onPrimaryContainer else c.onSurfaceVariant
            )
        }
    }
}

@Composable
fun AudioQualityBadge(label: String, modifier: Modifier = Modifier) {
    val c = LocalCyberColors.current
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(4.dp))
            .background(c.tertiary.copy(alpha = 0.16f))
            .border(1.dp, c.tertiary.copy(alpha = 0.32f), RoundedCornerShape(4.dp))
            .padding(horizontal = 5.dp, vertical = 2.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(
            text = label.uppercase(),
            style = MaterialTheme.typography.labelSmall,
            color = c.tertiary
        )
    }
}
