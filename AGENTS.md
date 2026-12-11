# AGENTS.md — Operating Rules for Notchly

This file defines mandatory workspace rules for all AI coding agents and contributors working on **Notchly**.

## 1. Project Identity

* **Name:** Notchly
* **Mission:** A free, open-source, ultra-minimalist Apple-inspired **Liquid Glass** desktop suite for **Windows 11**, combining a Dynamic Island / Notch, optional macOS-style Top Status Bar, Custom Dock, curated Desktop Widgets, and a Spotlight-style App Launcher.
* **Tech Stack:**
  * **24/7 Core & Surfaces (100% Native Rust):** Rust + `wgpu` (DX12) + `al1h3n/liquid-rust` + `DirectComposition` + `windows-rs` + `cosmic-text` (CJK/i18n-ready 2D UI layer).
  * **Settings & Customization Studio (Hybrid On-Demand):** Lightweight WebView2 popup window spawned **only** when Settings is open and completely terminated on close (`0 MB` background RAM).
* **Target Platform:** Windows 11 (x64 first, ARM64-friendly design), laptop-first power efficiency.
* **Distribution & License:** Public, free, open-source (permissive MIT / Apache-2.0 compatible).

## 2. Clean-Room & Legal Boundary (Strict)

* **Zero code copying:** Notchly is a **100% clean-room** project built from scratch. Never copy, translate line-by-line, or import source code, shaders, or assets from GPL-licensed reference projects (such as WinOrbit) or proprietary apps.
* Reference projects may only be consulted for high-level UX concepts or public Windows API behavior.
* Keep all crate dependencies compatible with permissive open-source licensing (MIT / Apache-2.0 / BSD / MPL-2.0).

## 3. Mandatory Context & Living-Skill Maintenance

Before designing, refactoring, or implementing any feature:
1. Read the workspace skill: [`.agents/skills/notchly-context/SKILL.md`](.agents/skills/notchly-context/SKILL.md).
2. Read [`DESIGN.md`](DESIGN.md) for visual, motion, typography, and UX rules.
3. Read the relevant skill reference docs when touching architecture or milestones:
   * [`.agents/skills/notchly-context/references/architecture.md`](.agents/skills/notchly-context/references/architecture.md)
   * [`.agents/skills/notchly-context/references/roadmap.md`](.agents/skills/notchly-context/references/roadmap.md)

**Living Documentation Rule (Mandatory):**
Whenever a task introduces new crates/folders, changes architecture decisions, validates a PoC hypothesis, adds/removes features, completes a roadmap item, or deprecates an older approach:
* **Update `.agents/skills/notchly-context/` (`SKILL.md`, `references/architecture.md`, and/or `references/roadmap.md`) in the same task.**
* **Update `DESIGN.md`** if visual tokens, surfaces, motion curves, or component UX rules change.
* **Prune obsolete information** — never leave contradictory or outdated notes behind. Move superseded decisions to the Architecture Decision Log / Deprecated section with a brief reason.

## 4. Hard Technical Guardrails

1. **Laptop iGPU First:** Always configure `wgpu` with `PowerPreference::LowPower` by default so hybrid-GPU laptops do not wake the discrete GPU for desktop overlays.
2. **Zero-Idle Render Loop:** Never run an unconditional `60/144 FPS` polling loop. Use an event-driven loop (`ControlFlow::Wait` / `WaitUntil`) that renders only when springs are animating, active visualizers run, live backdrop pixels change, or scheduled ticks fire. Target `~0% GPU` and `< 0.2% CPU` at idle.
3. **Shared GPU Resources:** Use **one shared `wgpu::Device` & `wgpu::Queue`** across all surfaces and **one shared backdrop/blur pyramid per monitor**. Never allocate a separate `wgpu::Device` or heavy swapchain per individual widget.
4. **Zero-Copy DirectComposition Transparency:** Transparent overlay surfaces on Windows 11 render 100% on the shared `wgpu` DX12 GPU device (`Dx12SwapchainKind::DxgiFromVisual`, `CompositeAlphaMode::PreMultiplied`) with `WS_EX_NOREDIRECTIONBITMAP` and lightweight cursor-region `WS_EX_TRANSPARENT` click-through, plus dual pre-cached 2D UI textures (`0 ms` CPU text shaping during spring expand/collapse). Note: never test GUI visibility from an isolated/sandboxed desktop (e.g. `exebox-...`); always verify on `WinSta0\Default`.
5. **On-Demand Settings Lifecycle:** The WebView2 Settings window must never launch at startup or remain resident in the background when closed. Closing Settings must release its WebView2 process completely.
6. **Zero Hacks & Zero Admin Rights:** Never use DLL injection, `explorer.exe` patching, kernel drivers, or system-file modifications. All features run per-user without UAC elevation.
7. **Privacy by Design:** Zero telemetry, zero analytics, **zero network connections by default**. Any future online feature (Weather, Synced Lyrics, Update Check) must be opt-in and routed through a single auditable Network Gate.
8. **i18n & CJK Ready from Day 1:** Never hardcode user-facing copy in Rust or UI components. Use typed translation keys (`en`, `id`, `zh-CN`, `ja`, etc.) and ensure native text rendering supports full Unicode + CJK fallback.
9. **Fullscreen & Power Respect:** Automatically hide the Notch/Dock and pause heavy GPU/capture pipelines when a fullscreen app is active, the display is off, or the session is locked.

## 5. Engineering & Verification Conventions

* Keep crates modular and focused: platform Win32/WinRT code isolated in `notchly-platform`, rendering in `notchly-render`, business state/logic in `notchly-core` & `notchly-services`.
* Prefer event-driven OS hooks (`SetWinEventHook`, WinRT event handlers, `WM_SETTINGCHANGE`, WGC frame events) over timers/polling.
* Write unit tests for pure logic (spring physics, layout/grid math, palette/contrast, IPC protocol, parser/launcher math, i18n key completeness).
* Before marking a coding task complete, run `cargo fmt --check`, `cargo clippy --workspace --all-targets`, and `cargo test --workspace` (once the Cargo workspace is initialized).
* Never invent unverified runtime results; test visual/platform behavior on Windows 11 directly when applicable.
