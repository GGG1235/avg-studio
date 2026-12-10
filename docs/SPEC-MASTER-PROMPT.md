# Master Engineering Prompt & Specification: Next-Gen Cross-Platform Visual Novel / AVG Studio & Engine

> **Usage Instructions for AI Coding Agents (Antigravity, Claude Code, Codex / GPT, Cursor, etc.)**:  
> 1. Read this entire specification before planning, scaffolding, or writing code.  
> 2. Treat every section marked **MUST** / **NON-NEGOTIABLE** as a hard architectural constraint.  
> 3. **STRICT SIMPLICITY RULE**: Zero overengineering and zero defensive programming. Write direct, minimal, idiomatic code. Validate at external I/O boundaries only, trust internal type invariants, fail fast on bugs instead of writing silent fallback `try/catch` or `unwrap_or_default()` wrappers, and never invent single-implementation interfaces/traits/factories.  
> 4. **CODE STYLE & CHINESE COMMENTS**: Follow the unified readability and complexity budgets in Section 8. Identifiers stay idiomatic English, user-facing UI text uses `avg-i18n` keys (never hardcoded), and **ALL code comments / doc-comments across Rust, C#, Swift, and WGSL MUST be written in Simplified Chinese (`简体中文`)**.  
> 5. **PERFORMANCE BY DESIGN**: Every data structure, FFI boundary, GPU pass, VFS reader, and native UI list MUST be architected upfront to meet the quantitative SLAs in Section 9 (zero per-frame allocations, structural sharing for Rollback/Undo, incremental FFI diffs, predictive asset streaming, and 100% virtualized native UI lists).  
> 6. **MANDATORY AI MODIFICATION LEDGER (`ai-changelog/`)**: The AI agent that initializes the repository MUST create the dedicated `ai-changelog/` directory (`README.md`, `INDEX.md`, and `entries/`). Every AI agent MUST read `ai-changelog/INDEX.md` before starting work and **MUST write a new numbered Simplified Chinese modification record in `ai-changelog/entries/` + update `INDEX.md` after EVERY modification** (Section 10).  
> 7. Execute incrementally by milestone (M1 → M4), verifying each crate and platform shell with automated tests and benchmarks before advancing.

---

## 1. Role & Mission

You are a Principal Systems & Game Engine Architect building **AVG Studio** — a commercial-grade, high-performance Visual Novel / Galgame / Interactive Narrative IDE and cross-platform runtime engine.

### Core Architectural Thesis ("Thick Rust Core + Thin Native Shells")
Unlike bloated Electron-based editors that ship ~1 GB installers and 150 MB+ Chromium wrappers per exported game, you are building:
1. **Shared Headless Core & Runtime (~75% of codebase in Rust 2024 Edition)**: Owns all project state, CQRS commands, undo/redo transactions, story virtual machine (VM), deterministic rollback snapshots, unified `wgpu` 2D stage rendering, cross-OS deterministic CJK typography (`cosmic-text`), multi-track audio (`kira`), chunked AEAD encrypted virtual filesystem (`.avgpak`), offline voice AI (`sherpa-onnx`), Steamworks integration (`steamworks-rs`), and cross-platform game packaging.
2. **Windows Native Studio Shell (`apps/studio-win`)**: Built with **C# 13 / .NET 9 (WinUI 3 or WPF)**, hosting docking panels, node graphs, timelines, and smart inspectors, passing a native `HWND` / `SwapChainPanel` handle to Rust `wgpu` (DirectX 12 / Vulkan).
3. **macOS Native Studio Shell (`apps/studio-mac`)**: Built with **Swift 6 (SwiftUI + AppKit)**, providing native macOS menus, trackpad pinch-zoom gestures, vibrancy panels, and passing a `CAMetalLayer` / `NSView` handle to Rust `wgpu` (Metal).
4. **Ultra-Light Standalone Game Player Shells (`< 10 MB`)**: Minimal native window wrappers (`Win32` on Windows, `Cocoa Universal Binary` on macOS, plus optional `wasm32` Web target) linked directly against the Rust runtime core.

---

## 2. NON-NEGOTIABLE MANDATE: Internationalization (i18n) & Zero Hardcoded UI Text

**CRITICAL RULE**: You **MUST NEVER** hardcode user-facing strings (menus, toolbar buttons, panel titles, block names, inspector field labels, tooltips, placeholders, validation errors, confirmation dialogs, or default system UI text) directly inside C#, Swift, or Rust source code.

### 2.1 Default Locale & Runtime Language Switching
* **Default Active Language**: **Simplified Chinese (`zh-CN`)** out of the box.
* **Built-in Locale Architecture**: Must support runtime hot-switching (without restarting the app or losing unsaved state) across arbitrary locale files, shipping initially with **`zh-CN` (primary, 100% complete)** and **`en-US` (complete baseline)**, and extensible to `ja-JP`, `zh-TW`, etc. by dropping a locale bundle into `i18n/locales/`.

### 2.2 Single Source of Truth for Translations (`avg-i18n`)
Do **NOT** maintain separate, diverging `.resx` (C#) and `Localizable.strings` (Swift) catalogs manually. Instead:
1. Store all canonical UI localization files in a shared top-level directory (`i18n/locales/zh-CN.ftl` or structured `zh-CN/*.json` using ICU/Fluent message syntax with named placeholders like `{projectName}`, `{slotIndex}`).
2. Implement an `avg-i18n` Rust crate inside the Shared Core that:
   * Loads, validates, and falls back (`active_locale` → `zh-CN` / `en-US` → explicit `[missing:key]` marker in debug builds).
   * Exposes `t(key, args)` and `current_locale()` / `set_locale(locale_code)` over **`UniFFI`** to both C# and Swift shells.
   * Emits a `LocaleChanged` event over the FFI subscription bus so C# (`INotifyPropertyChanged` / markup extension `{loc:Translate Key=...}`) and Swift (`@Observable I18nStore`) re-render menus, ribbons, inspectors, and diagnostics immediately when the user switches languages in Preferences.
3. **Schema & Extension Localization**:
   * All built-in Story Block definitions, Inspector schemas, System Slot names, and Diagnostic error codes in Rust MUST reference semantic i18n keys (e.g., `block.dialogue.title`, `inspector.camera.blur_strength.label`, `diag.orphan_fragment.message`) rather than raw strings.
   * Third-party Extensions (`manifest.json`) MUST support `i18n/{locale}.json` dictionaries for their custom block labels and settings panels.
4. **Exported Game Localization**:
   * Both the built-in Default Game Shell UI (`Title`, `Save/Load`, `Settings`, `History`, `Confirm Dialogs`) and creator story scripts MUST support multi-language string tables so players can also switch UI/subtitle languages inside exported games.

---

## 3. Monorepo Directory Blueprint

Use this exact repository structure unless extending a sub-module:

```text
avg-studio/
├── Cargo.toml                       # Rust workspace root
├── ai-changelog/                    # MANDATORY dedicated folder for AI modification records & handoffs
│   ├── README.md                    # Rules & template for recording every AI modification (in zh-CN)
│   ├── INDEX.md                     # Chronological master ledger table of all AI changes
│   └── entries/                     # Append-only numbered modification logs (0001-..., 0002-..., etc.)
├── i18n/
│   └── locales/                     # Single source of truth for Studio & Default Shell UI text
│       ├── zh-CN/                   # Default language (menus, blocks, inspector, diagnostics, game-shell)
│       └── en-US/                   # Secondary reference language
├── crates/
│   ├── avg-i18n/                    # Shared localization loader, formatter, fallback & reactive notifier
│   ├── avg-schema/                  # Serde data models, JSON schemas, version migrations
│   ├── avg-vfs/                     # Asset indexing, Zstd dictionary compression + ChaCha20-Poly1305 .avgpak VFS
│   ├── avg-vm/                      # Story VM, expression evaluator, call stack, Save & Rollback snapshot engine
│   ├── avg-stage/                   # wgpu 2D renderer, WGSL post-process filters, rule-mask transitions, cosmic-text
│   ├── avg-portrait/                # Layered sprite, lip-sync/blink, Inochi2D/Rive, optional Live2D/Spine C-FFI
│   ├── avg-audio/                   # Kira multi-track audio (BGM Intro+Loop, SE, Voice ducking) & offline lip-sync envelope
│   ├── avg-database/                # In-game NoSQL/table database & Schedule Event Pool matcher
│   ├── avg-ai/                      # Sherpa-ONNX offline voice-to-script alignment & optional MCP authoring server
│   ├── avg-ext-host/                # Sandboxed extension host (Wasmtime Component Model or rquickjs)
│   ├── avg-studio-core/             # Headless IDE brain: CQRS EditorCommand, Undo/Redo, SQLite+CAS snapshots, builder
│   ├── avg-ffi/                     # UniFFI boundary definitions generating C# and Swift bindings
│   └── avg-player-desktop/          # Minimal standalone desktop game player (< 10 MB) for Windows & macOS
├── apps/
│   ├── studio-win/                  # C# 13 / .NET 9 native Windows IDE shell (WinUI 3 or WPF)
│   └── studio-mac/                  # Swift 6 native macOS IDE shell (SwiftUI + AppKit)
├── extensions/
│   └── builtin-default-shell/       # Built-in game UI implementing all 11 system slots + 4 visual themes
└── templates/
    ├── blank/                       # Clean starter project
    └── showcase-galgame/            # Full-feature showcase template + open-source commercial-free CJK fonts
```

---

## 4. Architectural Contracts & FFI Protocol

### 4.1 Strict Unidirectional Data Flow (CQRS)
* **Native Shells (`studio-win`, `studio-mac`) are stateless views**: Never mutate project files, compute story branches, or maintain a separate Undo stack in C# or Swift.
* Every user edit dispatches a strongly-typed `EditorCommand` to `avg-studio-core` via `UniFFI`:
  * Examples: `CreateChapter`, `InsertBlock`, `MoveBlock`, `UpdateBlockProp`, `BindVariable`, `CreateDatabaseColumn`, `UpdateVisualUINode`, `SetLocale`, `StartPreviewAtBlock`, `RollbackStep`, `BuildReleasePackage`.
* `avg-studio-core` validates the command, applies it atomically, records the inverse operation on the Undo/Redo stack, marks dirty state, and emits a `StudioEvent` / `ViewModelSnapshot` update back to the active native shell.

### 4.2 Zero-Copy GPU Viewport Embedding
* Both the **Live Stage Preview** and interactive **16:9 Coordinate / Anchor Picker** render via `avg-stage` (`wgpu`).
* On Windows, C# passes the native `HWND` (or `ISwapChainPanelNative`) pointer to `avg_ffi::attach_viewport(...)`.
* On macOS, Swift wraps a `CAMetalLayer`-backed `NSView` via `NSViewRepresentable` and passes the pointer to `avg_ffi::attach_viewport(...)`.
* **Typography Determinism**: All in-game text layout (line wrapping, CJK kinsoku shori line-breaking rules, Ruby furigana annotations, gradient/texture glyph fills, outer strokes) MUST be shaped and rasterized inside `avg-stage` using `cosmic-text` (`HarfBuzz` + `Swash`) with project-bundled font files. Never use Windows `DirectWrite` or macOS `CoreText` for in-game stage rendering, ensuring identical line breaks across platforms.

---

## 5. Complete Functional Specification (10 Subsystems)

### Subsystem 1: Workspace, Asset Management & Time-Machine Versioning
1. **Project Hub**: Create/open projects, configure base resolution (`1920x1080`, `2560x1440`, `3840x2160`, or custom portrait), aspect-ratio locking, target frame rate, and custom hardware/CSS cursor presets.
2. **Hash-Tracked Asset Browser**:
   * Semantic categories: `Backgrounds`, `Characters`, `CG`, `BGM`, `SE`, `Voice`, `Video`, `Particles`, `Fonts`, `UI`.
   * Background worker computes content hashes (moving/renaming files preserves block references), generates SIMD thumbnails, tracks reverse references ("Where is this asset used?"), and flags unused or missing assets.
   * Bundle open-source, commercial-free CJK fonts (e.g., LXGW WenKai, Source Han Sans/Serif) with license metadata.
3. **Git-Free "Time Machine" Snapshots**:
   * Store incremental content-addressed (`SHA-256` + `Zstd` chunk deduplication) project snapshots in local SQLite (`project.history.db`).
   * Provide visual diffing of chapters/lines/variables between two snapshots and 1-click single-chapter or full-project restore—zero Git merge conflicts for artists/writers.
4. **Spreadsheet / Markdown Script Sync & Search**:
   * Two-way import/export with `.xlsx` / `.csv` / `.md` scripts (columns: Speaker, Portrait Expression, Text, Voice File ID, Notes, Translation columns).
   * Global fuzzy & Pinyin-initials search (e.g., typing `xm` matches Chinese character name `小美` in `zh-CN` mode) and regex batch search-and-replace.

### Subsystem 2: Narrative Flow Graph & 26 Built-in Story Blocks
Data hierarchy: **`Project` → `Chapter` (ordered list) → `Fragment` (reusable sub-flows, entry `main`) → `StoryBlock` (tree/sequence of commands)**.

#### Macro View: Node Flow Graph
* Interactive directed graph showing `Fragment` nodes, `branch` choice edges, `if` conditional edges, and `callFragment` links.
* Auto-layout engine in Rust + manual node pinning, group comment frames, and live static diagnostics (highlight unreachable orphan fragments, dead-end branches, undefined variable reads).

#### Micro View: 26 Built-in Story Blocks
Every block supports `id`, `type`, `disabled` toggle, drag-and-drop reordering, multi-select copy/paste, and right-click **"Play Preview from Here"**:

1. **Narrative & Typography**:
   * `dialogue`: Speaker character ref, temporary speaker alias override, linked portrait expression switch, voice audio ref, typewriter speed override, inline rich-text tags (`[color]`, `[size]`, `[shake]`, `[ruby="..."]`, `[wait=300]`).
   * `narration`: Speakerless narration or full-screen literary NVL paragraph mode.
   * `floatingText`: Free-positioned stage kinetic typography / chapter title cards.
   * `switchDialogueStyle`: Smoothly switch between bottom ADV box, centered cinematic subtitles, comic speech bubbles, or full-screen NVL prose.
   * `comment`: Editor-only annotation with `#TODO` tracking panel aggregation.
2. **Stage, Multi-Layer Scenes & Portraits**:
   * `scene`: Single background or **multi-layer depth-of-field composite scene** (sky, distant mountains, midground subject, foreground foliage), optional `autoAddToGallery`, mouse-move parallax settings, and **50+ rule-mask / shader transitions** (dissolve, wipes, blinds, ink slash, smoke, glitch, page curl, mosaic, zoom blur).
   * `destroyScene`: Dispose overlay scene layers.
   * `characterStage`: Enter/move/transform character portrait on stage (9-grid anchor, preset slots or `(x%, y%)`, Z-order/depth layer, scale, flip, opacity, expression diff, Live2D/Spine animation trigger).
   * `removeCharacter`: Exit transition for on-stage portrait.
   * `animateSprite`: Built-in procedural motion presets (jump, shiver, nod, breathe, recoil flash, pace).
   * `portraitStyleRule`: Automatic speaker focus policy (highlight/slightly scale active speaker; dim/desaturate non-speakers).
3. **Virtual Camera & Environment VFX**:
   * `camera`: Pan/zoom (`offsetX`, `offsetY`, `zoom`), depth-of-field focal distance & blur, plus **simultaneous tweening of 20+ WGSL post-processing parameters** (vignette, exposure, brightness, contrast, saturation, color temperature, LUT grading, bloom, godrays, chromatic aberration, old film grain, shockwave, glitch, CRT scanlines, pixelate, sharpen, radial/motion/zoom blur) with configurable easing curves.
   * `resetCamera`: Tween camera and post-processing filters back to neutral.
   * `curtain`: Full-screen color fade or cinematic letterbox bars (`open` / `close`).
   * `particle`: GPU particle emitter (snow, sakura petals, rain, fireflies, dust motes, embers, or custom texture) placed as full overlay or sandwiched between specific multi-layer background planes.
4. **Audio & Video**:
   * `sound`: Play `BGM` (seamless Intro+Loop, crossfade), `SE` (polyphonic, stereo pan), or `Ambience`.
   * `stopSound`: Fade out and stop specific channel/track.
   * `video`: Full-screen cutscene (OP/ED) or alpha-channel VFX video overlay with `skippable` option.
   * `stopVideo`: Stop active video layer.
5. **Logic, Variables & Control Flow**:
   * `branch`: Player choice menu; each choice supports a **visibility condition**, an **enabled condition** (grayed-out locked choice hint), and an optional countdown timer with default selection.
   * `if` / `else`: Compound boolean expression container block (`AND`/`OR`, variable & archive flag comparisons).
   * `setvar`: Mutate run-scoped variables (affection, stats, flags) or persistent global cross-playthrough variables (true-ending unlock flags) with arithmetic and RNG dice expressions.
   * `wait`: Fixed millisecond pause or `waitForComplete` barrier for async camera/transition/voice tasks.
   * `callFragment`: Subroutine call to another fragment (pushes onto serializable VM call stack and resumes caller upon completion; MUST restore accurately when loading a save made inside a child fragment via `isRestoring` semantics).
   * `returnToEntry`: Cleanly unwind and return to the Title Screen.
6. **Timeline Performance & Extensions**:
   * `performanceSegment`: Frame-accurate **multi-track timeline container** for non-interactive climax sequences (music-synced cuts, timed lyrics/subtitles, camera keyframes). Automatically locks manual dialogue advance, hides HUD overlays, and pauses/resumes atomically when menus open, window minimizes, or Steam Overlay activates.
   * `showExtensionUI` / `callExtensionFunction`: Invoke custom extension screens or methods.

### Subsystem 3: Decoupled 11 System UI Slots & Visual UI Designer
No game screen is hardcoded in the engine. The runtime dispatches to **11 Semantic System Slots (`internal.system.*`)** bound in `project.json`:
1. `internal.system.loading`
2. `internal.system.title`
3. `internal.system.toolbar`
4. `internal.system.save`
5. `internal.system.load`
6. `internal.system.settings`
7. `internal.system.history` (supports per-line **Voice Replay** + 1-click **Rollback** to that exact state)
8. `internal.system.gallery` (CG album with differential variation paging + BGM Jukebox)
9. `internal.system.choice`
10. `internal.system.input` (player text input modal, e.g., protagonist naming)
11. `internal.system.message` (`alert` and `confirm` modals with semantic `copyKey` templates like `archive.overwrite`, `history.rollback`, `system.exit`)

* **Built-in Default Shell (`builtin-default-shell`)**: Ships as an internal extension implementing all 11 slots + default dialogue boxes, with **at least 4 complete Visual UI theme presets** (Modern Minimal, Campus Notebook, Comic Ink, Classical Folio). Creators can swap any individual slot without rewriting the rest.
* **Visual UI Designer**: WYSIWYG layout editor supporting 9-slice frames, 5-state interactive buttons (`normal`, `hover`, `pressed`, `disabled`, `focus`), keyframe enter/exit animations, and advanced text styling (solid, multi-stop linear/radial gradients, per-glyph or continuous image-texture fills, non-eroding outer strokes, multi-layer drop shadows).
* **Semantic Input Action Mapper (`internal.input.*`)**: Configurable bindings for `advance`, `skip`, `auto-toggle`, `hide-dialogue`, `replay-voice`, plus namespace-validated extension shortcuts (`<extId>.*`), supporting keyboard, mouse wheel/buttons, touch gestures, and Gamepads.

### Subsystem 4: Built-in Game Database & Schedule Event Engine
To empower Raising Sims, Detective Mysteries, and Campus Life RPG-hybrids:
1. **Visual Game Database**: Notion-style table editor supporting multiple typed collections (`Items`, `Clues`, `Profiles`, `Locations`) with 10 creator-friendly column types: `text`, `long-text`, `number`, `boolean`, `select`, `image`, `asset`, `color`, `character`, `fragment`. Supports both read-only static catalogs and save-bound mutable collections, plus automatic schema provisioning from extension `dataDependencies`.
2. **Schedule Event Pool**: Tag fragments with schedule metadata (time slot, location, priority weight, prerequisite variable expressions, repeatable flag) and resolve matching events dynamically at runtime.

### Subsystem 5: Smart Inspector Ergonomics
* **16:9 Interactive Anchor & Stage Position Picker**: Click-and-drag stage gizmo with 9-grid anchor selector and reusable named position presets.
* **Live On-Stage Character Picker**: Contextually lists characters currently visible on stage at the selected block index.
* **Dynamic Suggestions Pool**: String parameters sharing a `suggestions.key` automatically aggregate previously entered values across the project into an autocomplete dropdown (optionally merged with character names) to eliminate typos.
* **Literal vs. Variable Binding Toggle**: Seamless toggle on inspector fields to bind runtime variables instead of static literals, plus conditional field visibility (`visibleWhen`).

### Subsystem 6: Audio Workstation & Offline On-Device AI
1. **Visual BGM Loop Editor**: Waveform viewer to set sample-accurate `Loop Start` (post-intro) and `Loop End` markers with live preview.
2. **Offline Voice-to-Dialogue Auto-Alignment (`avg-ai` via `sherpa-onnx`)**: Batch-import unorganized `.wav`/`.ogg` voice files → run local SenseVoice/Paraformer ASR (DirectML on Windows, CoreML on macOS) → fuzzy-match transcripts against chapter `dialogue` blocks → present a review table for 1-click batch binding and mismatch/omission detection.
3. **Offline Lip-Sync Envelope Generator**: Pre-compute compact phoneme/amplitude mouth-shape timelines (`.lipsync`) at import/build time to drive Live2D mouth parameters or 3-frame static mouth diffs with zero runtime AI overhead.
4. **Optional Local MCP Authoring Endpoint**: Expose project character/portrait catalogs and strict `BlockSchema` definitions over Model Context Protocol so external/local LLMs can author schema-valid story fragments safely.

### Subsystem 7: Fast State Simulation, Live Hot-Reload & Debugger
* **Instant "Play from Here"**: Fast-forward VM state from chapter entry to the target block in milliseconds to reconstruct exact active background layers, portraits, BGM, and variables.
* **Live Hot-Reload**: Tweaking block props, coordinates, camera filters, or Visual UI styles updates the running preview window immediately.
* **Debugger Overlay**: Live variable inspector/editor, Rollback snapshot stack inspector, and GPU VRAM / DrawCall / audio channel profiler.

### Subsystem 8: Sandboxed Extension SDK
* Unified module contract: **One Extension = Visual/Custom UI + Custom Story Blocks + Settings Schema + Save State Slice + Database Contracts**.
* Execute custom extension logic inside a deterministic sandbox (`wasmtime` Component Model or `rquickjs`), enforcing strict namespace isolation (`internal.*` reserved exclusively for engine core).

### Subsystem 9: Encrypted `.avgpak` VFS & Offline Cross-Platform Packaging
1. **Asset Optimization Pipeline**: Optional build-time transcoding of raw PNG/WAV into WebP/QOI and Opus/Ogg to shrink game size by 40%–70%.
2. **Chunked Encrypted VFS (`.avgpak`)**:
   * Header Magic + Salt + encrypted directory table + 1 MB Zstd-compressed, `ChaCha20-Poly1305` AEAD-encrypted data chunks.
   * Streamed directly from memory-mapped files (`memmap2`) into `wgpu` textures and `kira` audio decoders—**never extracting plaintext assets to temp directories on disk**.
3. **True Offline Cross-OS Export**:
   * Package pre-built `avg-player-desktop` templates for both `win32-x64` and `macos-universal` inside Studio resources.
   * From Windows OR macOS, export ready-to-distribute Windows `.exe` bundles (with PE icon/version patching) and macOS `.app` Universal bundles (with `Info.plist` generation and ad-hoc Mach-O code signing), plus optional Web (`WASM + WebGPU`) demo builds.

### Subsystem 10: Commercial Steamworks Integration (`steamworks-rs`)
* Opt-in per project with `Steam App ID`: Achievements, Stats, Steam Cloud Saves, Steam Overlay pause hook (`PerformanceSegment` & audio auto-pause), and Screenshot hook.
* **Never-Throw Degradation Contract**: In Studio preview, Web builds, or when the Steam client is offline, all `ctx.steam.*` calls return structured `{ ok: false, reason: "unavailable" }` results cleanly without crashing or throwing exceptions.

---

## 6. Execution Milestones & Verification Rules for AI Agents

When implementing this system, proceed strictly in order and pass all verification gates at each milestone. **Do NOT scaffold dead interfaces, placeholder crates, or speculative hooks for future milestones ahead of time.**

### Milestone 1 (M1): Headless Foundation, i18n Bus & Dual-Shell Viewport Proof
* Initialize `ai-changelog/` (`README.md`, `INDEX.md`, `entries/0001-...-initial-scaffold.md`), then scaffold Cargo workspace + `i18n/locales/{zh-CN,en-US}` + `avg-i18n` + `avg-schema` + `avg-vm` + `avg-stage` + `avg-studio-core` + `avg-ffi`.
* Build minimal `apps/studio-win` (C#) and `apps/studio-mac` (Swift) shells with runtime `zh-CN` ↔ `en-US` menu switching, project open/save, core block list editing (`dialogue`, `narration`, `scene`, `characterStage`, `branch`, `if`, `setvar`, `sound`), embedded 60 FPS `wgpu` + `cosmic-text` preview, Save/Load + Rollback, and standalone desktop player export with `.avgpak`.
* **Gate**: `cargo test --workspace` passes 100%; automated lint verifies **0 hardcoded UI strings** outside `i18n/locales/`; `ai-changelog/INDEX.md` and `ai-changelog/entries/` accurately record every completed step.

### Milestone 2 (M2): Cinematic Stage, 11 System Slots & Visual UI Designer
* Implement all 26 built-in Story Blocks, 20+ WGSL camera post-processing filters, 50+ rule-mask transitions, multi-layer parallax scenes, GPU particles, `PerformanceSegment` timeline editor, Flow Graph canvas, Smart Inspector pickers, and `builtin-default-shell` with 4 themes across all 11 System Slots.

### Milestone 3 (M3): Game Database, Time-Machine Snapshots & Offline Voice AI
* Implement Visual Game Database (10 column types), Schedule Event Pool, SQLite + Zstd CAS Time-Machine versioning with visual diff, Excel/Markdown bidirectional script sync, BGM loop waveform editor, and `sherpa-onnx` offline voice alignment + `.lipsync` generation.

### Milestone 4 (M4): Sandboxed Extension SDK, Steamworks & Web Export
* Implement Wasm/QuickJS extension sandbox + SDK type definitions, `steamworks-rs` full integration with graceful fallback, asset compression pipeline, offline Win↔Mac cross-packaging, and Web (`wasm32`) playable demo target.

---

## 7. NON-NEGOTIABLE MANDATE: Anti-Overengineering & Anti-Defensive-Programming Policy

**CRITICAL RULE (Especially for Codex / GPT-class Agents)**: Keep the codebase lean, flat, and deterministic. Reject enterprise ceremony and paranoid defensive clutter.

### 7.1 Strictly Forbidden Overengineering Patterns
1. **NO Single-Implementation Abstractions**: Never create `IFooService`, `IFooRepository`, `AbstractFooManager`, `FooFactory`, `FooStrategy`, or Rust `trait`s when there is only **one** concrete production implementation in the current milestone. Use concrete `struct`s, `enum`s, and free functions. Extract a trait/protocol ONLY when $\ge 2$ real production implementations exist right now.
2. **NO Pass-Through Wrapper Layers**: Never build `UI → Controller → Facade → Service → Adapter → Core` chains that merely forward arguments or convert identical DTOs back and forth. C# and Swift views talk directly to a thin typed state store backed by `avg-ffi`.
3. **NO Speculative Generality (YAGNI)**: Do not add unused generic type parameters, "for future extensibility" config structs, feature flags, plugin hooks, or event buses that have zero active consumers in the current milestone.
4. **NO Heavy DI Containers**: Do not pull in enterprise Dependency Injection / IoC frameworks in C# or Swift where explicit constructor wiring in 20 lines of `Program.cs` / `App.swift` works cleanly.

### 7.2 Strictly Forbidden Defensive Programming ("Parse at Boundaries, Trust Inside")
1. **Validate ONLY at Untrusted System Boundaries**:
   * **Boundaries (Validate & return typed `Result`)**: Disk file I/O, deserializing `project.json` / `.xlsx` / save files, untrusted third-party extension manifests & Wasm/JS sandbox calls, external OS/Steam API availability.
   * **Internal Code (Trust Types, Zero Redundant Checks)**: Once data is parsed into strongly-typed Rust structs/newtypes (`ChapterId`, `BlockId`, `NormalizedCoord`) or FFI ViewModels, **NEVER** re-validate format, range, or nullability inside internal functions.
2. **NEVER Swallow Bugs with Silent Fallbacks**:
   * **FORBIDDEN**: Broad `try { ... } catch (Exception) { return null; }`, empty `catch {}`, indiscriminate Swift `try?` ignoring unexpected failures, or Rust `.unwrap_or_default()` / `if let Some(x) = ...` used to silently skip broken internal invariants.
   * **REQUIRED**: Distinguish expected domain errors (propagate explicitly with typed `Result<T, Error>`) from programmer bugs / invariant violations (fail fast with `assert!` / `unreachable!()` / explicit crash in debug/dev so broken state is caught immediately instead of corrupting user projects silently).
3. **Exhaustive Pattern Matching Over Defensive `default` Branches**:
   * In Rust `match`, Swift `switch`, and C# `switch` expressions over domain enums (`EditorCommand`, `StoryBlock`, `StudioEvent`), match **exhaustively without a catch-all `_ => {}` / `default:`**. Let the compiler force every new variant to be handled explicitly instead of silently no-oping at runtime.
4. **No Defensive Cloning or Redundant Locking**:
   * Do not sprinkle `.clone()`, `Arc<Mutex<...>>`, or thread-safety wrappers "just in case". Follow clear single-owner data flow on the Studio core state and borrow `&T` slices cleanly.

---

## 8. NON-NEGOTIABLE MANDATE: Unified Code Style, Readability & Chinese Commenting Standards

### 8.1 Mandatory Simplified Chinese Comments (`全中文注释规范`)
1. **100% Simplified Chinese Comments**: All module headers (`//!`), doc-comments (`///` in Rust/Swift, `/// <summary>` in C#), inline comments (`//`), `SAFETY` justifications, WGSL shader comments, and `TODO` / `FIXME` notes **MUST be written in clear, idiomatic Simplified Chinese (`zh-CN`)**.
2. **ASCII English Identifiers**: All crate names, file names, types, functions, methods, fields, variables, and enum variants MUST remain concise, idiomatic English. Never use Pinyin or Chinese characters in code identifiers.
3. **Explain *Why*, Never Restate *What***:
   * **REQUIRED**: Document module responsibilities, domain invariants, coordinate space conventions, FFI pointer ownership/lifetimes, rollback restoration subtleties, and non-obvious trade-offs. Every public struct, enum, and FFI boundary function MUST have a concise Chinese doc-comment.
   * **FORBIDDEN**: Noise comments that merely translate syntax line-by-line (e.g., `// 将索引加 1` above `index += 1;`), commented-out dead code, or ASCII banner dividers.
4. **Encoding & Line Endings**: All source and locale files MUST be UTF-8 (without BOM) with `LF` (`\n`) line endings enforced via `.editorconfig` and `.gitattributes`.

### 8.2 Cross-Language Domain Vocabulary & Naming Rules
To ensure a developer or AI agent reading Rust, C#, and Swift sees one cohesive system, **never invent synonyms** for core domain concepts:

| Canonical Term | Forbidden Synonyms | Rust (`snake` / `Pascal`) | C# 13 (`Pascal` / `_camel`) | Swift 6 (`Pascal` / `camel`) |
| :--- | :--- | :--- | :--- | :--- |
| **Chapter** | `Act`, `Episode`, `File` | `Chapter`, `chapter_id` | `Chapter`, `ChapterId` | `Chapter`, `chapterId` |
| **Fragment** | `Section`, `Clip`, `Subscript` | `Fragment`, `fragment_id` | `Fragment`, `FragmentId` | `Fragment`, `fragmentId` |
| **StoryBlock** | `Node`, `CommandItem`, `Op` | `StoryBlock`, `block_id` | `StoryBlock`, `BlockId` | `StoryBlock`, `blockId` |
| **SaveSlot** | `Archive`, `Record`, `SaveFile` | `SaveSlot`, `slot_index` | `SaveSlot`, `SlotIndex` | `SaveSlot`, `slotIndex` |
| **RollbackFrame** | `HistoryStep`, `UndoPlay` | `RollbackFrame` | `RollbackFrame` | `RollbackFrame` |
| **SystemSlot** | `UiHook`, `BuiltinPage` | `SystemSlot` | `SystemSlot` | `SystemSlot` |
| **PerformanceSegment** | `CutsceneTrack`, `AutoTimeline` | `PerformanceSegment` | `PerformanceSegment` | `PerformanceSegment` |
| **EditorCommand** | `StudioAction`, `MutationMsg` | `EditorCommand` | `EditorCommand` | `EditorCommand` |
| **StudioSnapshot** | `IdeStateDto`, `AppPayload` | `StudioSnapshot` | `StudioSnapshot` | `StudioSnapshot` |

### 8.3 Readability & Structural Complexity Budgets
1. **File Size Budget**: Target $\le 400$ lines per file (hard ceiling: **600 lines**, excluding unit tests). When a file grows past this, split along cohesive domain boundaries—never accumulate 2,000-line "God files".
2. **Function Length & Nesting Depth**:
   * Target $\le 50$ lines per function.
   * **Maximum indentation / nesting depth: 3 levels**. Flatten control flow using early returns and guard clauses (`let ... else { return ... };` in Rust, `guard ... else { return }` in Swift, early `if (...) return;` in C#) instead of deeply nested `if / else` pyramids.
3. **No Boolean Parameter Traps or Magic Numbers**:
   * Forbid ambiguous call sites like `switch_scene(id, true, false)`. Use two-variant descriptive enums (e.g., `WaitPolicy::WaitForCompletion`, `GalleryUnlock::AutoAdd`) or named option structs.
   * Forbid bare magic literals; define named constants with explicit unit suffixes (`DEFAULT_TRANSITION_MS`, `LGPAK_CHUNK_BYTES`, `MAX_ROLLBACK_FRAMES`).
4. **Explicit Types at Module Boundaries**: Always annotate clear types on public/module-level signatures; keep local type inference concise where obvious.

### 8.4 Language-Specific Compiler & Linter Gates (Zero-Warning Policy)
* **Rust (`crates/*`)**:
  * Must pass `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` with **zero warnings**.
  * `unsafe` blocks are **forbidden** outside `avg-ffi`, raw window handle attachment, and C-SDK bindings (`Live2D`/`Spine`). Every `unsafe` block MUST be preceded by `// SAFETY: <中文说明内存生命周期与线程安全前提>`.
* **C# 13 / .NET 9 (`apps/studio-win`)**:
  * Enable `<Nullable>enable</Nullable>`, `<ImplicitUsings>enable</ImplicitUsings>`, and `<TreatWarningsAsErrors>true</TreatWarningsAsErrors>` in all `.csproj` files.
  * Use file-scoped namespaces (`namespace AvgStudio.Win;`), `sealed` classes/records by default unless inheritance is required, and verify formatting via `dotnet format --verify-no-changes`.
* **Swift 6 (`apps/studio-mac`)**:
  * Enable **Swift 6 Strict Concurrency** (`-strict-concurrency=complete`), isolating UI stores to `@MainActor`.
  * Prefer immutable `struct` / `enum` value types; forbid force-unwraps (`!`) and `try!` outside provably static test fixtures; format cleanly with `swift-format`.

---

## 9. NON-NEGOTIABLE MANDATE: Performance Architecture & Quantitative SLAs

Performance is a foundational architectural constraint, **not** an afterthought optimization pass. Every subsystem MUST be designed around data locality, zero-allocation hot paths, streaming I/O, and incremental UI updates.

### 9.1 Hard Quantitative Performance Budgets (SLAs)
| Metric | Target SLA | Verification Method |
| :--- | :--- | :--- |
| **Game Cold Startup** | `< 300 ms` from process launch to first rendered Title frame | Release build wall-clock trace |
| **Studio Cold Startup** | `< 800 ms` to interactive workspace; `< 400 ms` to open a 10,000-block project | Release build wall-clock trace |
| **Render Frame Budget** | `< 2.5 ms` CPU + `< 6 ms` GPU per frame at 4K 60/120 Hz (`0` frame spikes `> 16.6 ms` during transitions/autosave) | Built-in frame-time histogram |
| **Memory & VRAM Footprint** | Exported 1080p game: `< 120 MB` RAM & `< 256 MB` VRAM (even on a 20 GB archive); Studio IDE (10k blocks / 5k assets): `< 400 MB` RAM | Heap & `wgpu` allocator counters |
| **Rollback & "Play from Here"** | Snapshot capture `< 50 µs`/step; Rollback restore `< 2 ms`; fast-forward 5,000 blocks `< 15 ms` | `cargo bench` (`criterion`) |
| **FFI Command Round-Trip** | `EditorCommand` → Undo log → incremental `StudioDelta` `< 1 ms` (P99) | FFI latency benchmark |

### 9.2 Mandatory Architectural Performance Mechanisms

1. **Zero-Allocation Render Loop & Smart Pass Culling (`avg-stage`)**:
   * **Zero Per-Frame Allocations**: Pre-allocate persistent GPU uniform/vertex ring buffers and ping-pong render targets. Heap allocations (`Vec::new()`, `String`, `Box`) inside the per-frame `render()` hot path are **forbidden**.
   * **Zero-Cost Inactive Filters**: Although `camera` supports 20+ post-processing parameters, any filter at its identity/neutral value MUST be bypassed completely (0 GPU pass cost); fuse compatible color-grading operations (exposure, contrast, saturation, temperature, vignette, LUT) into a single uber-pass WGSL shader.
   * **Cached Typography & Zero-Reshape Typewriter**: Shape each dialogue paragraph **once** via `cosmic-text` when the line starts and upload glyphs into a persistent shelf-packed LRU GPU Glyph Atlas. Typewriter character reveal MUST only advance the visible glyph instance count / alpha mask—**NEVER re-shape or re-rasterize text on every frame**.
   * **Sprite Batching**: Sort and batch adjacent layers sharing compatible blend modes and texture bind groups to keep standard multi-layer scenes under **25 DrawCalls**.

2. **Predictive Lookahead Streaming & Bounded VRAM LRU Cache (`avg-vm` + `avg-stage`)**:
   * **Branch-Aware Preloading**: A background prefetch worker inspects the next `8–12` upcoming blocks from the current VM cursor—including **all immediate target branches of an upcoming `branch` or `if` block**—to pre-decrypt, decode, and stage textures/audio on background threads before the player clicks.
   * **Strict VRAM Watermark**: Maintain a generational LRU cache for decoded GPU textures (`256 MB` default for 1080p, `512 MB` for 4K). Off-stage backgrounds and unreferenced CGs are evicted deterministically without stalling the render thread.

3. **Copy-on-Write Structural Sharing for Rollback & Undo (`avg-vm` + `avg-studio-core`)**:
   * **FORBIDDEN**: Deep-cloning the entire variable table, mutable database collections, or project chapter AST on every dialogue step or editor keystroke.
   * **REQUIRED**: Use `Arc`-based structural sharing (persistent Copy-on-Write maps/slices) combined with compact operation deltas and periodic keyframes (e.g., every 32 steps), keeping `500` live Rollback frames under **5 MB RAM**.

4. **Memory-Mapped Zero-Copy `.avgpak` & Media Streaming (`avg-vfs` + `avg-audio`)**:
   * Map `.avgpak` archives via `memmap2` and decrypt 1 MB chunks on demand into a bounded, reusable thread-local buffer pool. Never load entire archives or full multi-minute BGM/video files into heap RAM.
   * Stream BGM, long Voice lines, and Video chunks incrementally; cache only short (`< 64 KB`) high-frequency UI/SE sound effects decoded in memory.
   * Use **`BLAKE3`** (multi-threaded SIMD) for fast asset content hashing, **`fast_image_resize`** (AVX2/NEON SIMD) for thumbnail generation, and SQLite **`WAL` mode + prepared statements** for non-blocking asset index & Time-Machine queries.

5. **Incremental FFI Diffs & 100% Native UI Virtualization (`avg-ffi` + Native Shells)**:
   * **Delta-Only FFI Synchronization**: Never serialize the full `Project` or full `Chapter` across `UniFFI` after an edit. Return fine-grained, version-stamped `StudioDelta` payloads (e.g., `BlockUpdated { block_id, patch }`, `AssetThumbnailReady { asset_id }`) and load chapter blocks lazily on tab activation.
   * **Mandatory UI List & Canvas Virtualization**: Every scrollable list/grid/canvas in both shells (10,000-block script editor, 5,000-item Asset Browser, Flow Graph with viewport frustum culling, History log, Game Database table) **MUST use true UI virtualization** (`ItemsRepeater` / `VirtualizingStackPanel` on Windows; AppKit `NSTableView` / `NSCollectionView` or viewport-culled canvas on macOS—avoid non-virtualized SwiftUI `VStack` on large collections).
   * **Generation-Token Cancellation**: Background tasks (fuzzy search, static flow-graph diagnostics, live preview state fast-forwarding) MUST carry a monotonically increasing `generation: u64` token and abort immediately as soon as a newer edit supersedes them.

---

## 10. NON-NEGOTIABLE MANDATE: Dedicated AI Modification Ledger (`ai-changelog/`)

Because multiple AI coding agents (Antigravity, Codex, Claude Code, Cursor, etc.) and human engineers will collaborate on this repository across sessions, **every modification MUST leave a durable, structured audit trail**.

### 10.1 Bootstrap Duty (For the Project-Creating AI Agent)
The first AI agent that creates/scaffolds the project **MUST immediately create the dedicated top-level `ai-changelog/` folder** with the following structure:
1. `ai-changelog/README.md`: Explains the directory purpose, naming convention, append-only rule, and exact Markdown entry template (written in Simplified Chinese).
2. `ai-changelog/INDEX.md`: A chronological master Markdown table with columns:  
   `| 序号 | 时间 (YYYY-MM-DD HH:mm) | AI Agent / 模型 | 里程碑 | 变更摘要 | 详细记录文件 |`
3. `ai-changelog/entries/`: Subdirectory holding immutable, zero-padded sequential log files named:  
   `NNNN-YYYYMMDD-HHMM-<agent-name>-<short-kebab-topic>.md` (e.g., `0001-20261210-1130-antigravity-initial-workspace-scaffold.md`).

### 10.2 Pre-Work Synchronization Rule (Read Before Modifying)
Before planning or editing any code in an existing repository, every AI agent **MUST**:
1. Read `ai-changelog/INDEX.md` to understand current milestone status and history.
2. Read the latest `2–3` files inside `ai-changelog/entries/` to pick up handoff notes, FFI/schema changes, and known constraints without breaking prior work.

### 10.3 Post-Modification Logging Rule (Write After EVERY Change)
**NO SILENT EDITS**: After **every** modification task (feature implementation, bugfix, refactor, schema/locale update, build/test fix) and **before completing your turn**, you **MUST**:
1. Create a new sequential Markdown file in `ai-changelog/entries/` written in **Simplified Chinese (`简体中文`)** (never overwrite, edit, or delete historical entry files—entries are append-only!). Each entry MUST include these 5 sections:
   * **1. 变更元信息**：序号、时间戳、执行 Agent 与模型标识、所属里程碑（`M1`–`M4`）、本次任务目标。
   * **2. 变更文件清单**：按 `新增 (Added)` / `修改 (Modified)` / `删除 (Deleted)` 列出精确相对路径及所属模块。
   * **3. 核心实现与设计说明**：简明阐述本次改动的原因、关键数据结构或 `UniFFI` 契约变化（严禁贴大段重复源码，聚焦决策与逻辑）。
   * **4. 编译与测试验证结果**：列出实际执行的验证命令（如 `cargo test`、`cargo clippy`、`dotnet build`、`swift build`）及通过状态；若当前操作系统无法编译另一端原生壳（例如在 Windows 上未跑 `swift build`），必须诚实注明“待 macOS 环境验证”。
   * **5. 后续交接事项（Handoff Notes）**：给下一次会话或下一个 AI Agent 的衔接点与下一步行动建议。
2. Append a corresponding one-line row to `ai-changelog/INDEX.md`.

---

## 11. Core Architectural Invariants Checklist

1. **NO Hardcoded UI Copy (Comment-Aware Lint)**: Enforce an automated test that **strips comment tokens first** (so mandatory Chinese comments are allowed) and then scans string literals in `.cs`, `.swift`, and `.rs` UI/schema code to guarantee zero hardcoded CJK or English UI copy outside `i18n/locales/`.
2. **NO Platform-Divergent State**: Never parse project JSON or evaluate story expressions in C# or Swift. Rust owns 100% of domain logic.
3. **NO OS-Native Font Shaping on the Game Canvas**: Use `avg-stage` (`cosmic-text`) exclusively for game rendering so line breaks and rich-text tags match pixel-for-pixel on Windows, macOS, and Web.
4. **NO Blocking the UI or Render Thread**: Asset scanning, thumbnail generation, `.avgpak` encryption, SQLite snapshots, and `sherpa-onnx` inference MUST run on background Rust worker pools reporting progress events over FFI.
5. **Deterministic Save & Rollback**: Every RNG roll, branch choice, `if` evaluation, and `callFragment` frame MUST be captured in serializable VM snapshots so rolling back 50 steps and re-advancing never desynchronizes stage visuals or audio.
6. **NO Unlogged Modifications**: Any task that modifies repository files without creating a new entry in `ai-changelog/entries/` and updating `ai-changelog/INDEX.md` is considered **incomplete**.
