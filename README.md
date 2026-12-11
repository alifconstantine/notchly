# Notchly

**A free, open-source, ultra-minimalist Apple-inspired Liquid Glass desktop suite for Windows 11** — built 100% clean-room in native Rust with [`wgpu`](https://wgpu.rs/) (DX12), [`liquid-rust`](https://github.com/al1h3n/liquid-rust), DirectComposition, and an on-demand WebView2 Settings Studio.

![Platform](https://img.shields.io/badge/Platform-Windows%2011-0A84FF?style=flat-square)
![Language](https://img.shields.io/badge/Rust-Edition%202024-orange?style=flat-square)
![Renderer](https://img.shields.io/badge/GPU-wgpu%20DX12%20%2B%20liquid--rust-222222?style=flat-square)
![License](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-30D158?style=flat-square)

---

## Highlights

- **True Physical Liquid Glass:** Real Snell refraction, chromatic dispersion, Gaussian blur pyramid, specular highlights, and SDF smooth-union liquid merging via `al1h3n/liquid-rust` over **Windows 11 Live Glass (WGC)** or **Wallpaper-sampled Glass**.
- **Laptop-First Power Efficiency:** Selects the integrated GPU (`PowerPreference::LowPower`) by default and runs a **zero-idle Hybrid VSync loop** (`~0% GPU` and `< 0.2% CPU` when static, smooth 60/120/144 Hz only while springs animate).
- **Zero-Copy DirectComposition Overlay:** Per-pixel premultiplied transparency (`DxgiFromVisual`) with cross-process click-through outside the interactive pill/card, automatic fullscreen app hiding, and dual pre-cached 2D UI textures (`0 ms` CPU text shaping during expand/collapse).
- **On-Demand Settings (`0 MB` Idle WebView2 RAM):** The macOS-inspired dark charcoal Settings window runs in an isolated child process (`notchly.exe --settings-ui`) over a local Windows Named Pipe (`\\.\pipe\Notchly.Settings`) and terminates completely when closed.
- **Privacy & Safety First:** Zero telemetry, zero analytics, **zero network connections by default**, no admin rights, and no `explorer.exe` injection or system-file patching.

---

## Features Implemented (Phase 1–3)

### Dynamic Island / Notch
- **Shapes & 3 Anchor Positions:** Switch live between **Capsule (Pill)** and **MacBook Notch** (with concave flared top ears) across **Top Left Corner**, **Top Center**, and **Top Right Corner** — corner notches adapt their geometry cleanly and flip Side Bubbles away from the screen edge.
- **Full Auto-Hide (Optional, Default OFF):** Hide the Dynamic Island completely until the cursor touches the top screen edge.
- **Smooth-Union Liquid Side Bubbles:** Detached liquid alerts for Caps Lock / Num Lock, Microphone & Camera privacy indicators, new Downloads, Clipboard copy, Volume/Battery, and Calendar reminders.
- **8 Native HiDPI Tabs (Lucide SVG Icons):**
  1. **Media / Now Playing:** Windows GSMTC session tracking, 192×192 supersampled album artwork, adaptive tint, draggable scrubber, `-10s / Prev / Play-Pause / Next / +10s`, WASAPI live equalizer, and inline volume control.
  2. **System Monitor:** On-demand 3×2 sparkline telemetry (`CPU`, `Memory`, `Battery`, `Network`, `Disk`, `Uptime`).
  3. **Control Center:** Real-time Volume & native COM WMI (`< 1 ms`) Brightness sliders + 8 quick tiles + inline **Wi-Fi Network Picker**, **Bluetooth Device Picker**, and **Per-App WASAPI Volume Mixer & 1-Click Audio Output Switcher**.
  4. **Focus Timer:** Circular progress ring with `Focus`, `Countdown`, and `Stopwatch` modes synced to the collapsed pill.
  5. **Calendar:** Today overview, interactive 6×7 month grid, and local RFC 5545 `.ics` drag-and-drop event import.
  6. **Quick Notes:** Persistent local checklist (`+ Paste` from clipboard, toggle, delete).
  7. **Clipboard History:** Zero-cost text clipboard history with 1-click copy back.
  8. **File Shelf:** Drag-and-drop temporary file parking (dropping `.ics` auto-imports to Calendar).
- **Screenshot with Notchly:** Cleanly captures the screen including the Dynamic Island even when Live Glass (`WDA_EXCLUDEFROMCAPTURE`) is active.

### macOS-Style Settings & Live Liquid Glass Studio
- **6 Focused Pages:** `Home` (Quick Toggles + Live Previews), `Appearance` (Light/Dark/Auto + real wallpaper preview + **Match my wallpaper** dynamic accent extractor), `Liquid Glass` (live material sliders), `Dynamic Island` (placement, shape, auto-hide, collapsed items, live activities, panels), `General` (language `EN / ID / 简体中文 / 日本語`, startup, 24h clock, privacy), and `About & Diagnostics`.

---

## Workspace Architecture

| Crate / Folder | Responsibility |
|---|---|
| `crates/notchly-core` | Layout & hit-test metrics, `GlassMaterialConfig`, atomic `%LOCALAPPDATA%\Notchly\config.json`, RFC 5545 `.ics` parser, typed Settings JSON-RPC IPC, WCAG adaptive ink contrast, i18n (`en`, `id`, `zh-CN`, `ja`). |
| `crates/notchly-platform` | Windows 11 DirectComposition overlay HWND, click-through, monitor anchoring, background-thread WGC Live Glass, wallpaper backdrop & vivid palette extractor, Named Pipe IPC, single-instance mutex, HKCU startup, screenshot capture. |
| `crates/notchly-services` | GSMTC Media, WASAPI Master/Per-App Mixer & `IPolicyConfig` Output Switcher, native COM WMI/DDC Brightness, WLAN Wi-Fi & Win32 Bluetooth pickers, Lock/Privacy/Downloads watchers, System/Battery telemetry, Clipboard, File Shelf, Fullscreen detection, System Tray. |
| `crates/notchly-render` | Shared `wgpu` DX12 renderer (`LowPower` iGPU), `al1h3n/liquid-rust` glass & smooth-union scene, corner-adapted Notch WGSL composite pass, `cosmic-text` Unicode/CJK 2D UI cache, `resvg` Lucide SVG icon engine. |
| `crates/notchly-settings-host` | On-demand isolated WebView2 host (`tao` + `wry`) with native dark Windows titlebar and full teardown on close. |
| `crates/notchly-app` | Unified `notchly.exe` entry point running either the 24/7 native Dynamic Island daemon or `--settings-ui`. |
| `ui/settings` | Self-contained HTML/CSS/JS SPA for Settings embedded into the binary via `include_str!` (no local HTTP server). |

---

## Building & Running

### Prerequisites
- **Windows 11** (x64; WebView2 Runtime is built into Windows 11)
- **Rust toolchain** (`rustup`, Edition 2024 / `rustc 1.99+`) with MSVC Build Tools

### Build & Run
```powershell
# Build optimized release binary
cargo build --release --bin notchly

# Launch Notchly
.\target\release\notchly.exe
```

### Useful CLI Flags
```powershell
# Choose shape, corner position, or UI language
.\target\release\notchly.exe --shape notch --pos center --lang id
.\target\release\notchly.exe --shape capsule --pos right --lang en

# Open the isolated Settings window directly
.\target\release\notchly.exe --settings-ui

# Disable Live Glass WGC (wallpaper backdrop only)
.\target\release\notchly.exe --no-live-glass
```

### Verification Commands
```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

---

## Roadmap

- [x] **Phase 1:** Liquid Glass PoC, DirectComposition transparency, `cosmic-text` Unicode/CJK, WGC Live Glass
- [x] **Phase 2:** Full 8-tab Dynamic Island, Media, System, Control Center (Wi-Fi/BT/Mixer), Focus, Calendar `.ics`, Notes, Clipboard, Shelf, Smooth-Union Side Bubbles
- [x] **Phase 3:** Hybrid On-Demand macOS-style Settings & Live Liquid Glass Studio, 3 anchor positions, Wallpaper Accent extraction, Full Auto-Hide
- [ ] **Phase 4:** Optional macOS-style **Top Status Bar** & **Custom Liquid Glass Dock**
- [ ] **Phase 5:** Curated **Desktop Widgets** (shared GPU canvas) & **Spotlight App Launcher** (`Alt+Space` / `Ctrl+Space`)
- [ ] **Phase 6:** Opt-in **AI Coding Agents Monitor** (Claude Code, Codex, Cursor, Gemini CLI), multi-monitor hardening, installer & v1.0 public release

---

## License

Dual-licensed under **MIT** or **Apache-2.0** (see `Cargo.toml`). Notchly is a 100% clean-room implementation built from scratch using permissive open-source dependencies.
