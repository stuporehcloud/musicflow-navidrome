---
name: Cyber-Glass Audio
colors:
  surface: '#131317'
  surface-dim: '#131317'
  surface-bright: '#39393d'
  surface-container-lowest: '#0e0e12'
  surface-container-low: '#1b1b1f'
  surface-container: '#1f1f24'
  surface-container-high: '#2a292e'
  surface-container-highest: '#353439'
  on-surface: '#e4e1e7'
  on-surface-variant: '#d0c2d5'
  inverse-surface: '#e4e1e7'
  inverse-on-surface: '#303034'
  outline: '#998d9e'
  outline-variant: '#4d4353'
  surface-tint: '#e0b6ff'
  primary: '#e0b6ff'
  on-primary: '#4c007d'
  primary-container: '#9d4edd'
  on-primary-container: '#fffdff'
  inverse-primary: '#8433c4'
  secondary: '#dbb8ff'
  on-secondary: '#470083'
  secondary-container: '#6807ba'
  on-secondary-container: '#d0a6ff'
  tertiary: '#00dfc1'
  on-tertiary: '#00382f'
  tertiary-container: '#008471'
  on-tertiary-container: '#f7fffb'
  error: '#ffb4ab'
  on-error: '#690005'
  error-container: '#93000a'
  on-error-container: '#ffdad6'
  primary-fixed: '#f2daff'
  primary-fixed-dim: '#e0b6ff'
  on-primary-fixed: '#2e004e'
  on-primary-fixed-variant: '#6a0baa'
  secondary-fixed: '#efdbff'
  secondary-fixed-dim: '#dbb8ff'
  on-secondary-fixed: '#2b0052'
  on-secondary-fixed-variant: '#6600b7'
  tertiary-fixed: '#26fedc'
  tertiary-fixed-dim: '#00dfc1'
  on-tertiary-fixed: '#00201a'
  on-tertiary-fixed-variant: '#005144'
  background: '#131317'
  on-background: '#e4e1e7'
  surface-variant: '#353439'
typography:
  display-hero:
    fontFamily: Plus Jakarta Sans
    fontSize: 56px
    fontWeight: '800'
    lineHeight: 64px
    letterSpacing: -0.03em
  display-hero-mobile:
    fontFamily: Plus Jakarta Sans
    fontSize: 36px
    fontWeight: '800'
    lineHeight: 44px
    letterSpacing: -0.02em
  headline-lg:
    fontFamily: Plus Jakarta Sans
    fontSize: 32px
    fontWeight: '700'
    lineHeight: 40px
    letterSpacing: -0.02em
  headline-lg-mobile:
    fontFamily: Plus Jakarta Sans
    fontSize: 24px
    fontWeight: '700'
    lineHeight: 32px
    letterSpacing: -0.01em
  headline-md:
    fontFamily: Plus Jakarta Sans
    fontSize: 22px
    fontWeight: '600'
    lineHeight: 28px
    letterSpacing: -0.01em
  headline-sm:
    fontFamily: Plus Jakarta Sans
    fontSize: 18px
    fontWeight: '600'
    lineHeight: 24px
  body-lg:
    fontFamily: Inter
    fontSize: 16px
    fontWeight: '400'
    lineHeight: 24px
  body-md:
    fontFamily: Inter
    fontSize: 14px
    fontWeight: '400'
    lineHeight: 20px
  body-sm:
    fontFamily: Inter
    fontSize: 12px
    fontWeight: '400'
    lineHeight: 16px
  label-md:
    fontFamily: Inter
    fontSize: 13px
    fontWeight: '600'
    lineHeight: 16px
    letterSpacing: 0.01em
  label-sm:
    fontFamily: Inter
    fontSize: 11px
    fontWeight: '600'
    lineHeight: 14px
    letterSpacing: 0.03em
  badge-mono:
    fontFamily: Inter
    fontSize: 10px
    fontWeight: '700'
    lineHeight: 12px
    letterSpacing: 0.08em
rounded:
  sm: 0.5rem
  DEFAULT: 1rem
  md: 1.5rem
  lg: 2rem
  xl: 3rem
  full: 9999px
spacing:
  gutter: 1.5rem
  gutter-mobile: 0.75rem
  margin: 2rem
  margin-mobile: 1rem
  space-xs: 0.25rem
  space-sm: 0.5rem
  space-md: 1rem
  space-lg: 1.5rem
  space-xl: 2.5rem
---

## Brand & Style
The design system establishes an immersive, nocturnal acoustic environment tailored for audiophiles, electronic music explorers, and next-generation sonic creators. The interface recedes into absolute dark space, positioning visual album art, dynamic waveforms, and sonic metadata as luminous focal points.

The aesthetic fuses **Glassmorphism** with **Cybernetic Minimalism**:
- Translucent, light-refracting frosted planes layered against void-level charcoal depths.
- Precise, thin micro-luminescent borders (1px with 10% white luminance) defining functional thresholds without adding visual mass.
- Controlled atmospheric energy: neon violet and purple optical halation radiating gently behind active play states, album artwork, and primary catalysts.
- Tactile high-precision elements: tactile pill surfaces, laser-etched badges, and high-frequency type rendering that mirror modern, precision-machined audio hardware.

## Colors
The palette leverages a high-contrast cosmic substrate punctuated by ultra-saturated chromatic accents:

- **Neutral Canvas (`#0A0A0E`)**: Deep space charcoal substrate absorbing harsh glare and maximizing contrast for album assets.
- **Primary Violet (`#9D4EDD`)**: The primary signal wavelength; deployed across key interactive triggers, playback scrubber heads, and glow emissions.
- **Secondary Ultraviolet (`#7928CA`)**: Deeper spectral tone paired in linear gradients with the primary violet to produce kinetic visual tension.
- **Tertiary Cyan (`#00F5D4`)**: High-fidelity indicator reserved exclusively for active audio streaming status, lossless data pipes (FLAC/Master), and reactive visualizer frequencies.
- **Glass Shading Matrix**:
  - Base Glass: `rgba(255, 255, 255, 0.03)` with `backdrop-filter: blur(20px)`
  - Elevated Glass: `rgba(255, 255, 255, 0.07)` with `backdrop-filter: blur(32px)`
  - Glass Stroke: `rgba(255, 255, 255, 0.10)`
  - High-Luminance Foreground: `rgba(255, 255, 255, 0.96)` for primary text; `rgba(255, 255, 255, 0.60)` for secondary metadata.

## Typography
Typographic scale relies on geometric structural clarity and rapid legibility against dark luminous surfaces:

- **Display & Headlines (`Plus Jakarta Sans`)**: Delivers rounded, welcoming contemporary geometry with custom negative tracking at massive scales to retain density and graphic authority.
- **Body & Functional UI (`Inter`)**: Deployed for high information density, tabular track listings, and dynamic timestamps due to its neutral proportions and robust vertical metrics.
- **Metadata Badges (`badge-mono`)**: Styled in uppercase with wider tracking (`0.08em`) to mimic physical hardware engravings found on studio monitor DACs and high-end amplifiers.

## Layout & Spacing
The layout adheres to a flexible fluid grid constrained by persistent contextual docking zones:

- **Desktop (12 Columns)**: Max-width 1680px with fixed persistent glass panels: a 260px left navigation rail, flexible core streaming canvas, and a 320px expandable "Now Playing" contextual visualizer drawer. Gutters scale at `1.5rem` (`24px`).
- **Tablet (8 Columns)**: Left navigation condenses to a 72px icon rail. "Now Playing" condenses to a persistent bottom glass bar.
- **Mobile (4 Columns)**: 100% fluid view bounded by `1rem` safe-area canvas margins. Main navigation transforms into an ultra-frosted bottom floating pill dock; the audio player docks 8px above the nav dock.
- **Rhythm**: All layout blocks and inner component margins utilize a strict 4px/8px incremental base module (`space-xs` through `space-xl`).

## Elevation & Depth
Depth is created without harsh drop shadows. Instead, it relies on optical physics: refraction, translucency, and spectral back-lighting.

- **Layer 0 (Canvas Void)**: Base deep space background (`#0A0A0E`) with fixed ambient radial mesh gradients (`#9D4EDD` at 12% opacity, `#7928CA` at 8% opacity) fixed in the upper viewport quadrants.
- **Layer 1 (Recessed/Track Surfaces)**: Background cards, unselected tracks, and table rows use `rgba(255, 255, 255, 0.02)` without border or minimal `rgba(255, 255, 255, 0.04)`.
- **Layer 2 (Floating Glass Panels)**: Main sidebars, header bars, and persistent cards utilize `rgba(255, 255, 255, 0.05)`, backdrop blur of `24px`, and a 1px perimeter outline of `rgba(255, 255, 255, 0.10)`.
- **Layer 3 (Modals, Overlays & Player Cockpit)**: Floating glass islands with `rgba(18, 18, 26, 0.75)`, backdrop blur of `40px`, and an outer ambient cast: `0 16px 40px -10px rgba(0, 0, 0, 0.60), 0 0 24px -4px rgba(157, 78, 221, 0.18)`.
- **Active Radiant Glow**: Interactive elements in active or focused states receive a localized blurred aura: `box-shadow: 0 0 20px 2px rgba(157, 78, 221, 0.40)`.

## Shapes
The design system defaults to a hyper-fluid pill aesthetic (`roundedness: 3`).

- **Filters & Badges**: Fully rounded stadium pills (`border-radius: 9999px`) provide sleek tactile affordance.
- **Content Cards & Album Containers**: Large corner radius (`1.5rem` / `24px` desktop, `1rem` / `16px` mobile) to create smooth, liquid surfaces that feel soft against stark typographic grids.
- **Micro UI (Checkboxes, Toggles, Steppers)**: Unified pill profiles with high roundedness to contrast with dense tabular track information.

## Components

### Buttons
- **Primary Play / Action**: Gradient fill from `linear-gradient(135deg, #9D4EDD 0%, #7928CA 100%)`. High-contrast white text/icon. State hover adds a radiant neon halo: `box-shadow: 0 0 24px rgba(157, 78, 221, 0.5)`. Shape is full pill (`rounded-full`).
- **Glass Secondary**: Fill of `rgba(255, 255, 255, 0.06)`, border of `1px solid rgba(255, 255, 255, 0.12)`, hover state transitions to `rgba(255, 255, 255, 0.14)` and border `rgba(255, 255, 255, 0.25)`.
- **Icon Actions**: Floating circular glass nodes (`40px` or `48px`), centering crisp glyphs at 80% opacity, transitioning to 100% with primary violet rim light on interaction.

### Chips & Pill Filters
- Height `34px`, padding `0 16px`. Default state is translucent glass (`rgba(255, 255, 255, 0.05)`) with `rgba(255, 255, 255, 0.10)` stroke.
- Selected state turns fully opaque or solid gradient violet with ambient drop glow, shifting text color to high-luminance white.

### Audio Metadata Badges (FLAC, Hi-Res, Dolby Atmos)
- Compact, high-precision indicators: height `18px`, padding `0 6px`, border-radius `4px`.
- **FLAC / Hi-Res**: Micro glass chassis with high-frequency accent border in tertiary cyan (`rgba(0, 245, 212, 0.3)`), cyan text (`#00F5D4`), font style `badge-mono`.
- **Dolby Atmos**: Monochromatic glass chassis with `rgba(255, 255, 255, 0.15)` border and crisp neutral white text.

### Track List & Table Rows
- Grid layout: Index / Playing Equalizer (32px), Title & Artist (fluid), Album Name (fluid, hidden on mobile), Time Duration (60px), Quality Badge (64px), Context Menu (32px).
- Rest state is transparent. Hover triggers a smooth transition to `rgba(255, 255, 255, 0.04)` with rounded corner geometry (`12px`).
- Active/Playing row activates violet text highlight and animated tertiary cyan mini-equalizer bars.

### Input Fields & Search Bars
- Glass capsule input with `backdrop-filter: blur(16px)`, fill `rgba(255, 255, 255, 0.04)`, stroke `1px solid rgba(255, 255, 255, 0.10)`.
- Focus shifts the stroke to `1px solid #9D4EDD` accompanied by an internal and external soft purple optical glow.

### Media Cards (Album & Playlist Cards)
- Outer container consists of an elevated glass pedestal with `padding: 12px` and `border-radius: 20px`.
- Internal artwork container features an 1:1 aspect ratio with subtle internal shadow to separate artwork boundaries from the glass frame.
- Floating quick-play button surfaces on hover via an upward translate and scale transition, accompanied by dynamic radial glow based on dominant album palette.