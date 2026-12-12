//! Standalone `wgpu 30.0.1` full-screen WGSL GPU Post-Processing pass and multi-viewport
//! target pool for MC Rust Studio V4 (`studio-engine`).
//!
//! Reads a rendered viewport texture and writes the post-processed frame into an identically
//! sized GPU texture (`RENDER_ATTACHMENT | TEXTURE_BINDING | COPY_SRC`) with zero CPU copies.
//!
//! Supported real-time GPU effects:
//! - Optional VHS / CRT barrel curvature, horizontal tracking wobble, scanlines & static
//! - Optional Retro Pixelate UV quantization (`retro_pixel_size > 1.0`)
//! - Targeted or Full-Screen Censor Mosaic (`censor_mosaic > 0.001` inside `censor_rect`)
//! - Optional Glitch animated horizontal slice tearing & RGB channel split
//! - Radial Chromatic Aberration
//! - 9-tap Poisson disc Depth of Field (DoF) radial bokeh blur
//! - 9-tap Full-Screen Gaussian/Poisson Blur (`blur_strength`)
//! - 5-tap Cinematic Radial Zoom Blur (`radial_blur`)
//! - 8-tap Soft Highlight Bloom Glow (`bloom_glow`)
//! - Exposure, Contrast, Saturation, Temperature & Tint color grading
//! - Smooth Rec.709 Grayscale / Monochrome Mix (`grayscale_mix`)
//! - Negative / Horror Color Invert Mix (`invert_mix`)
//! - Retro Color Posterization (`retro_color_steps >= 2.0`)
//! - High-Frequency TV/Horror Static Noise (`static_noise`)
//! - Animated Film Grain & elliptical Vignette
//! - Live hot-reloadable Custom WGSL snippet (`// __STUDIO_CUSTOM_FX__`)
//! - Cinematic Letterbox / Pillarbox bars (`letterbox_aspect > 0.0`)
//! - Fade-to-Black (`fade_black`) & White Flash (`flash_white`)
//!
//! [`PostFxPool`] manages independent [`PostFxPass`] targets keyed by viewport ID so the Main
//! Viewport, Director Camera PiP, and any Auxiliary Viewports can each run independent PostFX
//! passes simultaneously without thrashing GPU textures.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};
use studio_cinematics::{CameraLensConfig, CinematicsState, PostFxStack};

/// Default custom WGSL snippet re-exported for live shader editing and hot-reload.
#[allow(unused_imports)]
pub use studio_cinematics::DEFAULT_CUSTOM_WGSL_SNIPPET;

/// Hook marker inside [`POSTFX_WGSL`] where user custom WGSL snippets are substituted.
pub const CUSTOM_FX_HOOK_MARKER: &str = "// __STUDIO_CUSTOM_FX__";

const UNIFORM_FLOATS: usize = 44;
const UNIFORM_BYTES: usize = UNIFORM_FLOATS * std::mem::size_of::<f32>();

/// Builds the full WGSL source by substituting `custom_snippet` into [`POSTFX_WGSL`] at
/// [`CUSTOM_FX_HOOK_MARKER`].
pub fn build_postfx_wgsl_source(custom_snippet: &str) -> String {
    POSTFX_WGSL.replace(CUSTOM_FX_HOOK_MARKER, custom_snippet)
}

/// Public GPU shader source exposed for validation and inspection.
pub const POSTFX_WGSL: &str = r#"
struct PostFxUniforms {
    // x: width, y: height, z: time_seconds, w: enabled (0.0 or 1.0)
    resolution_time: vec4<f32>,
    // x: exposure, y: contrast, z: saturation, w: temperature
    grade: vec4<f32>,
    // x: tint, y: vignette, z: chromatic_aberration, w: film_grain
    optics: vec4<f32>,
    // x: glitch_intensity, y: vhs_intensity, z: retro_pixel_size, w: retro_color_steps
    stylized: vec4<f32>,
    // x: letterbox_aspect, y: fade_black, z: flash_white, w: dof_strength
    framing: vec4<f32>,
    // x: focus_distance, y: focus_center_x, z: focus_center_y, w: aperture_fstop
    dof_focus: vec4<f32>,
    // x: blur_strength, y: censor_mosaic, z: static_noise, w: grayscale_mix
    camera_fx_a: vec4<f32>,
    // x: x_min, y: y_min, z: x_max, w: y_max (normalized [0..1] censor region)
    censor_rect: vec4<f32>,
    // x: bloom_glow, y: radial_blur, z: invert_mix, w: custom_strength
    camera_fx_b: vec4<f32>,
    // x: fisheye_curvature, y: crt_scanlines, z: crt_phosphor_mask, w: crt_bezel
    crt_optics: vec4<f32>,
    // x: crt_flicker, y: lcd_green_mix, z: reserved, w: reserved
    crt_fx: vec4<f32>,
};

@group(0) @binding(0)
var src_tex: texture_2d<f32>;
@group(0) @binding(1)
var src_sampler: sampler;
@group(0) @binding(2)
var<uniform> u: PostFxUniforms;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var out: VsOut;
    let x = f32((vid & 1u) << 2u) - 1.0;
    let y = f32((vid & 2u) << 1u) - 1.0;
    out.clip_pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + vec3<f32>(dot(p3, p3.yzx + vec3<f32>(33.33)));
    return fract((p3.x + p3.y) * p3.z);
}

fn luma709(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn sample_clamped(uv: vec2<f32>) -> vec3<f32> {
    let clamped = clamp(uv, vec2<f32>(0.0005), vec2<f32>(0.9995));
    return textureSampleLevel(src_tex, src_sampler, clamped, 0.0).rgb;
}

fn sample_chromatic(uv: vec2<f32>, ca_offset: vec2<f32>, glitch_split_x: f32) -> vec3<f32> {
    let total_off = ca_offset + vec2<f32>(glitch_split_x, 0.0);
    if (dot(total_off, total_off) < 1e-10) {
        return sample_clamped(uv);
    }
    let r = sample_clamped(uv + total_off).r;
    let g = sample_clamped(uv).g;
    let b = sample_clamped(uv - total_off).b;
    return vec3<f32>(r, g, b);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let res = max(u.resolution_time.xy, vec2<f32>(1.0, 1.0));
    let time = u.resolution_time.z;
    let enabled = u.resolution_time.w;

    if (enabled < 0.5) {
        let passthrough = textureSampleLevel(src_tex, src_sampler, in.uv, 0.0);
        return vec4<f32>(passthrough.rgb, 1.0);
    }

    let exposure = u.grade.x;
    let contrast = u.grade.y;
    let saturation = u.grade.z;
    let temperature = u.grade.w;

    let tint = u.optics.x;
    let vignette = u.optics.y;
    let chromatic_ab = u.optics.z;
    let film_grain = u.optics.w;

    let glitch = u.stylized.x;
    let vhs = u.stylized.y;
    let pixel_size = u.stylized.z;
    let color_steps = u.stylized.w;

    let letterbox_aspect = u.framing.x;
    let fade_black = clamp(u.framing.y, 0.0, 1.0);
    let flash_white = clamp(u.framing.z, 0.0, 1.0);
    let dof_strength = max(u.framing.w, 0.0);

    let focus_dist = max(u.dof_focus.x, 0.5);
    let focus_center = u.dof_focus.yz;

    let blur_strength = clamp(u.camera_fx_a.x, 0.0, 1.0);
    let censor_mosaic = clamp(u.camera_fx_a.y, 0.0, 1.0);
    let static_noise = clamp(u.camera_fx_a.z, 0.0, 1.0);
    let grayscale_mix = clamp(u.camera_fx_a.w, 0.0, 1.0);

    let censor_min = min(u.censor_rect.xy, u.censor_rect.zw);
    let censor_max = max(u.censor_rect.xy, u.censor_rect.zw);

    let bloom_glow = clamp(u.camera_fx_b.x, 0.0, 1.0);
    let radial_blur = clamp(u.camera_fx_b.y, 0.0, 1.0);
    let invert_mix = clamp(u.camera_fx_b.z, 0.0, 1.0);
    let custom_strength = clamp(u.camera_fx_b.w, 0.0, 1.0);

    let fisheye_curve = clamp(u.crt_optics.x, 0.0, 1.0);
    let crt_scanlines = clamp(u.crt_optics.y, 0.0, 1.0);
    let crt_phosphor = clamp(u.crt_optics.z, 0.0, 1.0);
    let crt_bezel = clamp(u.crt_optics.w, 0.0, 1.0);
    let crt_flicker = clamp(u.crt_fx.x, 0.0, 1.0);
    let lcd_green_mix = clamp(u.crt_fx.y, 0.0, 1.0);
    let flashlight_beam = clamp(u.crt_fx.z, 0.0, 1.5);

    let aspect = res.x / res.y;
    let aspect_inv = vec2<f32>(1.0 / aspect, 1.0);

    var uv = in.uv;
    var crt_outside = false;
    var bezel_mask = 1.0;
    var crt_rim_highlight = 0.0;

    // 1. Standalone Fisheye / Retro CRT Barrel Curvature + Optional VHS Tracking Wobble
    let total_curve = fisheye_curve * 0.36 + vhs * 0.14;
    if (total_curve > 0.001 || crt_bezel > 0.001) {
        let centered = uv * 2.0 - vec2<f32>(1.0);
        // Gentle edge pull-in keeps HUD corners readable inside the curved glass tube.
        let zoom_comp = 1.0 - fisheye_curve * 0.045;
        let c_scaled = centered * zoom_comp;
        let r2 = dot(c_scaled, c_scaled);
        let r4 = r2 * r2;
        let curved = c_scaled * (1.0 + total_curve * r2 + fisheye_curve * 0.08 * r4);
        uv = curved * 0.5 + vec2<f32>(0.5);

        if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
            crt_outside = true;
        }

        if (crt_bezel > 0.001) {
            // Superellipse rounded CRT TV bezel mask + subtle inner bevel highlight
            let ax = abs(curved.x);
            let ay = abs(curved.y);
            let ax2 = ax * ax;
            let ay2 = ay * ay;
            let ax4 = ax2 * ax2;
            let ay4 = ay2 * ay2;
            let super_d = ax4 * ax4 + ay4 * ay4;
            let edge = mix(1.06, 0.96, crt_bezel);
            let mask_val = 1.0 - smoothstep(edge - 0.045, edge + 0.015, super_d);
            bezel_mask = mix(1.0, mask_val, crt_bezel);
            let rim = smoothstep(edge - 0.10, edge - 0.02, super_d) * mask_val;
            crt_rim_highlight = rim * crt_bezel;
            if (bezel_mask < 0.01) {
                crt_outside = true;
            }
        }
    }

    if (vhs > 0.001) {
        // Subtle horizontal tape jitter + slow scrolling tracking band
        let wave = sin(uv.y * 160.0 + time * 11.0) * 0.0012 * vhs;
        let band_pos = fract(time * 0.14);
        let band_dist = abs(uv.y - band_pos);
        let track_band = smoothstep(0.05, 0.0, band_dist);
        let track_noise = (hash12(vec2<f32>(floor(uv.y * 180.0), floor(time * 24.0))) - 0.5) * 0.025 * vhs * track_band;
        uv.x = uv.x + wave + track_noise;
    }

    // 2. Retro Pixelate UV quantization
    if (pixel_size > 1.01) {
        let grid = max(res / pixel_size, vec2<f32>(1.0, 1.0));
        uv = (floor(uv * grid) + vec2<f32>(0.5, 0.5)) / grid;
    }

    // 3. Targeted or Full-Screen Censor Mosaic UV quantization
    if (censor_mosaic > 0.001
        && uv.x >= censor_min.x
        && uv.x <= censor_max.x
        && uv.y >= censor_min.y
        && uv.y <= censor_max.y
    ) {
        let block_px = mix(4.0, 48.0, censor_mosaic);
        let mosaic_grid = max(res / block_px, vec2<f32>(1.0, 1.0));
        let snapped = (floor(uv * mosaic_grid) + vec2<f32>(0.5, 0.5)) / mosaic_grid;
        uv = clamp(snapped, censor_min, censor_max);
    }

    // 4. Glitch animated horizontal slice offset + RGB channel split
    var glitch_split_x = 0.0;
    if (glitch > 0.001) {
        let t_step = floor(time * 14.0);
        let band = floor(uv.y * 26.0);
        let h_band = hash12(vec2<f32>(band, t_step));
        if (h_band > 1.0 - glitch * 0.42) {
            let dir_hash = hash12(vec2<f32>(band + 19.7, t_step * 1.3)) * 2.0 - 1.0;
            uv.x = fract(uv.x + dir_hash * glitch * 0.075);
        }
        // Fine scan tear micro-slices
        let fine_band = floor(uv.y * 110.0);
        let h_fine = hash12(vec2<f32>(fine_band, floor(time * 30.0)));
        if (h_fine > 1.0 - glitch * 0.16) {
            uv.x = fract(uv.x + (h_fine - 0.5) * glitch * 0.03);
        }
        glitch_split_x = glitch * 0.016 * (0.5 + 0.5 * sin(time * 19.0 + band));
    }

    // 5. Chromatic Aberration radial offset (+ curved CRT corner misconvergence & VHS chroma bleed)
    let from_center = uv - vec2<f32>(0.5, 0.5);
    let radial_ca_strength = chromatic_ab + fisheye_curve * 0.14;
    let ca_radial = from_center * (radial_ca_strength * 0.018);
    let vhs_chroma = vec2<f32>(vhs * 0.0035, 0.0);
    let total_ca = ca_radial + vhs_chroma;

    // 6. DoF / Radial Focus 9-tap Poisson disc bokeh blur
    var rgb: vec3<f32>;
    if (crt_outside) {
        rgb = vec3<f32>(0.015, 0.015, 0.02);
    } else if (dof_strength > 0.001) {
        let delta = (uv - focus_center) * vec2<f32>(aspect, 1.0);
        let radial = length(delta);
        let focus_scale = clamp(6.0 / focus_dist, 0.35, 1.45);
        let coc = smoothstep(0.16, 0.88, radial) * dof_strength * focus_scale;
        let radius = coc * (10.0 / res.y);

        if (radius > 0.00025) {
            var offsets = array<vec2<f32>, 8>(
                vec2<f32>( 0.9659,  0.2588),
                vec2<f32>(-0.2588,  0.9659),
                vec2<f32>(-0.9659, -0.2588),
                vec2<f32>( 0.2588, -0.9659),
                vec2<f32>( 0.4500, -0.4500),
                vec2<f32>(-0.4500,  0.4500),
                vec2<f32>( 0.5000,  0.5000),
                vec2<f32>(-0.5000, -0.5000),
            );
            let center_sample = sample_chromatic(uv, total_ca, glitch_split_x);
            var accum = center_sample * (1.0 + 0.35 * luma709(center_sample));
            var weight_sum = 1.0 + 0.35 * luma709(center_sample);

            for (var i = 0u; i < 8u; i = i + 1u) {
                let tap_uv = uv + offsets[i] * radius * aspect_inv;
                let tap = sample_chromatic(tap_uv, total_ca * 0.65, glitch_split_x * 0.5);
                let w = 1.0 + 0.35 * luma709(tap);
                accum = accum + tap * w;
                weight_sum = weight_sum + w;
            }
            rgb = accum / weight_sum;
        } else {
            rgb = sample_chromatic(uv, total_ca, glitch_split_x);
        }
    } else {
        rgb = sample_chromatic(uv, total_ca, glitch_split_x);
    }

    // 7. Full-Screen 9-tap Gaussian/Poisson Blur (Difuminado)
    if (blur_strength > 0.001 && !crt_outside) {
        let blur_radius = blur_strength * (14.0 / res.y);
        var blur_dirs = array<vec2<f32>, 8>(
            vec2<f32>( 1.0,  0.0),
            vec2<f32>(-1.0,  0.0),
            vec2<f32>( 0.0,  1.0),
            vec2<f32>( 0.0, -1.0),
            vec2<f32>( 0.55,  0.55),
            vec2<f32>(-0.55,  0.55),
            vec2<f32>( 0.55, -0.55),
            vec2<f32>(-0.55, -0.55),
        );
        var blur_weights = array<f32, 8>(
            0.08, 0.08, 0.08, 0.08,
            0.11, 0.11, 0.11, 0.11,
        );
        var blur_accum = rgb * 0.24;
        for (var bi = 0u; bi < 8u; bi = bi + 1u) {
            let b_uv = uv + blur_dirs[bi] * blur_radius * aspect_inv;
            let b_tap = sample_chromatic(b_uv, total_ca * 0.5, glitch_split_x * 0.5);
            blur_accum = blur_accum + b_tap * blur_weights[bi];
        }
        rgb = blur_accum;
    }

    // 8. 5-tap Cinematic Radial Zoom Blur toward screen center
    if (radial_blur > 0.001 && !crt_outside) {
        let to_center = (vec2<f32>(0.5, 0.5) - uv) * (radial_blur * 0.14);
        var r_accum = rgb * 0.34;
        r_accum = r_accum + sample_clamped(uv + to_center * 0.25) * 0.24;
        r_accum = r_accum + sample_clamped(uv + to_center * 0.50) * 0.18;
        r_accum = r_accum + sample_clamped(uv + to_center * 0.75) * 0.14;
        r_accum = r_accum + sample_clamped(uv + to_center * 1.00) * 0.10;
        rgb = r_accum;
    }

    // 9. Soft Highlight Bloom Glow
    if (bloom_glow > 0.001 && !crt_outside) {
        let bloom_r = mix(5.0, 16.0, bloom_glow) / res.y;
        var bloom_dirs = array<vec2<f32>, 8>(
            vec2<f32>( 1.0,  0.0),
            vec2<f32>(-1.0,  0.0),
            vec2<f32>( 0.0,  1.0),
            vec2<f32>( 0.0, -1.0),
            vec2<f32>( 0.7071,  0.7071),
            vec2<f32>(-0.7071,  0.7071),
            vec2<f32>( 0.7071, -0.7071),
            vec2<f32>(-0.7071, -0.7071),
        );
        var bright_sum = vec3<f32>(0.0);
        for (var li = 0u; li < 8u; li = li + 1u) {
            let s_inner = sample_clamped(uv + bloom_dirs[li] * (bloom_r * 0.55) * aspect_inv);
            let k_inner = smoothstep(0.55, 1.05, luma709(s_inner));
            let s_outer = sample_clamped(uv + bloom_dirs[li] * bloom_r * aspect_inv);
            let k_outer = smoothstep(0.55, 1.05, luma709(s_outer));
            bright_sum = bright_sum + s_inner * k_inner * 0.65 + s_outer * k_outer * 0.35;
        }
        let bloom_avg = bright_sum * 0.125;
        rgb = rgb + bloom_avg * vec3<f32>(1.04, 1.00, 0.96) * (bloom_glow * 1.15);
    }

    // 10. Exposure, Temperature/Tint, Contrast & Saturation Color Grading
    rgb = rgb * exp2(exposure);

    // Warm/cool temperature & green/magenta tint balance
    rgb = vec3<f32>(
        rgb.r * (1.0 + temperature * 0.22 + tint * 0.08),
        rgb.g * (1.0 - tint * 0.14),
        rgb.b * (1.0 - temperature * 0.22 + tint * 0.08),
    );

    // Pivot contrast around mid-grey 0.5
    rgb = (rgb - vec3<f32>(0.5)) * contrast + vec3<f32>(0.5);

    // Saturation using Rec.709 luminance
    let base_lum = luma709(rgb);
    rgb = mix(vec3<f32>(base_lum), rgb, saturation);
    rgb = max(rgb, vec3<f32>(0.0));

    // 11. Dedicated Smooth Grayscale / Monochrome Mix
    if (grayscale_mix > 0.001) {
        let mono_lum = luma709(rgb);
        rgb = mix(rgb, vec3<f32>(mono_lum), grayscale_mix);
    }

    // 12. Negative / Horror Color Inversion Mix
    if (invert_mix > 0.001) {
        let inverted = vec3<f32>(1.0) - clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        rgb = mix(rgb, inverted, invert_mix);
    }

    // 13. Retro Posterization (PS1-style color quantization)
    if (color_steps >= 2.0) {
        let steps = max(floor(color_steps), 2.0);
        rgb = floor(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * steps + vec3<f32>(0.5)) / steps;
    }

    // 14. Dedicated Retro CRT Scanlines, RGB Aperture-Grille Phosphor Mask, Flicker & GameBoy LCD
    if (!crt_outside) {
        if (lcd_green_mix > 0.001) {
            let lum = clamp(luma709(rgb), 0.0, 1.0);
            let q = floor(lum * 3.999);
            var gb = vec3<f32>(0.059, 0.220, 0.059);
            if (q >= 3.0) {
                gb = vec3<f32>(0.608, 0.737, 0.059);
            } else if (q >= 2.0) {
                gb = vec3<f32>(0.545, 0.675, 0.059);
            } else if (q >= 1.0) {
                gb = vec3<f32>(0.188, 0.384, 0.188);
            }
            // Subtle dot-matrix pixel grid for handheld LCD authenticity
            let dot_grid = 0.92 + 0.08 * sin(uv.x * res.x * 0.85) * sin(uv.y * res.y * 0.85);
            rgb = mix(rgb, gb * dot_grid, lcd_green_mix);
        }

        if (crt_scanlines > 0.001) {
            // 270 virtual CRT phosphor lines along curved UV.y so scanlines stay razor-crisp on 1080p/4K
            let scan_wave = 0.5 + 0.5 * sin(uv.y * 270.0 * 6.2831853);
            let scan_mul = 1.0 - crt_scanlines * 0.34 * (1.0 - scan_wave);
            rgb = rgb * scan_mul * (1.0 + crt_scanlines * 0.10);
        }

        if (crt_phosphor > 0.001) {
            // Aperture-grille RGB subpixel triad stripes with brightness compensation
            let triad = i32(floor(in.clip_pos.x)) % 3;
            var mask_rgb = vec3<f32>(0.84, 0.84, 0.84);
            if (triad == 0) {
                mask_rgb = vec3<f32>(1.24, 0.84, 0.84);
            } else if (triad == 1) {
                mask_rgb = vec3<f32>(0.84, 1.24, 0.84);
            } else {
                mask_rgb = vec3<f32>(0.84, 0.84, 1.24);
            }
            rgb = rgb * mix(vec3<f32>(1.0), mask_rgb, crt_phosphor);
        }

        if (crt_flicker > 0.001) {
            // Gentle 60Hz phosphor pulse + slow rolling CRT sync bar
            let hum = 1.0 + sin(time * 58.0) * 0.014 * crt_flicker;
            let roll_bar = 0.5 + 0.5 * sin(uv.y * 7.5 - time * 4.2);
            let roll_boost = 1.0 + (roll_bar - 0.5) * 0.045 * crt_flicker;
            rgb = rgb * hum * roll_boost;
        }

        if (vhs > 0.001) {
            let scan = 0.5 + 0.5 * sin(in.clip_pos.y * 3.14159265);
            rgb = rgb * (1.0 - vhs * 0.22 * (1.0 - scan));
            let snow = (hash12(in.clip_pos.xy + vec2<f32>(fract(time * 29.0) * 512.0, fract(time * 17.0) * 512.0)) - 0.5);
            rgb = rgb + vec3<f32>(snow * vhs * 0.08);
        }
    }

    // 15. High-Frequency TV / Horror Static Noise
    if (static_noise > 0.001) {
        let st_seed = floor(in.clip_pos.xy)
            + vec2<f32>(fract(time * 67.0) * 1021.0, fract(time * 43.0) * 887.0);
        let n_val = hash12(st_seed);
        let static_rgb = vec3<f32>(n_val);
        rgb = mix(rgb, static_rgb, static_noise * 0.80);
    }

    // 16. Animated Film Grain
    if (film_grain > 0.001) {
        let grain_seed = in.clip_pos.xy + vec2<f32>(fract(time * 37.0) * 997.0, fract(time * 53.0) * 613.0);
        let grain = hash12(grain_seed) - 0.5;
        rgb = rgb + vec3<f32>(grain * film_grain * 0.16);
    }

    // 17. Live Hot-Reloadable Custom WGSL Hook
    // Exposes mutable `col: vec3<f32>`, `uv: vec2<f32>`, `time: f32`, `custom_strength: f32`.
    var col = rgb;
    {
        // __STUDIO_CUSTOM_FX__
    }
    rgb = col;

    // 17b. First-Person Tactical LED Flashlight Optical Cone (sub-tick crisp circular beam
    // working seamlessly on top of BOTH Iris shader packs and vanilla Horizon terrain!)
    if (flashlight_beam > 0.001 && !crt_outside) {
        let f_delta = (uv - vec2<f32>(0.50, 0.49)) * vec2<f32>(aspect, 1.0);
        let f_dist = length(f_delta);
        let f_core = smoothstep(0.42, 0.05, f_dist);
        let f_flood = smoothstep(0.76, 0.16, f_dist);
        let f_cone = (f_core * 0.72 + f_flood * 0.34) * flashlight_beam;
        let lifted = rgb * (1.0 + f_cone * 1.25)
            + vec3<f32>(0.048, 0.045, 0.038) * f_core * flashlight_beam;
        rgb = mix(rgb, lifted, clamp(f_core * 0.86 + f_flood * 0.42, 0.0, 1.0));
    }

    // 18. Vignette & Rounded CRT TV Glass Bezel + Glass Reflection
    if (vignette > 0.001 && !crt_outside) {
        let v_pos = (uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(1.15, 1.0);
        let v_mask = smoothstep(0.32, 1.12, length(v_pos));
        rgb = rgb * (1.0 - v_mask * vignette * 0.85);
    }
    if (crt_bezel > 0.001) {
        // Faint curved glass reflection along upper-left corner of the CRT tube
        let glare_d = length((uv - vec2<f32>(0.24, 0.18)) * vec2<f32>(1.0, 1.6));
        let glass_glare = (1.0 - smoothstep(0.0, 0.55, glare_d)) * 0.045 * crt_bezel * bezel_mask;
        let rim_shadow = 1.0 - crt_rim_highlight * 0.42;
        let tube_col = rgb * rim_shadow + vec3<f32>(glass_glare * 0.92, glass_glare * 0.97, glass_glare * 1.05);
        let bezel_col = vec3<f32>(0.016, 0.018, 0.024);
        rgb = mix(bezel_col, tube_col, bezel_mask);
    }

    // 19. Cinematic Letterbox / Pillarbox Bars
    if (letterbox_aspect > 0.01) {
        let screen_aspect = res.x / res.y;
        if (letterbox_aspect > screen_aspect) {
            let bar = 0.5 * (1.0 - screen_aspect / letterbox_aspect);
            if (in.uv.y < bar || in.uv.y > 1.0 - bar) {
                rgb = vec3<f32>(0.0);
            }
        } else if (letterbox_aspect < screen_aspect) {
            let bar = 0.5 * (1.0 - letterbox_aspect / screen_aspect);
            if (in.uv.x < bar || in.uv.x > 1.0 - bar) {
                rgb = vec3<f32>(0.0);
            }
        }
    }

    // 20. Fade-to-Black & White Flash transitions
    rgb = mix(rgb, vec3<f32>(0.0), fade_black);
    rgb = mix(rgb, vec3<f32>(1.0), flash_white);

    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

/// Per-frame GPU parameters consumed by [`PostFxPass::run`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PostFxGpuParams {
    pub enabled: bool,
    pub time_seconds: f32,
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub tint: f32,
    pub vignette: f32,
    pub chromatic_aberration: f32,
    pub film_grain: f32,
    pub glitch_intensity: f32,
    pub vhs_intensity: f32,
    pub retro_pixel_size: f32,
    pub retro_color_steps: f32,
    pub letterbox_aspect: f32,
    pub fade_black: f32,
    pub flash_white: f32,
    pub dof_strength: f32,
    pub focus_distance: f32,
    pub focus_center: [f32; 2],
    pub aperture_fstop: f32,
    pub blur_strength: f32,
    pub censor_mosaic: f32,
    pub censor_rect: [f32; 4],
    pub static_noise: f32,
    pub grayscale_mix: f32,
    pub bloom_glow: f32,
    pub radial_blur: f32,
    pub invert_mix: f32,
    pub fisheye_curvature: f32,
    pub crt_scanlines: f32,
    pub crt_phosphor_mask: f32,
    pub crt_bezel: f32,
    pub crt_flicker: f32,
    pub lcd_green_mix: f32,
    pub flashlight_beam: f32,
    pub custom_strength: f32,
}

impl Default for PostFxGpuParams {
    fn default() -> Self {
        Self {
            enabled: true,
            time_seconds: 0.0,
            exposure: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            temperature: 0.0,
            tint: 0.0,
            vignette: 0.0,
            chromatic_aberration: 0.0,
            film_grain: 0.0,
            glitch_intensity: 0.0,
            vhs_intensity: 0.0,
            retro_pixel_size: 1.0,
            retro_color_steps: 0.0,
            letterbox_aspect: 0.0,
            fade_black: 0.0,
            flash_white: 0.0,
            dof_strength: 0.0,
            focus_distance: 8.0,
            focus_center: [0.5, 0.5],
            aperture_fstop: 2.8,
            blur_strength: 0.0,
            censor_mosaic: 0.0,
            censor_rect: [0.0, 0.0, 1.0, 1.0],
            static_noise: 0.0,
            grayscale_mix: 0.0,
            bloom_glow: 0.0,
            radial_blur: 0.0,
            invert_mix: 0.0,
            fisheye_curvature: 0.0,
            crt_scanlines: 0.0,
            crt_phosphor_mask: 0.0,
            crt_bezel: 0.0,
            crt_flicker: 0.0,
            lcd_green_mix: 0.0,
            flashlight_beam: 0.0,
            custom_strength: 0.0,
        }
    }
}

impl PostFxGpuParams {
    /// Builds [`PostFxGpuParams`] directly from a [`PostFxStack`] and [`CameraLensConfig`].
    pub fn from_stack(
        stack: &PostFxStack,
        lens: &CameraLensConfig,
        time_seconds: f32,
        focus_center: [f32; 2],
    ) -> Self {
        let letterbox_aspect = if stack.letterbox_aspect > 0.01 {
            stack.letterbox_aspect
        } else {
            lens.preset.letterbox_aspect()
        };
        Self {
            enabled: stack.enabled,
            time_seconds,
            exposure: stack.exposure,
            contrast: stack.contrast,
            saturation: stack.saturation,
            temperature: stack.temperature,
            tint: stack.tint,
            vignette: stack.vignette,
            chromatic_aberration: stack.chromatic_aberration,
            film_grain: stack.film_grain,
            glitch_intensity: stack.glitch_intensity,
            vhs_intensity: stack.vhs_intensity,
            retro_pixel_size: stack.retro_pixel_size,
            retro_color_steps: stack.retro_color_steps,
            letterbox_aspect,
            fade_black: stack.fade_black,
            flash_white: stack.flash_white,
            dof_strength: lens.effective_dof_strength(),
            focus_distance: lens.focus_distance,
            focus_center,
            aperture_fstop: lens.aperture_fstop,
            blur_strength: stack.blur_strength,
            censor_mosaic: stack.censor_mosaic,
            censor_rect: stack.censor_rect,
            static_noise: stack.static_noise,
            grayscale_mix: stack.grayscale_mix,
            bloom_glow: stack.bloom_glow,
            radial_blur: stack.radial_blur,
            invert_mix: stack.invert_mix,
            fisheye_curvature: stack.fisheye_curvature,
            crt_scanlines: stack.crt_scanlines,
            crt_phosphor_mask: stack.crt_phosphor_mask,
            crt_bezel: stack.crt_bezel,
            crt_flicker: stack.crt_flicker,
            lcd_green_mix: stack.lcd_green_mix,
            flashlight_beam: 0.0,
            custom_strength: if stack.custom_wgsl_enabled {
                stack.custom_strength
            } else {
                0.0
            },
        }
    }

    /// Builds [`PostFxGpuParams`] from the active [`CinematicsState`].
    pub fn from_cinematics(
        cinematics: &CinematicsState,
        time_seconds: f32,
        focus_center: [f32; 2],
    ) -> Self {
        Self::from_stack(
            &cinematics.postfx,
            &cinematics.lens,
            time_seconds,
            focus_center,
        )
    }
}

/// 16-byte-aligned uniform block (`11 x vec4<f32>` = 44 floats = 176 bytes) matching `PostFxUniforms` in WGSL.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct PostFxUniforms {
    resolution_time: [f32; 4],
    grade: [f32; 4],
    optics: [f32; 4],
    stylized: [f32; 4],
    framing: [f32; 4],
    dof_focus: [f32; 4],
    camera_fx_a: [f32; 4],
    censor_rect: [f32; 4],
    camera_fx_b: [f32; 4],
    crt_optics: [f32; 4],
    crt_fx: [f32; 4],
}

impl PostFxUniforms {
    fn from_params(size: [u32; 2], p: &PostFxGpuParams) -> Self {
        Self {
            resolution_time: [
                size[0].max(1) as f32,
                size[1].max(1) as f32,
                p.time_seconds,
                if p.enabled { 1.0 } else { 0.0 },
            ],
            grade: [p.exposure, p.contrast, p.saturation, p.temperature],
            optics: [p.tint, p.vignette, p.chromatic_aberration, p.film_grain],
            stylized: [
                p.glitch_intensity,
                p.vhs_intensity,
                p.retro_pixel_size,
                p.retro_color_steps,
            ],
            framing: [
                p.letterbox_aspect,
                p.fade_black,
                p.flash_white,
                p.dof_strength,
            ],
            dof_focus: [
                p.focus_distance,
                p.focus_center[0],
                p.focus_center[1],
                p.aperture_fstop,
            ],
            camera_fx_a: [
                p.blur_strength,
                p.censor_mosaic,
                p.static_noise,
                p.grayscale_mix,
            ],
            censor_rect: p.censor_rect,
            camera_fx_b: [p.bloom_glow, p.radial_blur, p.invert_mix, p.custom_strength],
            crt_optics: [
                p.fisheye_curvature,
                p.crt_scanlines,
                p.crt_phosphor_mask,
                p.crt_bezel,
            ],
            crt_fx: [p.crt_flicker, p.lcd_green_mix, p.flashlight_beam, 0.0],
        }
    }

    /// Safe zero-dependency native-endian byte serialization without `unsafe`.
    fn to_bytes(self) -> [u8; UNIFORM_BYTES] {
        let vecs = [
            self.resolution_time,
            self.grade,
            self.optics,
            self.stylized,
            self.framing,
            self.dof_focus,
            self.camera_fx_a,
            self.censor_rect,
            self.camera_fx_b,
            self.crt_optics,
            self.crt_fx,
        ];
        let mut out = [0u8; UNIFORM_BYTES];
        let mut offset = 0usize;
        for v in vecs {
            for f in v {
                out[offset..offset + 4].copy_from_slice(&f.to_ne_bytes());
                offset += 4;
            }
        }
        out
    }
}

/// Pops a `wgpu 30` [`wgpu::ErrorScopeGuard`] synchronously without `unsafe` or external async executors.
fn pop_error_scope_sync(
    device: &wgpu::Device,
    scope: wgpu::ErrorScopeGuard,
) -> Option<wgpu::Error> {
    let mut fut = pin!(scope.pop());
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    for _ in 0..16 {
        if let Poll::Ready(err) = fut.as_mut().poll(&mut cx) {
            return err;
        }
        let _ = device.poll(wgpu::PollType::Poll);
    }
    None
}

fn create_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("studio_postfx_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

fn create_render_pipeline_raw(
    device: &wgpu::Device,
    bind_group_layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    wgsl_source: &str,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("studio_postfx_shader"),
        source: wgpu::ShaderSource::Wgsl(wgsl_source.into()),
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("studio_postfx_pipeline_layout"),
        bind_group_layouts: &[Some(bind_group_layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_postfx_pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// Compiles a PostFX shader & render pipeline inside nested `wgpu` Validation + Internal error
/// scopes so malformed user WGSL never panics or crashes the GPU device.
fn create_render_pipeline_validated(
    device: &wgpu::Device,
    bind_group_layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    wgsl_source: &str,
) -> Result<wgpu::RenderPipeline, String> {
    let internal_scope = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let validation_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);

    let pipeline = create_render_pipeline_raw(device, bind_group_layout, format, wgsl_source);

    // Pop scopes strictly in LIFO order.
    let validation_err = pop_error_scope_sync(device, validation_scope);
    let internal_err = pop_error_scope_sync(device, internal_scope);

    if let Some(err) = validation_err {
        return Err(err.to_string());
    }
    if let Some(err) = internal_err {
        return Err(err.to_string());
    }
    Ok(pipeline)
}

/// Real-time `wgpu 30` full-screen post-processing render pass for a single viewport.
pub struct PostFxPass {
    format: wgpu::TextureFormat,
    size: [u32; 2],
    output_texture: wgpu::Texture,
    output_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    uniform_buffer: wgpu::Buffer,
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

impl PostFxPass {
    /// Creates a new full-screen post-processing pipeline and offscreen output texture.
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let (output_texture, output_view) = create_output_texture(device, format, width, height);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("studio_postfx_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_postfx_uniforms"),
            size: UNIFORM_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group_layout = create_bind_group_layout(device);
        let pipeline = create_render_pipeline_raw(device, &bind_group_layout, format, POSTFX_WGSL);

        Self {
            format,
            size: [width, height],
            output_texture,
            output_view,
            sampler,
            uniform_buffer,
            bind_group_layout,
            pipeline,
        }
    }

    /// Hot-reloads this pass's GPU pipeline with a user WGSL snippet substituted into
    /// [`CUSTOM_FX_HOOK_MARKER`]. On compilation error, the previous working pipeline stays active.
    pub fn apply_custom_wgsl_snippet(
        &mut self,
        device: &wgpu::Device,
        snippet: &str,
    ) -> Result<(), String> {
        let source = build_postfx_wgsl_source(snippet);
        let new_pipeline = create_render_pipeline_validated(
            device,
            &self.bind_group_layout,
            self.format,
            &source,
        )?;
        self.pipeline = new_pipeline;
        Ok(())
    }

    /// Resets this pass back to the built-in [`POSTFX_WGSL`] pipeline without custom WGSL.
    pub fn reset_custom_wgsl(&mut self, device: &wgpu::Device) -> Result<(), String> {
        self.apply_custom_wgsl_snippet(device, "")
    }

    /// Ensures the internal output texture matches `(width, height)`, recreating it only when
    /// dimensions actually change. Returns `true` if the texture was recreated so callers can
    /// refresh any registered `egui::TextureId`.
    pub fn ensure_size(&mut self, device: &wgpu::Device, width: u32, height: u32) -> bool {
        let width = width.max(1);
        let height = height.max(1);
        if self.size == [width, height] {
            return false;
        }
        let (output_texture, output_view) =
            create_output_texture(device, self.format, width, height);
        self.output_texture = output_texture;
        self.output_view = output_view;
        self.size = [width, height];
        true
    }

    /// Resizes the internal post-processed output texture if dimensions changed.
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let _ = self.ensure_size(device, width, height);
    }

    /// Current output texture dimensions `[width, height]`.
    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    /// Output texture format.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Post-processed GPU output texture (`RENDER_ATTACHMENT | TEXTURE_BINDING | COPY_SRC`).
    pub fn output_texture(&self) -> &wgpu::Texture {
        &self.output_texture
    }

    /// View into [`Self::output_texture`] ready for `egui_wgpu::Renderer::register_native_texture`.
    pub fn output_view(&self) -> &wgpu::TextureView {
        &self.output_view
    }

    /// Executes the full-screen WGSL post-processing pass from `src_view` into [`Self::output_view`].
    pub fn run(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        src_view: &wgpu::TextureView,
        params: &PostFxGpuParams,
    ) {
        let uniforms = PostFxUniforms::from_params(self.size, params);
        queue.write_buffer(&self.uniform_buffer, 0, &uniforms.to_bytes());

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("studio_postfx_bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.uniform_buffer.as_entire_binding(),
                },
            ],
        });

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("studio_postfx_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.output_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Multi-viewport pool of independent [`PostFxPass`] instances keyed by viewport ID.
///
/// Allows simultaneous rendering of Main Viewport, Director Camera PiP, and arbitrary Auxiliary
/// Viewports without reallocating or thrashing offscreen render targets between passes.
#[derive(Default)]
pub struct PostFxPool {
    passes: BTreeMap<u64, PostFxPass>,
    active_custom_wgsl: Option<String>,
}

impl PostFxPool {
    /// Creates an empty multi-viewport PostFX pool.
    pub fn new() -> Self {
        Self {
            passes: BTreeMap::new(),
            active_custom_wgsl: None,
        }
    }

    /// Returns the currently active validated custom WGSL snippet, if any.
    pub fn active_custom_wgsl(&self) -> Option<&str> {
        self.active_custom_wgsl.as_deref()
    }

    /// Hot-reloads every pooled viewport's PostFX render pipeline with a user-authored WGSL
    /// snippet substituted into [`CUSTOM_FX_HOOK_MARKER`].
    ///
    /// Validation runs inside `wgpu` Validation + Internal error scopes. If compilation fails,
    /// all existing working viewport pipelines remain untouched and `Err(message)` is returned.
    pub fn apply_custom_wgsl_snippet(
        &mut self,
        device: &wgpu::Device,
        snippet: &str,
    ) -> Result<(), String> {
        let source = build_postfx_wgsl_source(snippet);

        if self.passes.is_empty() {
            // Validate shader syntax & pipeline layout even before the first viewport initializes.
            let temp_bgl = create_bind_group_layout(device);
            let _ = create_render_pipeline_validated(
                device,
                &temp_bgl,
                wgpu::TextureFormat::Rgba8UnormSrgb,
                &source,
            )?;
        } else {
            // Compile all target formats first so swaps are atomic across viewports.
            let mut compiled: Vec<(u64, wgpu::RenderPipeline)> =
                Vec::with_capacity(self.passes.len());
            for (&viewport_id, pass) in &self.passes {
                let new_pipeline = create_render_pipeline_validated(
                    device,
                    &pass.bind_group_layout,
                    pass.format,
                    &source,
                )?;
                compiled.push((viewport_id, new_pipeline));
            }
            for (viewport_id, new_pipeline) in compiled {
                if let Some(pass) = self.passes.get_mut(&viewport_id) {
                    pass.pipeline = new_pipeline;
                }
            }
        }

        if snippet.trim().is_empty() {
            self.active_custom_wgsl = None;
        } else {
            self.active_custom_wgsl = Some(snippet.to_string());
        }
        Ok(())
    }

    /// Resets all pooled viewports back to the default built-in [`POSTFX_WGSL`] shader.
    pub fn reset_custom_wgsl(&mut self, device: &wgpu::Device) -> Result<(), String> {
        self.apply_custom_wgsl_snippet(device, "")
    }

    /// Number of active viewport PostFX passes currently pooled.
    pub fn len(&self) -> usize {
        self.passes.len()
    }

    /// Returns `true` when no viewport passes are currently pooled.
    pub fn is_empty(&self) -> bool {
        self.passes.is_empty()
    }

    /// Returns a shared reference to the pooled pass for `viewport_id`, if present.
    pub fn get(&self, viewport_id: u64) -> Option<&PostFxPass> {
        self.passes.get(&viewport_id)
    }

    /// Returns a mutable reference to the pooled pass for `viewport_id`, if present.
    pub fn get_mut(&mut self, viewport_id: u64) -> Option<&mut PostFxPass> {
        self.passes.get_mut(&viewport_id)
    }

    /// Returns all currently pooled viewport IDs in ascending order.
    pub fn viewport_ids(&self) -> Vec<u64> {
        self.passes.keys().copied().collect()
    }

    /// Gets or creates the [`PostFxPass`] for `viewport_id`, ensuring its format and `(width, height)`
    /// match the requested target. Returns `(&mut PostFxPass, texture_recreated)`.
    pub fn get_or_create(
        &mut self,
        viewport_id: u64,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> (&mut PostFxPass, bool) {
        let width = width.max(1);
        let height = height.max(1);
        let needs_new = self
            .passes
            .get(&viewport_id)
            .is_none_or(|p| p.format() != format);
        if needs_new {
            let mut pass = PostFxPass::new(device, format, width, height);
            if let Some(ref snippet) = self.active_custom_wgsl {
                let _ = pass.apply_custom_wgsl_snippet(device, snippet);
            }
            self.passes.insert(viewport_id, pass);
            let pass = self
                .passes
                .get_mut(&viewport_id)
                .expect("just inserted PostFxPass");
            return (pass, true);
        }
        let pass = self
            .passes
            .get_mut(&viewport_id)
            .expect("verified PostFxPass exists");
        let resized = pass.ensure_size(device, width, height);
        (pass, resized)
    }

    /// Convenience helper that ensures the viewport target exists at `(width, height)` and
    /// immediately records its post-processing pass into `encoder`.
    /// Returns `(&PostFxPass, texture_recreated)`.
    #[allow(clippy::too_many_arguments)]
    pub fn run_for_viewport(
        &mut self,
        viewport_id: u64,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        src_view: &wgpu::TextureView,
        params: &PostFxGpuParams,
    ) -> (&PostFxPass, bool) {
        let (pass, recreated) = self.get_or_create(viewport_id, device, format, width, height);
        pass.run(device, queue, encoder, src_view, params);
        (pass, recreated)
    }

    /// Removes and drops the pooled pass for a closed viewport.
    pub fn remove(&mut self, viewport_id: u64) -> Option<PostFxPass> {
        self.passes.remove(&viewport_id)
    }

    /// Retains only viewports for which `predicate` returns `true`, freeing closed targets.
    pub fn retain_viewports<F>(&mut self, mut predicate: F)
    where
        F: FnMut(u64) -> bool,
    {
        self.passes.retain(|&id, _| predicate(id));
    }

    /// Clears all pooled viewport targets.
    pub fn clear(&mut self) {
        self.passes.clear();
    }
}

fn create_output_texture(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("studio_postfx_output"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}
