// Reco v2 -- Fisheye undistortion + YUV-space color transfer
//
// Ported from v1 GLSL (frontend/src/features/viewer/shaders/fisheye.js).
// Applies KB4 fisheye distortion correction on two 3D-positioned planes.
//
// Color transfer uses YUV space (BT.709): RGB->YUV is 3 mul + 3 add,
// apply per-channel scale+offset (3 mul + 3 add), YUV->RGB (3 mul + 3 add).
// ~18 arithmetic ops total, zero transcendentals. Replaces the previous
// Reinhard LAB pipeline (~42 transcendental ops per pixel: pow, sqrt).

struct Uniforms {
    mvp: mat4x4<f32>,
    // Camera intrinsics (normalized: fx/width, fy/height, cx/width, cy/height)
    intrinsics: vec4<f32>,
    // KB4 distortion coefficients (k1, k2, k3, k4)
    dist: vec4<f32>,
    // YUV color transfer: scale.xyz (Y, U, V), pad
    color_scale: vec4<f32>,
    // YUV color transfer: offset.xyz (Y, U, V), blend_width
    color_offset_blend: vec4<f32>,
    // flags.x: is_right (0 or 1)
    // flags.y: input_format (0 = YUV420P: separate U,V textures; 1 = NV12: interleaved UV
    //          in t_u; 2 = BGRA/RGBA: t_y holds packed 4-channel RGB, skip YUV conversion)
    // flags.z: flip_180 (0 or 1) - flip UV coordinates for 180-degree rotation
    //          Used by the GPU zero-copy path where buffer reversal is not possible.
    // flags.w: is_full_range (0 = limited 16-235, 1 = full 0-255)
    flags: vec4<u32>,
    // lens_preview.x: correction_amount (0.0 = no correction, 1.0 = full KB4)
    // lens_preview.y: split_view (> 0.5 = left half uncorrected, right half corrected)
    lens_preview: vec4<f32>,
    // PANORAMA PATCH: model-view matrix and projection parameters.
    // cyl.x = mode: 0 = perspective matrix (upstream), 1 = cylindrical,
    //         2 = Panini family (cyl.y = strength d; d = 0 is flat).
    // Projection coordinates: cylindrical x = longitude, y = tan(latitude);
    // Panini x = S sin(lon), y = S tan(lat), S = (d + 1) / (d + cos(lon)).
    // win = visible window [x_left, x_right, y_bottom, y_top] in those
    // coordinates (off-centre / lens-shift framing).
    mv: mat4x4<f32>,
    cyl: vec4<f32>,
    win: vec4<f32>,
    // PANORAMA PATCH (fill): x = style (0 smart, 1 blur, 2 solid colour),
    // yzw = solid colour (sRGB 0..1).
    fillp: vec4<f32>,
};

// YUV420P plane textures (Y = full res R8Unorm, U/V = half res R8Unorm)
@group(0) @binding(0) var t_y: texture_2d<f32>;
@group(0) @binding(1) var t_u: texture_2d<f32>;
@group(0) @binding(2) var t_v: texture_2d<f32>;
@group(0) @binding(3) var s_video: sampler;
@group(1) @binding(0) var<uniform> u: Uniforms;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    if u.cyl.x > 0.5 {
        // PANORAMA PATCH: cylindrical / Panini projection into an
        // off-centre window (see Uniforms). The planes are tessellated, so
        // the non-linear mapping per vertex stays accurate.
        let v = u.mv * vec4<f32>(in.position, 1.0);
        if u.cyl.x > 1.5 {
            // Panini family in homogeneous form: x = X / W, y = Y / W with
            // X = v.x, Y = v.y, W = (d |v.xz| - v.z) / (d + 1). d = 0 is an
            // ordinary (lens-shifted) perspective camera; directions the
            // projection can't show get W <= 0 and are clipped exactly.
            let d = u.cyl.y;
            let w = (d * length(v.xz) - v.z) / (d + 1.0);
            let cx = 2.0 * (v.x - u.win.x * w) / (u.win.y - u.win.x) - w;
            let cy = 2.0 * (v.y - u.win.z * w) / (u.win.w - u.win.z) - w;
            out.clip_position = vec4<f32>(cx, cy, 0.5 * w, w);
        } else {
            let lon = atan2(v.x, -v.z);
            let t = v.y / max(length(v.xz), 1e-6);
            // PANORAMA PATCH: curved with straightening k = cyl.y:
            // x = tan(k lon) / k, y = tan(lat) / cos(k lon); k = 0 is the
            // plain cylinder (x = lon, y = tan(lat)).
            var px = lon;
            var py = t;
            let k = u.cyl.y;
            if k > 0.0001 {
                let a = clamp(k * lon, -1.45, 1.45);
                px = tan(a) / k;
                py = t / cos(a);
            }
            let cx = 2.0 * (px - u.win.x) / (u.win.y - u.win.x) - 1.0;
            let cy = 2.0 * (py - u.win.z) / (u.win.w - u.win.z) - 1.0;
            out.clip_position = vec4<f32>(cx, cy, 0.5, 1.0);
        }
    } else {
        out.clip_position = u.mvp * vec4<f32>(in.position, 1.0);
    }
    out.uv = in.uv;
    return out;
}

// ---- YUV-space color transfer ----
//
// BT.709 RGB<->YUV conversion uses only multiply-add operations (no pow/sqrt).
// The CPU computes per-channel scale+offset from source/target statistics once;
// the shader applies them every pixel with ~18 arithmetic ops total.

fn rgb_to_yuv(rgb: vec3<f32>) -> vec3<f32> {
    // BT.709 full-range RGB [0,1] -> YUV (Y [0,1], U/V [-0.5, 0.5])
    let y = 0.2126 * rgb.r + 0.7152 * rgb.g + 0.0722 * rgb.b;
    let u = -0.1146 * rgb.r - 0.3854 * rgb.g + 0.5 * rgb.b;
    let v = 0.5 * rgb.r - 0.4542 * rgb.g - 0.0458 * rgb.b;
    return vec3<f32>(y, u, v);
}

fn yuv_to_rgb(yuv: vec3<f32>) -> vec3<f32> {
    // BT.709 YUV -> full-range RGB [0,1]
    let r = yuv.x + 1.5748 * yuv.z;
    let g = yuv.x - 0.1873 * yuv.y - 0.4681 * yuv.z;
    let b = yuv.x + 1.8556 * yuv.y;
    return vec3<f32>(r, g, b);
}

fn apply_color_transfer(rgb: vec3<f32>, scale: vec3<f32>, offset: vec3<f32>) -> vec3<f32> {
    // Skip if identity transform (scale=1, offset=0)
    if all(scale == vec3<f32>(1.0)) && all(offset == vec3<f32>(0.0)) {
        return rgb;
    }
    var yuv = rgb_to_yuv(rgb);
    yuv = yuv * scale + offset;
    return clamp(yuv_to_rgb(yuv), vec3<f32>(0.0), vec3<f32>(1.0));
}

// ---- YUV → RGB conversion ----

/// Sample the input plane(s) and return an sRGB-domain RGB triple.
///
/// Supports three input layouts (selected by `u.flags.y`):
///   0 = YUV420P: separate R8 textures for Y, U, V (software decode).
///   1 = NV12: R8 Y texture + Rg8 UV texture with interleaved U,V (NVDEC).
///   2 = BGRA/RGBA: t_y is an `Rgba8Unorm` texture holding packed RGB
///       (source already sRGB-domain, skip YUV conversion).
///
/// H.264 uses limited range (Y: 16-235, Cb/Cr: 16-240). After the
/// BT.709 matrix we get sRGB-domain values which we write as-is to
/// the `Rgba8Unorm` render target.
fn sample_yuv(uv: vec2<f32>) -> vec4<f32> {
    // Apply 180-degree rotation for the GPU zero-copy path.
    // The CPU path reverses buffers in software; the GPU path flips UV coords instead.
    var sample_uv = uv;
    if u.flags.z == 1u {
        sample_uv = vec2<f32>(1.0 - uv.x, 1.0 - uv.y);
    }

    // BGRA / RGBA packed path: sample the full RGB triple in one fetch
    // and return without YUV conversion. The upload side is responsible
    // for delivering the triple in (R, G, B) order - swizzling BGRA is
    // handled at upload time so the shader only sees R-in-red.
    if u.flags.y == 2u {
        let rgba = textureSample(t_y, s_video, sample_uv);
        return vec4<f32>(rgba.rgb, 1.0);
    }

    let y_raw = textureSample(t_y, s_video, sample_uv).r;

    var u_raw: f32;
    var v_raw: f32;

    if u.flags.y == 1u {
        // NV12: t_u is Rg8Unorm (or Rg16Unorm for 10-bit) with interleaved (U, V)
        let uv_sample = textureSample(t_u, s_video, sample_uv);
        u_raw = uv_sample.r;
        v_raw = uv_sample.g;
    } else {
        // YUV420P: separate R8 textures
        u_raw = textureSample(t_u, s_video, sample_uv).r;
        v_raw = textureSample(t_v, s_video, sample_uv).r;
    }

    // BT.709 YCbCr -> R'G'B'. Range scaling depends on flags.w:
    //   0 = limited range (Y: 16-235, Cb/Cr: 16-240)
    //   1 = full range (Y: 0-255, Cb/Cr: 0-255)
    var y: f32;
    var cb: f32;
    var cr: f32;
    if u.flags.w == 1u {
        y = y_raw;
        cb = u_raw - 0.5;
        cr = v_raw - 0.5;
    } else {
        y = (y_raw - 16.0 / 255.0) * (255.0 / 219.0);
        cb = (u_raw - 128.0 / 255.0) * (255.0 / 224.0);
        cr = (v_raw - 128.0 / 255.0) * (255.0 / 224.0);
    }

    let r = y + 1.5748 * cr;
    let g = y - 0.1873 * cb - 0.4681 * cr;
    let b = y + 1.8556 * cb;

    let rgb = clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
    // BT.709 YCbCr->R'G'B' produces sRGB-domain values directly.
    // Render target is Rgba8Unorm, so we write sRGB values as-is.
    return vec4<f32>(rgb, 1.0);
}

// ---- PANORAMA PATCH: edge fill ----

/// Like `sample_yuv` but with an explicit LOD so it is legal inside
/// non-uniform control flow.
fn sample_yuv_lod(uv: vec2<f32>) -> vec3<f32> {
    var p = uv;
    if u.flags.z == 1u {
        p = vec2<f32>(1.0 - uv.x, 1.0 - uv.y);
    }
    if u.flags.y == 2u {
        return textureSampleLevel(t_y, s_video, p, 0.0).rgb;
    }
    let y_raw = textureSampleLevel(t_y, s_video, p, 0.0).r;
    var u_raw: f32;
    var v_raw: f32;
    if u.flags.y == 1u {
        let c = textureSampleLevel(t_u, s_video, p, 0.0);
        u_raw = c.r;
        v_raw = c.g;
    } else {
        u_raw = textureSampleLevel(t_u, s_video, p, 0.0).r;
        v_raw = textureSampleLevel(t_v, s_video, p, 0.0).r;
    }
    var y: f32;
    var cb: f32;
    var cr: f32;
    if u.flags.w == 1u {
        y = y_raw;
        cb = u_raw - 0.5;
        cr = v_raw - 0.5;
    } else {
        y = (y_raw - 16.0 / 255.0) * (255.0 / 219.0);
        cb = (u_raw - 128.0 / 255.0) * (255.0 / 224.0);
        cr = (v_raw - 128.0 / 255.0) * (255.0 / 224.0);
    }
    return clamp(vec3<f32>(y + 1.5748 * cr, y - 0.1873 * cb - 0.4681 * cr, y + 1.8556 * cb), vec3<f32>(0.0), vec3<f32>(1.0));
}

/// Blurred, slightly darkened extension of the nearest picture edge: reads
/// as a soft vignette rather than a hole. Blur radius grows with the
/// distance outside the picture.
/// PANORAMA PATCH (fill): cheap hash for dithering (no banding in gradients).
fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

/// Average colour of a horizontal band of the picture around x (wide
/// horizontal blur): stable from frame to frame.
fn band(x: f32, y: f32) -> vec3<f32> {
    var acc = vec3<f32>(0.0);
    for (var i = -6; i <= 6; i = i + 1) {
        let p = vec2<f32>(clamp(x + f32(i) * 0.02, 0.0, 1.0), y);
        acc = acc + sample_yuv_lod(p);
    }
    return acc / 13.0;
}

/// Smart fill: above the picture, continue the sky as a smooth gradient
/// (colour of the sky band next to the gap, extrapolated upwards, dithered);
/// everywhere else, and when the top of the picture is not sky, a strongly
/// blurred stretch of the nearest picture.
fn smart_fill(duv: vec2<f32>, frag: vec2<f32>) -> vec3<f32> {
    let blur = edge_fill(duv);
    // Nearest picture point and the (horizontally blurred) colour there.
    let c = clamp(duv, vec2<f32>(0.004), vec2<f32>(0.996));
    let near = band(c.x, c.y);
    let lum = dot(near, vec3<f32>(0.2126, 0.7152, 0.0722));
    let blue = near.b - 0.5 * (near.r + near.g);
    // Sky: bright, blue, and the gap lies above the upper part of the picture.
    let up = max(c.y - duv.y, 0.0);
    let skyness = smoothstep(0.02, 0.09, blue) * smoothstep(0.28, 0.42, lum) * (1.0 - smoothstep(0.30, 0.45, c.y));
    if skyness <= 0.001 {
        return blur;
    }
    // Continue the sky's own vertical gradient (measured just inside the
    // picture), damped with distance, dithered against banding.
    let inner = band(c.x, min(c.y + 0.12, 1.0));
    var sky = near + (near - inner) / 0.12 * (up * 0.6 / (1.0 + up));
    sky = clamp(sky, vec3<f32>(0.0), vec3<f32>(1.0)) + vec3<f32>((hash2(frag) - 0.5) / 255.0);
    return mix(blur, sky, skyness);
}

fn edge_fill(duv: vec2<f32>) -> vec3<f32> {
    let c = clamp(duv, vec2<f32>(0.004), vec2<f32>(0.996));
    let d = length(duv - c);
    // Pull the sample point inwards as well, so the fill is an average of
    // the nearby picture rather than a smear of the outermost pixel row.
    let inward = normalize(vec2<f32>(0.5) - c + vec2<f32>(1e-5)) * (0.03 + d * 0.3);
    let base = clamp(c + inward, vec2<f32>(0.0), vec2<f32>(1.0));
    let r = 0.05 + d * 0.6;
    var acc = vec3<f32>(0.0);
    var n = 0.0;
    for (var ring = 1; ring <= 3; ring = ring + 1) {
        let rr = r * f32(ring) / 3.0;
        for (var i = 0; i < 10; i = i + 1) {
            let ang = f32(i) * 0.6283185 + f32(ring) * 0.31;
            let p = clamp(base + rr * vec2<f32>(cos(ang), sin(ang)), vec2<f32>(0.0), vec2<f32>(1.0));
            acc = acc + sample_yuv_lod(p);
            n = n + 1.0;
        }
    }
    // Slightly darker and less saturated with distance so it reads as
    // background, without turning into a black hole.
    let col = acc / n;
    let l = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
    let k = min(d * 1.5, 1.0);
    return mix(col, vec3<f32>(l), 0.3 * k) * (1.0 - 0.25 * k);
}

// ---- Fragment shader ----

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Remap UV from [0,1] to [-0.5, 1.5] in the fragment shader.
    // This extends the coordinate space so the undistortion can
    // map points outside the plane back to valid texture coords.
    // (Done here instead of the vertex shader because some embedded
    // GPU drivers pass vertex attributes directly to the fragment
    // stage, ignoring vertex shader output for user-defined varyings.)
    let uv = in.uv * 2.0 - vec2<f32>(0.5);

    // Raw mode: negative correction bypasses all projection math
    // and samples the input texture directly at the fragment UV.
    if u.lens_preview.x < 0.0 {
        if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 {
            return vec4<f32>(0.0, 0.0, 0.0, 0.0);
        }
        let raw = sample_yuv(uv);
        return vec4<f32>(raw.rgb, 1.0);
    }

    let fx = u.intrinsics.x;
    let fy = u.intrinsics.y;
    let cx = u.intrinsics.z;
    let cy = u.intrinsics.w;

    // KB4 fisheye undistortion: map from plane UV to video texture coordinate
    let x = (uv.x - cx) / fx;
    let y = (uv.y - cy) / fy;
    let r = sqrt(x * x + y * y);
    let theta = atan(r);
    let theta2 = theta * theta;
    let theta_d_full = theta * (1.0
        + u.dist.x * theta2
        + u.dist.y * theta2 * theta2
        + u.dist.z * theta2 * theta2 * theta2
        + u.dist.w * theta2 * theta2 * theta2 * theta2);

    // Lens correction amount: 1.0 = full KB4, 0.0 = identity (pinhole).
    // Split view: left half uncorrected, right half fully corrected.
    var correction = u.lens_preview.x;
    if u.lens_preview.y > 0.5 {
        correction = select(0.0, 1.0, uv.x > 0.5);
    }
    let theta_d = mix(theta, theta_d_full, correction);

    var scale = 1.0;
    if r > 0.0 {
        scale = theta_d / r;
    }

    let distorted_uv = vec2<f32>(
        fx * x * scale + cx,
        fy * y * scale + cy,
    );

    // Bounds check — v2 uses separate textures (no stacking)
    // PANORAMA PATCH (fill): in the fill pass a point outside the camera's
    // own plane is empty too, even when the lens model folds it back inside
    // the image (strong distortion past the edge) - the picture pass never
    // draws there, so without this the seam's corners stayed black.
    let fill_pass = u.lens_preview.z > 0.5 && u.lens_preview.z < 1.5;
    // Also under the picture's feathered border (see below), so the feather
    // melts into fill, not into black.
    let d_edge = min(min(distorted_uv.x, 1.0 - distorted_uv.x), min(distorted_uv.y, 1.0 - distorted_uv.y));
    let off_plane = fill_pass && (in.uv.x < 0.0 || in.uv.x > 1.0 || in.uv.y < 0.0 || in.uv.y > 1.0 || d_edge < 0.03);
    if off_plane || distorted_uv.x < 0.0 || distorted_uv.x > 1.0 ||
       distorted_uv.y < 0.0 || distorted_uv.y > 1.0 {
        // PANORAMA PATCH: soft edge fill instead of empty canvas
        // (lens_preview.z > 0.5). The left plane fills everywhere (it is
        // drawn first, real picture from the right plane covers it); the
        // right plane only fills away from the seam so it never paints
        // over the left camera's real picture.
        if u.lens_preview.z > 0.5 && u.lens_preview.z < 1.5 {
            var a = 1.0;
            if u.flags.x == 1u {
                a = smoothstep(0.35, 0.6, uv.x);
            }
            var c: vec3<f32>;
            if u.fillp.x > 1.5 {
                return vec4<f32>(u.fillp.yzw, a);
            } else if u.fillp.x > 0.5 {
                c = edge_fill(distorted_uv);
            } else {
                c = smart_fill(distorted_uv, in.clip_position.xy);
            }
            let filled = apply_color_transfer(c, u.color_scale.xyz, u.color_offset_blend.xyz);
            return vec4<f32>(filled, a);
        }
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    // PANORAMA PATCH (fill): the fill pass draws nothing where the camera
    // saw something; the picture pass on top does.
    if u.lens_preview.z > 0.5 && u.lens_preview.z < 1.5 {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    let tex_color = sample_yuv(distorted_uv);
    var color = tex_color.rgb;

    // Apply YUV-space color transfer
    color = apply_color_transfer(color, u.color_scale.xyz, u.color_offset_blend.xyz);

    // Compute alpha for seam blending (right plane fades in at left edge)
    var alpha = 1.0;
    let blend_width = u.color_offset_blend.w;
    if u.flags.x == 1u && blend_width > 0.0 {
        // PANORAMA PATCH: lens_preview.w moves the seam into the right
        // plane (more of the left camera); 0 = upstream behaviour.
        let edge_dist = uv.x - u.lens_preview.w;
        alpha = smoothstep(0.0, blend_width, edge_dist);
    }

    // PANORAMA PATCH (fill): feather the picture's own border so it melts
    // into the fill underneath instead of ending in a hard line.
    if u.lens_preview.z > 1.5 {
        let edge = min(min(distorted_uv.x, 1.0 - distorted_uv.x), min(distorted_uv.y, 1.0 - distorted_uv.y));
        alpha = alpha * smoothstep(0.0, 0.03, edge);
    }

    // Split-view separator line (1px white at the midpoint)
    if u.lens_preview.y > 0.5 && abs(uv.x - 0.5) < 0.001 {
        return vec4<f32>(1.0, 1.0, 1.0, alpha);
    }

    return vec4<f32>(color, alpha);
}
