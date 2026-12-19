// The texture is a copy of a single control rectangle from the current
// frame, including the picture, before the browser draws the labels.
@group(0) @binding(0) var backdrop: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

@group(0) @binding(2) var reduced: texture_2d<f32>;
const BLOCK: f32 = 6.0;

struct Varying {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(2) @interpolate(flat) strength: f32,
    @location(1) @interpolate(flat) scale: f32,
}

@vertex fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) density: u32) -> Varying {
    let uv = vec2f(f32(i & 1u), f32(i >> 1u));
    return Varying(vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), 0., 1.), uv, 1. - f32(density >> 16u)/255., f32(density & 65535u)/256.);
}

fn read_at(pixel: vec2f, size: vec2f) -> vec3f {
    return textureSampleLevel(backdrop, linear_sampler, clamp(pixel,vec2f(0.5),size-0.5)/size, 0.).rgb;
}

// Integrate the same 6×6 footprint as the navigation material before
// bending the image. Only visible control rectangles are copied.
@fragment fn diffuse(v: Varying) -> @location(0) vec4f {
    let extent = vec2f(textureDimensions(backdrop));
    let center = v.position.xy * BLOCK;
    var sum = vec3f(0.);
    for (var y = -2; y <= 2; y += 2) {
        for (var x = -2; x <= 2; x += 2) {
            sum += read_at(center + vec2f(f32(x), f32(y)), extent);
        }
    }
    return vec4f(sum * (1./9.), 1.);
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
    let bevel = min(12.*v.scale,radius*0.68) * v.strength;
    let sine = 0.995 * smoothstep(0.12,1.,1. - depth/max(bevel,0.01));
    let t = sine / 1.48;
    let bend = bevel * 2.28 * (sine*sqrt(1.-t*t) - t*sqrt(1.-sine*sine));
    let shoulder = 1. - smoothstep(0.,max(bevel,0.01),depth);
    // Vary magnification along the perimeter as well as across it.
    // Straight lines then follow the pill at its ends and long edges.
    let bound = vec2<f32>(18.0*v.scale);
    let flare = clamp(center * 0.075, -bound, bound);
    let offset = center * 0.036 + flare*shoulder + normal*bend*0.58;
    let p = (v.uv * size - offset) / BLOCK;
    let r = clamp(v.scale*0.24, 0.37, 0.72) * (1. - 0.55*shoulder);
    let d = vec2f(r,-r);
    let rgb = (soft(p-d)+soft(p+d)+soft(p-d.xx)+soft(p+d.xx))*0.25;
    let brightness = dot(rgb,vec3f(0.2126,0.7152,0.0722));
    let glare = max(brightness - 0.12,0.) * (1. - 0.84*shoulder);
    let body = rgb * (0.58/(0.58 + glare));
    let key = dot(normal,vec2f(-0.46,-0.8879));
    let rim = 1. - smoothstep(0.,1.35*v.scale,depth);
    let sheen = (0.095 + 0.055*shoulder)*(1. - smoothstep(0.06,0.52,brightness));
    let reflection = sheen + (0.04 + 0.33*key*key)*rim + 0.055*max(key,0.)*shoulder;
    var pane = mix(body, vec3f(1.), reflection);
    if v.strength < 1. {
        // Fade continuously back to the full-resolution scene on dismissal.
        pane = mix(read_at(v.uv*size, size), pane, v.strength);
    }
    return vec4f(pane, 1.);
}
