# Análisis Arquitectónico Profundo: Unificación 1:1 con Horizon + Ecosistema de Mods `.hmod`

> **Diagnóstico transparente:** ¿Por qué hasta ahora el modo juego de `studio-horizon` se sentía como "otro juego con bloques de Minecraft dentro"?  
> **Respuesta directa:** Porque `studio-horizon` solo importó 5 crates de renderizado de Horizon (`horizon-client-render`, `horizon-assets`, `horizon-core`, `horizon-shaders`, `horizon-world`) y construyó encima una capa propia simplificada de física, inventario y generación procedural. **Mientras tanto, el juego 1:1 completo de Minecraft 26.3 ya vive entero dentro de `vendor/horizon/crates/horizon-client` y `horizon-game`** (mundo procedural real con biomas/cuevas/aldeas, mobs con IA real, picado progresivo con grietas y drops, crafteo, hornos, cofres, redstone, audio/música, Nether/End y sistema nativo de mods `.hmod`).

---

## 1. Mapa Real de lo que Ya Existe en `vendor/horizon` (100% MIT)

| Capacidad Minecraft 26.3 | Existe 1:1 en `vendor/horizon` | Qué usa `studio-horizon` hoy | Brecha actual |
| :--- | :---: | :---: | :--- |
| Renderizado 3D, chunks, mesher, shaders Iris/OptiFine, luces dinámicas | `horizon-client-render` | **SÍ (100%)** | Ninguna (incluso extendido con `PostFxPass` GPU) |
| Sprites GUI 26.3 (`hotbar.png`, `inventory.png`, corazones, comida, 831 ítems) | `horizon-assets` + `prepared-26.3` | **SÍ (14/14 sprites + 831 ítems)** | Recién activados por defecto en Inventario y Hotbar |
| FPS Pointer Lock + Rueda de ratón calibrada | `horizon-client-input` | **SÍ (recién añadido en `studio-horizon`)** | Falta animación de mano/brazo 1.ª persona (`first_person.rs`) y grietas de picado |
| Mundo procedural real 1:1 (cuevas, ríos, aldeas, biomas, Nether, End) | `horizon-world::worldgen` + `horizon-client::vanillagen` | No (usa generador ligero `studio-world`) | Conectar `horizon-world::worldgen` o embeber `horizon-client::Game` |
| Mobs reales 1:1 + IA + loot + combate + spawns naturales | `horizon-client::mobs` + `creatures.rs` | No (solo actores/NPCs de Studio) | Embeber `horizon-client::Game` o puente de entidades |
| Picado progresivo, crafteo 2×2/3×3, hornos, cofres, redstone, TNT, botes/vagonetas | `horizon-client::{crafting,stations,menu,redstone}` | No (rompe/coloca instantáneo + inventario 36 slots) | Embeber `horizon-client::Game` |
| Audio vanilla 26.3 (pasos, bloques, música, ambiente) | `horizon-client-render::{audio,sound_engine}` | No (usa cues sintetizados) | Conectar `sound_engine` de Horizon |
| Sistema de Mods Dinámicos (`.hmod`, Content Mods + WASM/Rust + `--dev-mod`) | `horizon-mod-package`, `horizon-mod-api`, `horizon-mod-wasm`, `horizon-mod-host` | Aún no conectado | **Oportunidad enorme:** Exportador nativo `.hmod` desde MC Rust Studio |
| Control remoto en vivo y MCP (`--control`, `horizon-ctl`) | `horizon-client::control` + `horizon-mcp` | Recién habilitado en el lanzador 1:1 | Puente live Studio ↔ `horizon-client` |

---

## 2. Arquitectura Objetivo: Motor Unificado en 3 Capas (1:1 Minecraft + Modular + Mods `.hmod`)

Para lograr tu visión exacta —que **por defecto todo sea 1:1 Minecraft real**, que **cualquier subsistema sea modular y modificable** por humanos o IA, y que puedas exportar tanto **experiencias standalone** (tipo *Subway Surfers*, *NarrativeCraft*, *RPG*) como **mods dinámicos `.hmod`** para Minecraft base— la arquitectura óptima tiene **3 capas limpias**:

```mermaid
flowchart TD
    subgraph L1["Capa 1: Núcleo 1:1 Horizon Minecraft 26.3 (MIT)"]
        HC["horizon-client::Game (Tick 20 TPS, Worldgen Vanilla, Mobs, Crafteo, Redstone, Sonido, Inventario 1:1)"]
        HR["horizon-client-render (wgpu 30, Iris Shaders, Dynamic Colored Lights, First-Person Hand)"]
        HM["horizon-mod-host / .hmod Runtime (Content Mods + WASM/Native Hooks)"]
    end

    subgraph L2["Capa 2: Capa de Overrides Modulares + Estudio (MC Rust Studio)"]
        OV["Override Bus (solo interviene donde el proyecto sobrescribe): Cámara | Movimiento | UI/HUD | Reglas | Post-FX"]
        AN["Animación & Cinemáticas (studio-timeline, studio-rigging, studio-cinematics, PostFxPass GPU)"]
        LG["Narrativa & Lógica (studio-logic Node Graph + Ink Story, studio-scripting Rhai, NPC AI)"]
        ED["IDE Dockeable (studio-editor: Build / Animate / Logic / Playtest)"]
    end

    subgraph L3["Capa 3: Doble Pipeline de Exportación (100% Mojang-Compliant)"]
        EX1["Export 1: Experiencia Standalone (.mcstudio.json + Launcher verificando 26.3 legal)"]
        EX2["Export 2: Mod Nativo Horizon (.hmod: horizon-mod.toml + assets/ + data/ + mod.wasm)"]
    end

    L1 --> L2
    L2 --> EX1
    L2 --> EX2
    EX2 -. "--dev-mod / carpeta mods/" .-> HM
```

---

## 3. Cómo Abordar la Unificación por Fases (Pragmático y Sin Romper Nada)

### Fase U0 — Ya implementada hoy (Inmediata)
- **FPS Pointer Lock real** (`CursorGrabMode::Locked` + `DeviceEvent::MouseMotion`) en Play Mode y 1.ª persona de Build.
- **Rueda de ratón calibrada** (`raw_scroll_delta` con acumulador por muesca: 1 clic = 1 slot exacto; zoom de órbita suave estilo Blender).
- **UI 1:1 extraída de assets reales 26.3 por defecto:** `container/inventory.png` real en la pantalla de Inventario (`E`) y `hotbar.png` + `hotbar_selection.png` reales tanto en `Playtest` como en `Build`.
- **Acceso directo `1:1 Minecraft 26.3 (Horizon Survival / Creative)`** dentro del menú `Experiences` del editor para lanzar el cliente completo 1:1 de Horizon (`horizon-client.exe`) contra `.local/prepared-26.3` con `--control`.

### Fase U1 — Puente Real de Motor 1:1 (`horizon-client` embebido o acoplado en Viewport)
Existen **2 rutas técnicas** para traer el 100% de la lógica real de Minecraft 26.3 dentro del Viewport del editor:

1. **Ruta Recomendada (Híbrida Progresiva — Cero Regresiones):**
   - **Paso U1-A (Worldgen + Sonido + Mano 1.ª Persona + Picado real en `studio-horizon`):**
     - Reemplazar nuestro `procgen.rs` simplificado por el **generador vanilla real de `horizon-world::worldgen`** cuando el usuario elija `"Vanilla 26.3 Overworld"` (cuevas, biomas, ríos, árboles y estructuras 1:1!).
     - Conectar `horizon-client-render::sound_engine` para sonidos reales de pasos, rotura/colocación y música 26.3.
     - Renderizar la **mano/ítem en 1.ª persona** (`Frame::hand` / `Frame::hand_items` ya existen en `horizon-client-render::gfx::Frame`!) y el progreso de picado (`crumbling_sprite` ya existe en `Frame`!).
   - **Paso U1-B (Host del `Game` real de `horizon-client` en Modo "Play 1:1 Vanilla"):**
     - Exponer en `vendor/horizon/crates/horizon-client` una entrada embebible `EmbeddedGame::new(renderer_ctx, resources, world)` que corra el `tick_world()` real de 20 TPS (mobs reales, crafteo real, hornos, redstone, IA, física `motion.rs`) y entregue su `gfx::Frame` directamente a nuestro `PostFxPass` + `egui_dock` Viewport!
     - El **Override Bus** permite activar/desactivar por experiencia:
       - `movement_override: None` (usa `horizon-client::motion` 1:1) vs `Some(LaneRunner3D | TopDownRpg | CustomRhai)`
       - `camera_override: None` (usa cámara 1.ª/3.ª persona vanilla) vs `Some(DirectorCam | Cutscene | Orbit)`
       - `hud_override: Vanilla26_3` (usa HUD/Inventario 1:1 real) vs `Custom(HudLayoutConfig)`
       - `menu_override: VanillaTitle` vs `Custom(MainMenuConfig)`

### Fase U2 — Exportador de Mods Dinámicos `.hmod` (MC Rust Studio como Mod Maker + AI Mod Studio)
Horizon ya soporta `--dev-mod <carpeta o .hmod>` y un formato estándar limpio de mod:

```text
mi_mod.hmod (ZIP)
├── horizon-mod.toml          # Metadatos, id, versión, dependencias, entrypoints
├── assets/<mod_id>/          # Texturas, modelos .bbmodel convertidos, sonidos, idiomas
├── data/<mod_id>/            # Bloques, ítems, recetas, loot tables, biomas, estructuras
└── mod.wasm (opcional)       # Código compilado desde nuestros Nodos / Rhai / plantilla Rust -> horizon-mod-api
```

**Flujo de trabajo Humano + IA que esto habilita:**
1. En **MC Rust Studio**, creas un nuevo bloque, un ítem, un NPC con diálogo/comportamiento, o una mecánica en **Node Graph / Ink / Rhai**.
2. Pulsas **`Test as Mod in 1:1 Minecraft`**: Studio empaqueta automáticamente la carpeta dev-mod (`horizon-mod.toml` + `assets/` + `data/` + `mod.wasm`) y lanza `horizon-client --dev-mod .local/dev_mods/<mi_mod> --control` para probar tu mod **en vivo dentro de Minecraft 26.3 real** (con mobs, crafteo, supervivencia y mundo vanilla reales!).
3. Cuando estás satisfecho, eliges el formato de salida:
   - **`Export Standalone Experience`**: juego independiente (como *Subway Surfers* o *The Whispering Cave*) con menú propio, reglas y física sobrescrita.
   - **`Export Horizon Mod (.hmod)`**: paquete de mod estándar reutilizable e instalable en cualquier instancia de Minecraft 26.3 sobre Horizon junto a otros mods.

---

## 4. Ventaja Clave para Colaboración Humano + IA
Al estructurar el motor como **Núcleo 1:1 Horizon + Overrides Declarativos (JSON/Rhai/Ink) + Exportador `.hmod`**:
- Una **persona** trabaja visualmente con paneles claros (Build, Animate, Logic, Lighting & FX, UI & Menu) sobre Minecraft auténtico.
- Una **IA** puede leer `docs/master-expansion-plan.md`, `docs/extended-v2-architecture.md` y `vendor/horizon/docs/modding/src/llms.txt` para generar directamente nuevos bloques, recetas, conductas de NPCs, guiones Ink, scripts Rhai, shaders Post-FX o módulos Rust/WASM `.hmod` sin romper jamás la base 1:1 de Minecraft.
