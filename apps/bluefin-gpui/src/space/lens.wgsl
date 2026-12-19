// The texture is a copy of a single control rectangle from the current
// frame, including the picture, before the browser draws the labels.
@group(0) @binding(0) var backdrop: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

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
    let p = v.uv * size - normal*bend;
    // A larger control has a broader optical footprint. Collapse the
    // filter continuously to the original video when the dock withdraws.
    let panel = smoothstep(52.,140.,size.y/v.scale);
    let spread = (1. + panel * 0.46) * v.scale * v.strength;
    let d = vec2f(1.43,-1.43)*spread;
    let a = vec2f(3.05,0.)*spread;
    let rgb = read_at(p,size)*0.16 + (read_at(p+d,size)+read_at(p-d,size)
        +read_at(p+d.xx,size)+read_at(p-d.xx,size))*0.13
        + (read_at(p+a,size)+read_at(p-a,size)+read_at(p+a.yx,size)+read_at(p-a.yx,size))*0.08;
    let brightness = dot(rgb,vec3f(0.2126,0.7152,0.0722));
    let excess = max(brightness - 0.21,0.);
    let shoulder = excess * (1.65 + 1.28*panel);
    let glare = (excess / max(brightness,0.001)) * (shoulder / (1. + shoulder));
    return vec4f(rgb * (1. - v.strength*glare),1.);
}
