# Estudio de Factibilidad y Arquitectura: Motor Gráfico y de Animación Minecraft en Rust (basado en Horizon MIT)

> **Estado:** Fases 0, 1, 2, 3A, 3B, 3C y 3D completadas y validadas en Windows (Suite completa lista para revisión integral)  
> **Fecha:** 2026-12-02  
> **Base seleccionada:** [`arismoko/horizon`](https://github.com/arismoko/horizon) (commit `de8b4e2526`, **100% licencia MIT**, Minecraft Java 26.3)  
> **Referencia upstream evaluada:** [`sunrise-org/sunrise`](https://github.com/sunrise-org/sunrise) (PolyForm Shield 1.0.0)

---

## 0. Resultados Empíricos Verificados (Fases 0 – 3D)

| Prueba Empírica | Resultado | Evidencia Concreta |
| :--- | :---: | :--- |
| **Acceso a base 100% MIT de Horizon** | **APROBADO** | `arismoko/horizon` (commit `de8b4e2526`, 2026-11-15) está en línea bajo licencia **MIT** con Minecraft 26.3, `wgpu 30.0.1`, `naga 30.0.1`, `winit 0.30.13`, `glam 0.30.10`, shaders Iris/OptiFine, HDR, `Compositor`, `entity_skin`, `entity_outline`, `world_primitives`, `ray_query` y mods WASM. |
| **Compilación y prueba GPU de Horizon en Windows** | **APROBADO** | `cargo run --profile fast -p horizon-client-render --example compositor -- --smoke` compiló sin errores (6m 27s en frío con `rustc 1.96.0`) y pasó 20 frames GPU + resize + clipping (`EXIT=0`). |
| **Compatibilidad exacta `wgpu 30` ↔ `egui`** | **APROBADO** | `egui 0.38`, `egui-wgpu 0.38`, `egui-winit 0.38` y `egui_dock 0.23` usan exactamente `wgpu ^30.0` y `winit ^0.30.13`: **cero conflictos de versión** y **copia cero (GPU-to-GPU)** entre la textura offscreen del renderizador 3D y el panel Viewport del editor. |
| **API de renderizado orientado a datos (`gfx::Frame<'a>`)** | **APROBADO** | `horizon-client-render/src/gfx.rs` ya acepta por frame cámara libre (`camera`, `yaw`, `pitch`, `fov_degrees`), `sky`, `fog`, `entities`, `skin` (GPU posing), `glowing` (siluetas de selección), `world_primitives` (gizmos 3D con/sin depth test), `dynamic_lights` + `colored_lights`, `post_effects` y uniforms de shader packs. |
| **Prototipo de Editor Studio (`studio-timeline` + `studio-editor`)** | **APROBADO** | Workspace propio en la raíz del proyecto: 3/3 unit tests en `studio-timeline` + `studio-editor --smoke` aprobado (12 frames GPU renderizados, viewport offscreen dinámico `886x565` con copia cero en GPU, `egui_dock`, rig articulado estilo Minecraft, cámara de director, gizmos 3D y Dope Sheet con scrubbing). |
| **Integración Real Minecraft 26.3 (`studio-horizon` + `horizon-prepare`)** | **APROBADO** | Recursos reales de Minecraft 26.3 preparados en 21.0 s desde instalación legal en `E:\Games\Minecraft\Install` (con OpenJDK 25 portable en `.local/jdk25`). `studio-horizon --smoke` inició en **1.69 s** en **NVIDIA GeForce RTX 4070 SUPER**, meshó bloques reales vanilla 26.3 con `Mesher` (texturas, AO, bioma `minecraft:plains`, agua, linternas, hojas cutout, cielo Overworld) y los mostró **con copia cero en GPU** dentro del Viewport dockeable de `egui_dock` junto a múltiples actores animados, silueta `glowing` de selección y gizmos 3D nativos. |
| **Shader Packs Iris/OptiFine, Export FFmpeg, `.bbmodel` y Mundos `.mca`** | **APROBADO** | **Complementary Reimagined r5.5.1** activado en vivo dentro del Studio Viewport en **0.2 s** (sombras dinámicas reales, bloom de linternas/glowstone, reflejos de agua, 8 programas shader). Exportador determinista probado end-to-end (`20 frames PNG @ 60 FPS` → `render.mp4` H.264 con `ffmpeg`). Nuevo crate `studio-rigging` con importador **Blockbench `.bbmodel`** + **solver 2-Bone IK**, **Graph Editor (F-Curves)**, guardado `.mcstudio.json`, carga en vivo de mundos `.mca` y **Narrative Mode** con triggers y diálogos interactivos de NPC. |
| **Manipulación 3D, Skins 64×64 reales y Extremidades Flexibles + IK (Fase 3A)** | **APROBADO** | Picking 3D por raycast contra OBB de cada hueso, gizmos 3D interactivos **Mover (`G`/`W`)** y **Rotar (`R`/`E`)** con snapping de cuadrícula (`Off`, `1px`, `0.25`, `1 bloque`), handles magenta arrastrables de **2-Bone IK** en vivo, mapeo UV exacto de **skins Minecraft 64×64** con las 9 skins vanilla 26.3 (`steve`, `alex`, `ari`, `efe`, `kai`, `makena`, `noor`, `sunny`, `zuri`) + carga en caliente de `.png` personalizadas, y extremidades doblables estilo BBS 2 (división superior/inferior con UVs exactas). |
| **Play-in-Editor (`F5`), Grabador Flashback y Scripting Rhai (Fase 3B)** | **APROBADO** | Nuevo crate `studio-scripting` (Rhai `1.27` embebido en sandbox con hot-reload en vivo, hooks `on_start`/`on_update`/`on_trigger_enter`/`on_dialogue_action`, inspector de variables de misión y consola integrada). Modo **Play-in-Editor (`F5`)** con snapshot/restauración limpia de escena, físicas voxel sobre chunks reales de Minecraft 26.3 (`ground_height_at`, gravedad `-24 m/s²`, step-up), cámara 1.ª/3.ª persona (`C`) con avatar jugable **Alex**, y grabador **Flashback** a 20 Hz con **Bake to Timeline**. |
| **Editor de Bloques en Vivo estilo Axiom / Godot (Fase 3C)** | **APROBADO** | Raycast 3D DDA exacto (Amanatides-Woo) contra chunks reales de Minecraft 26.3, herramientas **Place / Break / Paint / Brush Sphere (`r=1..5`) / Box Fill (sólido o hueco) / Eyedropper (`Alt+Click`)**, panel acoplable **`Block Palette (26.3)`** con 20 materiales curados + ID arbitrario, pila **Undo/Redo (`Ctrl+Z`/`Ctrl+Y`)** hasta 128 transacciones, re-meshing incremental solo de secciones afectadas y bordes vecinos (AO y face-culling sin costuras), y preview 3D wireframe nativo. |
| **Animación Avanzada (BBS 2 / Blender) y Persistencia de Mundos Editados (Fase 3D)** | **APROBADO** | **Onion Skinning 3D** nativo (siluetas wireframe orientadas cian para pasado y naranja para futuro con atenuación por distancia), curvas cúbicas **Bezier reales** con tangentes In/Out arrastrables y drag de keyframes en el **Graph Editor (F-Curves)**, lector puro Rust de **audio `.wav`** con waveform en la Timeline + generador *Demo Beat 120 BPM* + muxing automático de audio AAC en exportación FFmpeg MP4, decodificación de **texturas PNG embebidas base64 + UVs por cara** de Blockbench `.bbmodel` directo al atlas GPU, y **persistencia delta de bloques editados (`world_edits`)** dentro de `.mcstudio.json` (sin duplicar assets de Mojang). **19/19 tests unitarios** en verde, **0 warnings** y smoke test GPU `--advanced-smoke` (Save → Reset → Reload de bloques + Onion Skinning 3D + Complementary Reimagined) aprobado (`EXIT=0`). |

---

## 1. Resumen Ejecutivo (Veredicto de Factibilidad)

| Dimensión | Veredicto | Resumen |
| :--- | :---: | :--- |
| **Factibilidad Técnica** | **MUY ALTA** | Horizon (MIT) ya resuelve la parte más compleja: motor nativo en Rust con `wgpu 30`, carga rápida de mundos, shaders Iris/OptiFine, HDR, renderizado offscreen, skinning GPU y `Compositor` multi-vista. Además, `gfx::Frame<'a>` está limpiamente desacoplado de la simulación de 20 TPS. |
| **Factibilidad Legal / Licencias** | **ALTA (MIT Libre)** | Partir de `arismoko/horizon` (`de8b4e2526`) otorga **licencia MIT completa**: libertad total para mantenerlo privado, abrirlo como open-source o incluso explorar modelos comerciales en el futuro, manteniendo cumplimiento con Mojang al requerir la copia oficial del juego para assets vanilla. |
| **Idoneidad para Animación (BBS 2 / Flashback / Blender)** | **MUY ALTA** | La combinación de `wgpu` + shader packs Iris/OptiFine + modo `--offscreen` + sistema existente de `Compositor`, proyección de cámara con `roll` (`camera.rs`) y canales de keyframes (`mod_animations.rs`, `cem.rs`) ofrece una base excepcional para un estudio de animación y renderizado determinista. |
| **Idoneidad para Motor de Experiencias / Narrativa (Godot / Unreal / Unity)** | **MEDIA-ALTA (requiere diseño)** | Minecraft corre a 20 TPS fijos con servidor integrado + cliente. Para crear experiencias narrativas, NPCs avanzados, triggers y herramientas personalizadas con comodidad de motor moderno, es necesario introducir una **capa de Escena/Director**, un **doble reloj (Simulación vs Timeline)** y un **sistema de scripting rápido** (Lua/Luau/Rhai + grafos visuales). |

**Conclusión principal:** **Sí es altamente factible** construir un motor gráfico, de animación y de experiencias narrativas sobre `sunrise-org/sunrise`, siempre que:
1. El proyecto sea **open-source y gratuito** (para cumplir con la licencia de Sunrise), o bien se evalúe una de las alternativas de licencia detalladas en la Sección 3.
2. Se adopte una arquitectura de **"Fork Ligero + Capa Studio"** que mantenga el núcleo de Sunrise lo más intacto posible (exponiendo unos pocos puntos de extensión) mientras toda la experiencia de motor/editor vive en crates nuevos y desacoplados.

---

## 2. Análisis Técnico de `sunrise-org/sunrise`

Tras inspeccionar directamente el repositorio `sunrise-org/sunrise` (activo diariamente, ~80+ crates en workspace, Rust edition 2024, `rust-version = "1.95"`), estos son los hallazgos concretos que más impactan nuestro proyecto:

### 2.1. Fortalezas que nos ahorran años de desarrollo

1. **Stack Gráfico Nativo Moderno (`wgpu 30` + `naga` + `winit` + `glam 0.30`)**:
   - Corre nativamente sobre Vulkan, DirectX 12, Metal y OpenGL en Windows, macOS y Linux.
   - Carga chunks ~3–4× más rápido y usa significativamente menos RAM (~1.1–1.7 GB) que Java Edition.
2. **`Compositor` Multi-Vista y Renderizado Offscreen ya existentes**:
   - `crates/sunrise-client-render/src/gfx/compositor` (ejercitado en `examples/compositor.rs` sin necesitar assets de Mojang) ya soporta renderizar vistas del mundo a texturas offscreen (`wgpu::Texture`) y componer múltiples vistas en una sola ventana.
   - **Impacto directo:** Esta es exactamente la primitiva necesaria para incrustar el viewport 3D de Minecraft dentro de un editor con paneles acoplables (estilo Blender / Godot / Unreal) usando `egui-wgpu`, e incluso mostrar vistas simultáneas (cámara de director + vista libre + PiP).
3. **Soporte Nativo de Shader Packs (Iris/OptiFine), HDR, TAA y OIT**:
   - Crates dedicados: `sunrise-glsl`, `sunrise-render-shaderpack`, `sunrise-shaders`, `sunrise-hdr`, `sunrise-optifine`.
   - Incluye modo `--offscreen` y exportación de capturas SDR/HDR.
   - **Impacto directo:** Los animadores pueden previsualizar y renderizar cinemáticas con shaders de Minecraft (BSL, Complementary, Bliss, etc.) de forma nativa y con pipelines de GPU modernos.
4. **Arquitectura Limpia en 3 Capas (`engine` / `platform` / `Sunrise`)**:
   - Documentada en `docs/layers.md`: separa crates portables sin dependencias de escritorio (`sunrise-core`, `sunrise-world`, `sunrise-protocol`, `sunrise-items`, `sunrise-command`, `sunrise-assets`) del renderizador desktop y de la capa de plataforma/extras.
5. **Primitivas de Animación, Modelos y Cámara ya presentes**:
   - `crates/sunrise-client-render/src/camera.rs`: soporta rotación con **roll** (`view_matrix_rolled`), proyección mundo→pantalla (`project_point_rolled`, clave para gizmos 3D y selección) y `view_matrix` marcado como `#[replaceable]`.
   - `crates/sunrise-client-render/src/mod_animations.rs` y `sunrise-sim/src/mobs/keyframes.rs`: ya implementa canales de keyframes (`Position`, `Rotation`, `Scale`), interpolación `Linear` y `CatmullRom`, y registro de targets/interpolaciones personalizadas.
   - `mobs/cem.rs` y `mobs/cem_anim.rs`: soporte para Custom Entity Models (CEM) con jerarquías de partes.
   - `mod_pipelines.rs` y `mod_compute.rs`: soporte para registrar pipelines de render y shaders de cómputo personalizados.
6. **Control Remoto por Socket y MCP (`sunrise-ctl` y `sunrise-mcp`)**:
   - Permite inspeccionar y controlar el motor vía JSON/IPC y Model Context Protocol — abre puertas enormes para automatización, pruebas E2E, integración con herramientas externas y asistencia con IA para staging de escenas.

### 2.2. Desafíos y Fricciones Arquitectónicas (Riesgos Reales)

1. **Arquitectura orientada a Paridad Vanilla 26.3 (No es un ECS ni un Grafo de Escena)**:
   - Sunrise replica fielmente la simulación de Minecraft Java 26.3 (`ServerGame` + `ClientGame`, servidor integrado en hilo separado, NBT con orden de hash Java).
   - No tiene un concepto nativo de "Nodo", "Prefab", "Escena" o "Componente arbitrario" como Godot/Unity/Bevy.
2. **Reloj Fijo de 20 TPS vs Animación Fluida a 60/120+ FPS y Scrubbing**:
   - La simulación avanza hacia adelante en pasos discretos de 50 ms (20 TPS) con interpolación de `partial_tick`.
   - Un editor de animación estilo Blender/BBS 2/Flashback exige **scrubbing bidireccional instantáneo** (ir atrás/adelante en el tiempo), slow-motion continuo, curvas Bezier y evaluación exacta por frame (`t = frame / fps`).
3. **Interfaz de Usuario (`hud_kit` insuficiente para un IDE 3D)**:
   - `hud_kit` es un kit minimalista para overlays/menús estilo Minecraft. No sirve para construir un Dope Sheet, Editor de Curvas (F-Curves), Inspector de propiedades, Árbol de Escena (Outliner), Editor de Nodos de Diálogo ni paneles acoplables.
4. **Tamaño del Repositorio y Costo de Mantenimiento Upstream**:
   - El repositorio pesa ~886 MB, tiene >80 crates y commits constantes.
   - Además, `sunrise-prepare` requiere **JDK 25** y una copia local de Minecraft 26.3 para generar recursos vanilla (en esta máquina actualmente hay `rustc 1.96.0`, `cargo 1.96.0`, `Python 3.14.3` y `Java 21`).
   - Si modificamos indiscriminadamente decenas de crates internos de Sunrise, actualizar con mejoras futuras de Sunrise será inviable.
5. **Mods Nativos (`.smod`) requieren recompilar Rust contra el Build ID exacto**:
   - Excelente para plugins de alto rendimiento, pero demasiado lento para iterar guiones narrativos, diálogos de NPCs, triggers o lógica de eventos dentro del editor.

---

## 3. Análisis Legal, Licencias y Assets (Decisión Crítica)

Antes de escribir código, hay dos restricciones legales que condicionan el modelo de proyecto:

### 3.1. Licencia de Sunrise (`PolyForm Shield 1.0.0 + Sunrise Additional Terms 1.0`)
- **Base histórica (hasta commit `de8b4e2526`, Horizon / fork de ari):** Licencia **MIT** (permisiva).
- **Todo lo añadido por Sunrise después de `de8b4e2526`:** **PolyForm Shield 1.0.0 + Sunrise Additional Terms 1.0**.
  - **Permitido sin pedir permiso:** Crear un fork/producto derivado **totalmente gratuito y de código abierto** (bajo la misma licencia), sin anuncios, sin paywalls, sin early-access pago ni tiendas integradas. Se permiten donaciones no intrusivas (un enlace simple). Debe indicar que es no oficial / basado en Sunrise y **no puede usar** el logo, servicios ni el `SUNRISE_MSA_CLIENT_ID` de Sunrise.
  - **Permitido bajo cualquier licencia (incluso comercial):** Crear **mods**, herramientas externas, packs, videos o contenido usando la API de mods o formatos de archivo (sin empaquetar el juego/código de Sunrise).
  - **Prohibido:** Tomar el código post-`de8b4e2526` de Sunrise para crear un motor/cliente propietario, cerrado o monetizado.

### 3.2. Assets de Minecraft y EULA de Mojang
- Sunrise **no distribuye assets ni código de Mojang**; los extrae localmente de la instalación legal de Minecraft Java 26.3 del usuario.
- **Implicación estratégica para nuestro motor:**
  - **Modo Minecraft Studio:** Usa los recursos preparados de la copia legal del usuario (+ Resource Packs / Shader Packs) para producir animaciones, machinima y mapas narrativos fieles a Minecraft.
  - **Modo Standalone / Open Voxel (a mediano plazo):** Si en el futuro alguien quiere exportar un juego/experiencia narrativa independiente ejecutable sin que el jugador posea Minecraft, el motor debe soportar un **Asset Pack abierto propio** (texturas/modelos/sonidos libres o creados por el usuario) desacoplado de `sunrise-prepare`.

---

## 4. Comparativa de Estrategias Arquitectónicas

| Criterio | Opción A: Fork Ligero + Capa Studio sobre Sunrise *(Recomendada)* | Opción B: Mod Nativo (`.smod`) sobre Sunrise sin modificar | Opción C: Motor Voxel desde cero (`Bevy`/`wgpu`) o desde Horizon MIT (`de8b4e2526`) |
| :--- | :--- | :--- | :--- |
| **Control del Viewport y Editor 3D (Blender/Godot)** | **Total** (docking con `egui-wgpu`, multi-cámara, gizmos 3D, render determinista) | **Muy limitado** (atrapado en la ventana/HUD de Minecraft y hooks disponibles) | **Total** |
| **Fidelidad Minecraft (mundos, física, mobs, shaders Iris)** | **100% inmediata** | **100% inmediata** | **Baja / requiere años** (o muy atrás en versión si se parte de Horizon antiguo) |
| **Doble Reloj, Replay estilo Flashback y Render Offline** | **Total** (control directo sobre simulación, snapshots y frames) | **Parcial / difícil** | **Total** |
| **Mantenimiento frente a Sunrise upstream** | **Manejable** (si se aísla tras una interfaz estrecha `engine-bridge`) | **Mínimo** (pero sujeto a breaking changes de `mod_api`) | **N/A** (independiente) |
| **Modelo de Licencia** | **Open-Source gratuito obligatorio** (PolyForm Shield + Sunrise Terms) | **Cualquier licencia** (incl. comercial) | **100% permisivo** (MIT/Apache) |

**Recomendación:** **Opción A (Fork Ligero + Capa Studio)** si el objetivo es construir un proyecto open-source ambicioso con capacidades reales de motor gráfico y estudio de animación nativo estilo Minecraft.

---

## 5. Arquitectura Propuesta del Motor ("Studio Layer" sobre Sunrise)

La filosofía arquitectónica es mantener una **frontera delgada y estable (`studio-bridge`)** entre Sunrise y nuestro motor de creación:

```mermaid
flowchart TB
    subgraph Editor["Capa de Editor / IDE (egui + egui_dock + gizmos 3D)"]
        Viewport["Viewport 3D Interactivo (Multi-Cámara / Orbit / Fly)"]
        Outliner["Árbol de Escena (Scene Tree / Prefabs)"]
        Timeline["Timeline / Dope Sheet / F-Curve Editor"]
        Inspector["Inspector & Herramientas Personalizadas"]
        NodeGraph["Editor Visual (Diálogos / Eventos / Shaders)"]
    end

    subgraph StudioCore["Capa Motor Creativo (Crates propios, desacoplados)"]
        Scene["studio-scene (ECS / Grafo de Escena / Prefabs)"]
        Director["studio-director (Doble Reloj: Timeline f64 vs Sim 20 TPS)"]
        Rigging["studio-rigging (Huesos, FK/IK, Bendable Limbs, .bbmodel/.gltf)"]
        Replay["studio-replay (Grabador Delta estilo Flashback + Time-Warp)"]
        Narrative["studio-narrative (NPCs, Behavior Trees, Diálogos, Quests)"]
        Scripting["studio-scripting (Lua/Luau o Rhai + Hot-Reload)"]
        Export["studio-export (Render Offline Determinista -> PNG/EXR/FFmpeg)"]
    end

    subgraph Bridge["Frontera Estrecha (studio-bridge)"]
        B1["Offscreen Texture Target (Compositor)"]
        B2["Camera & Projection Override"]
        B3["Custom Mesh / Rig / Gizmo Render Pass"]
        B4["Tick Pause / Step / World Snapshot Hooks"]
        B5["Input Routing (Editor vs Play Mode)"]
    end

    subgraph Sunrise["Núcleo Sunrise (Modificaciones Mínimas)"]
        Render["sunrise-client-render (wgpu 30, Iris Shaders, HDR, Mesher)"]
        World["sunrise-world / sunrise-level (Chunks, Luz, Colisiones, Worldgen)"]
        Sim["sunrise-sim / sunrise-gameplay (Física, Redstone, Mobs, Server)"]
        Assets["sunrise-assets / packs (Vanilla 26.3, Resource Packs, CEM)"]
    end

    Editor --> StudioCore
    StudioCore --> Bridge
    Bridge --> Sunrise
```

### 5.1. Pilares Funcionales por Inspiración

#### A. Viewport 3D y Flujo de Trabajo (Blender + Godot + Unreal)
- **Interfaz acoplable (`egui` + `egui_dock` sobre `egui-wgpu`):** Ventanas movibles/guardables por perfil de trabajo (*Layout de Animación*, *Layout de Mundo/Escena*, *Layout Narrativo*, *Layout de Render*).
- **Navegación 3D:** Modos Orbit (estilo Blender), Fly (estilo Unreal/Godot) y Primera Persona (jugabilidad).
- **Gizmos y Selección 3D:** Raycasting de bloques, entidades y huesos + Gizmos de Traslación/Rotación/Escala (espacio Global y Local), snapping a grilla de bloque (1.0, 0.5, 1/16 de bloque = 1 pixel Minecraft!).
- **Play-In-Editor (PIE):** Botón instantáneo `Play / Pause / Stop` que toma un snapshot del estado de la escena, entrega el control al jugador/narrativa, y restaura todo limpiamente al detenerse.

#### B. Sistema de Animación y Rigging Nativo (BBS 2 + Blender)
- **Jerarquía de Huesos y Rigs Minecraft:**
  - Soporte nativo para modelos vanilla, **Blockbench (`.bbmodel`)**, **glTF/GLB** y **CEM**.
  - **Deformación/Bendable Limbs:** Geometría subdividida en codos/rodillas/torso para lograr animaciones expresivas estilo Blender/BBS manteniendo el arte voxel.
  - **FK + IK:** Cinemática directa e inversa (2-bone IK para piernas/brazos, constraints *Look-At* para cabeza/ojos y *Child-Of* para sujetar ítems/armas).
  - **Expresiones Faciales:** Capas animables de ojos, cejas y boca (UV/sprite o geometría 3D) con soporte de lip-sync básico.
  - **Onion Skinning:** Previsualización translúcida de frames anteriores y posteriores en el viewport.
- **Secuenciador y Curvas (Timeline + Graph Editor):**
  - Pistas sincronizadas: Transformación, Poses de Huesos, Cortes de Cámara, Parámetros de Cámara (FOV, Roll, Shake, DOF), **Curvas de Shaders** (hora del día, niebla, exposición, clima), Bloques/Props animados (puertas, maquinaria), Partículas, Audio (con forma de onda y scrubbing) y Eventos/Triggers.
  - Interpolaciones: Constant (Step), Linear, Bezier (handles libres/alineados), Catmull-Rom y Easing presets.

#### C. Grabación de Jugabilidad y Replay (Flashback)
- **Grabación No-Destructiva por Deltas:** Captura el flujo de movimiento del jugador, acciones, entidades, cambios de bloques y partículas en un archivo compacto.
- **Integración con la Timeline:** Una grabación de Flashback aparece como un **Replay Clip** en el secuenciador. Desde ahí puedes:
  - Aplicar curvas de **Time-Warping** (cámara lenta fluida / timelapse).
  - Ocultar o reemplazar actores específicos.
  - Montar cámaras con *Track Entity* u *Orbit* encima de lo grabado.
  - Combinar grabaciones en vivo con actores animados manualmente fotograma a fotograma (fusión Flashback + BBS 2).

#### D. Experiencias Narrativas, NPCs y Herramientas Personalizadas (Godot / Unity / Unreal)
- **Árbol de Escena y Prefabs:** Agrupar estructuras de bloques (schematics), NPCs, luces, zonas de trigger, cámaras y scripts en prefabs reutilizables.
- **Sistema de NPCs y Dirección Narrativa:**
  - Estados de IA híbridos: un NPC puede pasar sin cortes de un comportamiento autónomo (patrulla, mirar al jugador, interactuar) a una **secuencia cinematográfica coreografiada** en la timeline y volver a su IA.
  - **Editor de Diálogos Ramificados** (estilo Yarn Spinner / Ink visual): elecciones del jugador, variables de estado/reputación, cámara automática de diálogo, disparadores de gestos/expresiones y audio de voz.
- **Scripting Rápido y Extensibilidad del Creador:**
  - Motor de scripting embebido (**Luau** o **Rhai**) con hot-reload instantáneo (sin esperar compilación de Rust) para que el creador escriba mecánicas, misiones, HUDs personalizados y herramientas propias del editor (pinceles, generadores, inspectores).
  - API declarativa para definir **herramientas personalizadas dentro del juego/editor** (ej. configurar un sistema de combate, inventario narrativo, menú de pistas o clima dinámico por zona).

#### E. Renderizado Final y Exportación
- **Exportador Determinista de Video/Secuencias:** Desacopla el reloj del tiempo real, avanza exactamente `1 / fps` por fotograma (con soporte para subframes de Motion Blur), espera a que chunks y shaders converjan y vuelca los frames desde `wgpu` a PNG/EXR o directamente a **FFmpeg** (MP4/ProRes/WebM) + mezcla de pistas de audio de la timeline.

---

## 6. Riesgos Técnicos Clave y Mitigaciones

| Riesgo | Severidad | Mitigación |
| :--- | :---: | :--- |
| **Acoplamiento fuerte con Sunrise dificulta rebases futuros** | Alta | Aislar toda modificación a Sunrise detrás del crate `studio-bridge` (meta: <15 archivos tocados en Sunrise, marcados claramente con comentarios/feature flag `studio`). |
| **Conflictos entre `egui-wgpu` y el render graph / HDR de Sunrise** | Media | Usar el `Compositor` existente de Sunrise para que el mundo se dibuje a un `wgpu::Texture` SDR/tonemapped, y `egui` componga esa textura como imagen en su propio pass final sobre la swapchain. |
| **Tiempos de compilación largos en un workspace de 80+ crates** | Media | Desarrollar los crates `studio-*` con pruebas unitarias y sandboxes independientes (usando el ejemplo minimalista de `sunrise-client-render` / mock renderer) antes de enlazar el binario completo de `sunrise-game`. |
| **Desincronización entre física/partículas vanilla (20 TPS) y scrubbing arbitrario** | Alta | Separar explícitamente *Modo Live/Simulación* de *Modo Secuencia/Replay*. En scrubbing de timeline, los clips grabados usan snapshots periódicos + deltas (keyframes de estado de mundo) para saltar a cualquier instante en milisegundos. |
| **Dependencia de JDK 25 y copia de MC 26.3 para correr el cliente completo** | Baja-Media | En el PoC temprano, validar el viewport y gizmos usando el renderizador sin assets vanilla (como `examples/compositor.rs` + malla voxel sintética) y en paralelo preparar el entorno con JDK 25 + MC 26.3 para pruebas con mundos reales. |

---

## 7. Plan de Validación Empírica por Fases (De Cero a PoC Funcional)

En lugar de diseñar en papel durante meses, proponemos validar la factibilidad con **4 spikes incrementales y medibles**:

### Fase 0: Setup de Referencia y Prueba de Compilación (3–5 días)
- Definir definitivamente el rumbo de licencia (Fork Open-Source gratuito sobre Sunrise vs alternativa).
- Configurar `sunrise` como referencia/submódulo o fork local, verificar compilación de `sunrise-client-render` y ejecutar `cargo run -p sunrise-client-render --example compositor` en Windows.
- Evaluar tiempos de build incremental (`fast` profile) y requisitos de entorno (JDK 25 si se preparan recursos de MC 26.3).

### Fase 1: PoC de Viewport Embebido + Editor Dockeable (1–2 semanas)
- Integrar `egui` + `egui_dock` + `egui-wgpu` con el `Compositor` de Sunrise.
- Renderizar un mundo real (o escena voxel de Sunrise) dentro de un panel `Viewport` redimensionable en vivo.
- Implementar cámara libre Orbit/Fly (sobrescribiendo `camera.rs`), un gizmo 3D básico proyectado con `project_point_rolled` y un **Timeline mínimo** que anime la posición/rotación/FOV de la cámara a 60 FPS fluidos.
- **Criterio de éxito:** Demostrar integración fluida `wgpu` + `egui` + cámara de Sunrise a ≥60 FPS sin parpadeos ni cuellos de botella.

### Fase 2: PoC de Rigging, Animación de Personaje y Exportación (2–3 semanas)
- Crear `studio-rigging` y `studio-timeline`: cargar un modelo de personaje estilo Minecraft con jerarquía de huesos (cabeza, torso, brazos, piernas) e inyectarlo en el render pass de entidades de Sunrise.
- Implementar keyframing por hueso en la timeline (interpolación Linear/Bezier), scrubbing suave y un botón **"Exportar a PNG / FFmpeg"** determinista.
- **Criterio de éxito:** Animar una escena corta de 5 segundos con cámara + personaje y exportar un video fluido a 60 FPS (idealmente con un shader pack activo).

### Fase 3: PoC de Grabación Flashback + Escena Narrativa con NPC (3–4 semanas)
- Implementar grabador básico de acciones del jugador → clip editable en timeline con slow-motion.
- Añadir `studio-scene` + `studio-narrative` + scripting embebido (Lua/Rhai): colocar un NPC, una zona de trigger y un diálogo ramificado que dispare una cinemática corta y devuelva el control al jugador al terminar.
- **Criterio de éxito:** Probar el ciclo completo *Editar → Play Mode → Interacción con NPC → Cinemática → Volver a Editar* sin corromper el mundo.

---

## 8. Decisiones Clave para Comenzar

Para pasar del estudio a la acción en la Fase 0, conviene definir 3 puntos:
1. **Licencia y visión del producto:** ¿El proyecto será **open-source y gratuito** (100% compatible con fork de Sunrise bajo PolyForm Shield + Sunrise Terms), o necesitas libertad comercial/propietaria (lo que nos llevaría a evaluar Horizon MIT `de8b4e2526` o un motor `wgpu`/Bevy limpio)?
2. **Primer foco de validación (PoC #1):** ¿Quieres priorizar primero el **Viewport + Timeline + Animación 3D** (lado BBS 2 / Blender) o primero el **Editor de Escenas + NPCs/Narrativa**?
3. **Entorno local de pruebas:** ¿Tienes instalada una copia legal de **Minecraft: Java Edition 26.3** en esta PC (para probar mundos y assets reales de Sunrise) o prefieres que el primer PoC arranque sin depender aún de los assets de Mojang?
