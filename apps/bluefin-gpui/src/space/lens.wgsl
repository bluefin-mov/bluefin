// The texture is a copy of a single control rectangle from the current
// frame, including the picture, before the browser draws the labels.
@group(0) @binding(0) var backdrop: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

@group(0) @binding(2) var reduced: texture_2d<f32>;
const BLOCK: f32 = 6.0;

struct Varying {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(2) @interpolate(flat, either) strength: f32,
    @location(1) @interpolate(flat, either) scale: f32,
}

@vertex fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) density: u32) -> Varying {
    let uv = vec2f(f32(i & 1u), f32(i >> 1u));
    return Varying(vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), 0., 1.), uv, 1. - f32(density >> 16u)/255., f32(density & 65535u)/256.);
}

fn read_at(pixel: vec2f, size: vec2f) -> vec3f {
    return textureSampleLevel(backdrop, linear_sampler, clamp(pixel,vec2f(0.5),size-0.5)/size, 0.).rgb;
}

// Integrate the same tent filter as the navigation material before
// bending the image. Only visible control rectangles are copied.
@fragment fn diffuse(v: Varying) -> @location(0) vec4f {
    let extent = vec2f(textureDimensions(backdrop));
    let center = v.position.xy * BLOCK;
    var sum = vec3f(0.);
    for (var y = -2; y <= 3; y += 1) {
        for (var x = -2; x <= 3; x += 1) {
            // Bilinear pairs cover 12×12 pixels with a symmetric 1:2:3:3:2:1 tent.
            let weight = f32((3-min(abs(x),abs(x-1)))*(3-min(abs(y),abs(y-1))));
            sum += weight * read_at(center + 2.0*vec2<f32>(f32(x),f32(y)) - 1.0, extent);
        }
    }
    return vec4<f32>(sum * (1.0/144.0), 1.0);
}

fn soft(p: vec2f) -> vec3f {
    return textureSampleLevel(reduced, linear_sampler, p/vec2f(textureDimensions(reduced)), 0.).rgb;
}

@fragment fn fs(v: Varying) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(backdrop));
    let half_size = size * 0.5;
    let center = (v.uv - 0.5) * size;
    let radius = min(28. * v.scale, min(half_size.x,half_size.y));
    let q = max(abs(center)-half_size+radius,vec2f(0.));
    let depth = radius - length(q);
    if depth < 0. { discard; }
    let normal = sign(center) * q / max(length(q),0.001);
    let bevel = min(7.5*v.scale,radius*0.45) * v.strength;
    let sine = 0.995 * smoothstep(0.12,1.,1. - depth/max(bevel,0.01));
    let t = sine / 1.48;
    let bend = bevel * 2.28 * (sine*sqrt(1.-t*t) - t*sqrt(1.-sine*sine));
    let shoulder = 1. - smoothstep(0.,max(bevel,0.01),depth);
    // The face stays registered to the scene. Refraction is normal to
    // the curved lip, with no sideways shear along a straight edge.
    let offset = normal * bend * 0.65 + center * (0.012 + 0.016*shoulder);
    let field = soft((v.uv*size - offset) / BLOCK);
    let dark_ink = false;
    let luminance = dot(field,vec3<f32>(0.2126,0.7152,0.0722));
    let contrast = select(luminance,1.0-luminance,dark_ink);
    // Preserve chroma at the shoulder. Compress highlights behind white
    // labels and deep shadows behind dark labels without a colored tint.
    // Roll off bright detail monotonically so letters passing under the
    // controls never become a second set of foreground labels.
    let veil = (1.0 - 1.0/(1.0 + 1.74*contrast)) * (1.0 - 0.48*shoulder);
    let body = mix(field,vec3<f32>(select(0.0,1.0,dark_ink)),veil);
    let key = dot(normal,vec2<f32>(-0.38,-0.925));
    let rim = 1.0-smoothstep(0.0,0.94*v.scale,depth);
    let sheen = 0.085*(1.0-smoothstep(0.07,0.52,luminance));
    let reflection = sheen + (0.055 + 0.32*key*key)*rim + 0.026*max(key,0.0)*shoulder;
    var pane = mix(body,vec3f(1.),reflection);
    if v.strength < 1. {
        // Fade continuously back to the full-resolution scene on dismissal.
        pane = mix(read_at(v.uv*size, size), pane, v.strength);
    }
    return vec4f(pane, 1.);
}
