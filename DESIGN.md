# DESIGN.md — Notchly Design System

Notchly's design language is **ultra-minimalist, Apple-inspired Liquid Glass** (evoking iOS 26 / macOS Tahoe): calm when idle, physically alive in motion, and optically honest on top of any Windows 11 wallpaper or window.

---

## 1. Core Design Principles

1. **Physical Glass, Not Flat Blur:** Every glass surface behaves like a sculpted optical lens — subtle Snell refraction along rounded squircle rims, delicate specular edge highlights, and smooth chromatic dispersion without neon gimmickry.
2. **Quiet by Default, Expressive on Demand:** When nothing is happening, the Notch, Top Bar, Dock, and Widgets recede gracefully into the desktop. Color, motion, and expansion appear only to communicate real state (music, calls, alerts, interactions).
3. **One Cohesive Visual Language:** Notch, Top Status Bar, Custom Dock, Desktop Widgets, Spotlight Launcher, and Settings share identical corner geometry, spacing cadence, typography hierarchy, and spring feel.
4. **Legibility First (WCAG Guardrails):** Adaptive text/icon luminance automatically responds to the backdrop under each surface. Never sacrifice readability for translucency.
5. **Motion with Purpose & Respect:** Smooth analytic springs and liquid *smooth-union* merging/splitting make transitions tactile; Windows **Reduced Motion** immediately switches to calm cross-fades with zero wobble or bounce.

---

## 2. Materials & Surface Presets

Every major surface (Notch, Top Bar, Dock, Widgets, Launcher) supports a curated set of materials powered by `al1h3n/liquid-rust`:

| Preset | Visual Character | Use Case |
|---|---|---|
| **Liquid Clear** *(Signature)* | High optical clarity, crisp refractive squircle bevel, delicate specular rim, subtle chromatic edge. | Showcase look over rich wallpapers or Live Glass. |
| **Liquid Frosted** *(Default)* | Balanced optical frost + smooth rim refraction + gentle tint for effortless daily readability. | Best default for all wallpapers and high-density text. |
| **Obsidian Glass** | Deep charcoal smoked glass with crisp micro-hairline rim and high-contrast light glyphs. | Distraction-free dark workspaces & OLED laptops. |
| **Soft Light** | Airy milky daylight glass with dark ink typography and soft ambient elevation shadow. | Light mode desktops & bright wallpapers. |
| **Solid Minimal** | Pure matte dark/light (or true AMOLED black) with subtle 1 px hairline edge; cheapest to render. | Ultra-minimalists & low-power / battery-saver mode. |
| **Bare** *(Widgets only)* | No glass card at all — typography & minimal indicators float directly over the wallpaper with auto-adaptive contrast and soft drop shadow. | Clean editorial desktop setups. |

### Adaptive Tinting & Lighting
* **Wallpaper Accent Extraction:** Samples dominant clean accent colors from the current wallpaper (or live wallpaper frame) with saturation clamping so text stays readable.
* **Contextual Tinting:**
  * *Now Playing:* Subtle bloom & rim accent derived from current album artwork, smoothly cross-fading between tracks.
  * *Alerts / Status:* Semantic rings/rims — soft green (charging / agent done), warm amber/orange (mic active / AI agent waiting for approval / low battery), crimson (muted / critical warning), sky blue (active connection / weather).
* **Backdrop Modes:**
  * *Live Glass (Default on Windows 11 WGC):* Real-time GPU-to-GPU capture of whatever app or desktop wallpaper is behind Notchly surfaces (`IsBorderRequired = false`), with a 64-point shimmer diff filter (`0% GPU` when static) and automatic pause when fullscreen or hidden. Toggleable anytime in **Controls → Live Glass** or the System Tray menu.
  * *Wallpaper-Sampled Glass (Fallback / Low-Power Toggle):* Zero per-frame capture cost; samples static Windows wallpaper (including `TranscodedWallpaper` fallback) and remains visible in standard screenshots.

---

## 3. Geometry, Spacing & Grid System

### Squircle & Radii Tokens
* Use continuous curvature (**squircle / superellipse**) corners via SDF wherever `liquid-rust` renders glass:
  * **Collapsed Notch / Side Bubble:** Full pill (`radius = height / 2`) — compact `164 × 30 pt` (Clock), `232 × 32 pt` (Media), `184 × 30 pt` (Focus), `204 × 32 pt` (Toast) floating `6 pt` below top edge, or flush top-edge **Notch** / **Drop** profile.
  * **Expanded Notch Panel:** `476 × 262 pt` panel (`520 × 320 pt` canvas) with `26 pt` outer squircle radius, `14 pt` outer margin, and `12 pt` concentric inner card radius (`R_inner = R_outer - margin`).
  * **Top Status Bar:** `0 px` full-width edge-to-edge bar OR `12 px` floating glass bar (user toggle).
  * **Custom Dock:** `20 px`–`24 px` squircle container, icon tiles `12 px`–`14 px` squircle.
  * **Desktop Widgets:** `22 px` squircle radius, uniform `16 px` internal padding.
  * **Spotlight Launcher:** `20 px` squircle radius.

### Desktop Widget Grid
All Desktop Widgets snap to a single harmonious grid (inspired by macOS / iOS widget proportions):
* **Base Unit:** `160 px` cell, `16 px` gutter/snap step (hold `Alt` while dragging for free positioning).
* **Standard Sizes:**
  * **Small:** `160 × 160 px` (1×1)
  * **Medium:** `336 × 160 px` (2×1)
  * **Wide:** `512 × 160 px` (3×1)
  * **Large:** `336 × 336 px` (2×2)

---

## 4. Motion & Spring Physics

All geometric transitions run on analytic spring physics (aligned with `liquid-rust`'s Apple-style `duration` + `bounce` parameters):

| Interaction | Duration | Bounce | Visual Feel |
|---|---|---|---|
| **Notch Expand / Collapse** | `0.42 s` | `0.18` (open) / `0.0` (close) | Snappy organic pop when opening; calm crisp settle when closing. |
| **Live Activity Arrival** | `0.38 s` | `0.22` | Subtle liquid swell, redirects mid-flight without jitter. |
| **Side Bubble Split / Merge** | `0.44 s` | `0.16` | Smooth-union SDF liquid neck stretches, detaches, and re-absorbs seamlessly. |
| **Dock Hover Magnification** | `0.22 s` | `0.12` | Responsive Gaussian-weighted icon scale with smooth neighbor displacement. |
| **Tab / Content Cross-fade** | `0.18 s` | `0.0` | Clean opacity + subtle `4 px` vertical slide. |

* **Settle Threshold:** Springs immediately sleep when delta `< 0.25 px` and velocity `< 0.5 px/s`, dropping GPU render rate back to `0 FPS` (idle).

---

## 5. Typography & Multi-Language (i18n) Rules

* **Primary UI Font Stack (Windows 11 Native):**
  * Latin / UI: `Segoe UI Variable` (Text / Display optical axes) with crisp fallback to `Inter` if bundled.
  * Numerals (Clocks, Battery %, CPU/GPU, Timers, Seekbar): Always use **tabular numerals (`tnum`)** so ticking numbers never jitter horizontally.
  * Monospace (System metrics, Terminal clock, Coding Agent paths): `Cascadia Mono` / `Consolas`.
  * **CJK & Global Scripts (Mandarin, Japanese, Korean, etc.):** Automatic OS font fallback (`Microsoft YaHei UI`, `Yu Gothic UI`, `Meiryo UI`, `Malgun Gothic`) handled via `cosmic-text` on native Rust surfaces and Windows/Chromium font stack in WebView2 Settings.
* **Type Scale:**
  * *Micro Label / Header:* `10–11 px`, Medium/SemiBold, subtle letter-spacing (`+0.04em` for Latin uppercase; `0em` for CJK!).
  * *Body / Secondary:* `12–13 px`, Regular/Medium.
  * *Title / Card Heading:* `14–16 px`, SemiBold.
  * *Hero Metric / Widget Clock:* `32–56 px`, Light/Medium optical display.
* **i18n Layout Rules:**
  * Allow `+30%` horizontal text expansion for Indonesian/European translations and compact vertical line-height (`1.3–1.4`) for CJK readability.
  * Never assume uppercase transformation works across scripts (avoid `to_uppercase()` on non-Latin strings).

---

## 6. Component Specifications (5 Pillars + Settings)

### Pillar 1: Dynamic Island / Notch
* **Shapes, Positions & Proportions:** `Capsule` (floating pill `200×32 pt`, default) and `Notch` (anchored flush to the screen edge with smooth **concave outward flared top ears** via bounded top-bar smooth-union), scalable live (`85%..135%`) across **3 clean anchor positions** (`Top Left Corner`, `Top Center`, `Top Right Corner` — pill drag-to-reposition disabled). Corner MacBook Notches automatically flush cleanly against their corner with a single inward concave ear, and `Top Right` automatically flips the Side Bubble to the left. Full **Auto-Hide** (default OFF) hides the Dynamic Island completely until the cursor touches the top screen edge.
* **Collapsed Glance:** `Clock`, `Media` (192×192 Lanczos3+bilinear artwork + WASAPI equalizer), `Focus` (live countdown dot), or `Toast` (volume HUD / charger / low battery).
* **Smooth-Union Liquid Side Bubble:** Short transient alerts (Caps Lock, Num Lock, Mic/Cam Privacy Dots, New Download, Copied, Calendar Reminder) dynamically spawn via `scene.expand_from(...)` and liquid-merge back via `scene.collapse_into(...)` so the idle pill border stays 100% crisp and symmetrical.
* **Dynamic Accent Colour:** Defaults to Apple Blue (`#0A84FF`) and supports **Match my wallpaper** automatic vivid colour extraction + extracted wallpaper swatches, updating live across active Controls tiles, Volume/Brightness sliders, active tab pill, and Focus ring.
* **Expanded Tabs (8 Lucide Icon Tabs + Hover Tooltips + `Settings / Pin / Glass / Collapse`, `524×274 pt`):**
  * `Media` (`78×78` crisp supersampled album art, source badge, title/artist/album, adaptive tint, draggable thumb scrubber with honest `Live playback` fallback when an app omits GSMTC timestamps, `-10s / Prev / Play-Pause / Next / +10s`, reactive WASAPI equalizer, inline volume mute & slider).
  * `System` (3×2 telemetry cards: `CPU`, `MEMORY`, `BATTERY`, `NETWORK`, `DISK`, `UPTIME` with live 24-sample sparklines & bars — sampled on-demand only while open).
  * `Controls` (Volume slider + `Headphones` Mixer button, real-time `< 1 ms` COM WMI Brightness slider, and 4×2 8-tile grid: `Wi-Fi` with connected SSID + `>` inline **Wi-Fi Networks Picker**, `Bluetooth` + `>` inline **Bluetooth Devices Picker**, `Dark Mode`, `Keep Awake`, `Microphone`, `Focus`, `Live Glass`, `Glass Frosted/Clear`; plus inline **Audio Output Switcher & Per-App Volume Mixer** sheet).
  * `Focus` (large `136×136` circular progress ring + `Focus | Countdown | Stopwatch` mode switcher + `Start/Pause`, `Reset`, `−/+` 5 min adjust + daily completed counter).
  * `Calendar` (Today summary with huge day number, ISO week/ordinal, live `HH:MM:SS` clock, selected-day events + `+ Paste / Drop .ics` RFC 5545 import + interactive 6×7 month grid with `<` `>` month navigation).
  * `Notes` (persistent Quick Notes checklist — `+ Paste` from clipboard, click to check off, `×` delete, `Clear Done`, saved atomically in `config.json`).
  * `Clipboard` (zero-cost `GetClipboardSequenceNumber` text history — click to copy back with Side Bubble `Copied` alert + `Clear`).
  * `Shelf` (`WM_DROPFILES` drag-and-drop temporary file parking — dropping `.ics` auto-imports to Calendar; click to open in Explorer, `×` to remove, `Clear`).
  * *Post-MVP Tabs (opt-in/toggleable):* `Agents` (Claude Code / Codex / Cursor / Gemini CLI live status), `Weather`.

### Pillar 2: Top Status Bar (Optional macOS Mode)
* **Modes:** `Off` (Notch only), `Unified Edge Bar` (full-width `28–32 px` translucent strip seamlessly integrated with Notch), or `Floating Glass Pills` (left pill + center Notch + right status pill).
* **Left Zone:** Active app icon & name + Virtual Desktop workspace indicator (dots/numbers).
* **Right Zone (Replacing Windows System Tray Status):** Compact crisp monochrome icons (auto light/dark) for **Wi-Fi**, **Bluetooth**, **Volume**, **Battery** (with optional `%` & bolt glyph), **Control Center** trigger, and **Clock + Short Date** (`Thu Dec 11  11:50 PM`). Clicking any item opens its matching Notch/Control Center popover cleanly.

### Pillar 3: Custom Dock (macOS Liquid Glass Dock)
* **Layout:** Centered floating glass pill anchored near the bottom edge (`6–10 px` margin).
* **Zones:** `[Pinned & Running Apps]` `|` `[Recent / Minimized]` `|` `[Downloads / Trash]`.
* **Visual Cues:** Active running app shows a subtle `4 px` glowing dot beneath its icon; active focused app gets a slightly brighter dot.
* **Behavior:** Smooth spring hover magnification (toggleable), drag-and-drop to pin/reorder or open files with an app, intelligent auto-hide when any window overlaps or goes maximized/fullscreen.

### Pillar 4: Curated Desktop Widgets
Strict adherence to Apple minimalism — **no visual clutter**, identical header/padding rhythm across all widgets:
1. **Clock** (4 refined typographic styles: *Minimal*, *Stacked*, *Editorial*, *Mono*).
2. **World Clock** (up to 4–5 cities, day/night dot indicator).
3. **Now Playing** (compact album art + controls + adaptive tint).
4. **System & Battery** (CPU, RAM, GPU, Temp, Laptop Battery health/charge — clean rings or segmented bars).
5. **Calendar / Up Next** (month glance or upcoming events).
6. **Focus Timer** (Pomodoro synced directly with the Notch).
7. **Notes & Tasks** (clean lightweight checklist/scratchpad).
8. **Weather** *(opt-in)* (minimal current temp + hourly strip).

### Pillar 5: Spotlight App Launcher (`Alt+Space` / `Ctrl+Space`)
* Centered floating Liquid Glass command bar (`620–680 px` wide) in the upper-third of the screen.
* Single clean search input with instant keyboard-driven result list (`↑/↓`, `Enter`, `Tab` for secondary action, `Esc` to dismiss).
* Supports inline preview badges (e.g. instant `= 42` for math, unit/timezone results, audio output switch, timer creation routed straight to Notch).

### Settings & Studio Window (Hybrid On-Demand WebView2)
* Styled closely after **macOS System Settings** dark charcoal (`#1E1E1E` sidebar, `#242424` pane, `#2B2B2D` grouped cards, crisp `1px` borders, colorful Apple-style `21×21` sidebar icon badges, `< | >` history navigation) while keeping the **native Windows 11 dark titlebar (`— □ ×`, no 3 macOS traffic light dots)** and zero neon gradients:
  * 6 focused pages (`Home`, `Appearance`, `Liquid Glass`, `Dynamic Island`, `General`, `About & Diagnostics` — `Profiles` omitted) with `Ctrl+F` search and a **Simple vs Advanced** toggle.
  * Real desktop wallpaper preview banner inside `Appearance` & `Liquid Glass` + **Match my wallpaper** accent swatch.
  * Changes apply **live in real time** directly to the actual Notch on the user's desktop over local Windows Named Pipe IPC.
  * Zero persistence in RAM when closed.
