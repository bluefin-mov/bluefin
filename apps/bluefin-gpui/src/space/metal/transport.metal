// Offline, view-independent diffuse transfer. Runtime shaders handle changing
// source radiance, view-dependent reflection and the front glass interfaces.
#include <metal_stdlib>
#include <metal_raytracing>
using namespace metal;
using namespace raytracing;

struct Receiver { float4 position, normal; };
struct Face { float4 a, b, c, colour; };
struct Light { float4 p, u, v; };
// A separate dispatch retains per-fixture irradiance without changing
// the compact picture / daylight format read by older clients.
#ifdef FIXTURES
constant uint width = 32;
#else
constant uint width = 16;
#endif
struct Transfer { float value[width]; };
constant uint lanes = 64;
constant uint paths = 1024;
// The glass-rich apartment retained measurable energy through bounce ten.
// Terminate depleted paths early without dropping saturated colour channels.
#ifdef BOUNCES
constant uint depths = 16;
#else
constant uint depths = 10;
#endif

static uint hash32(uint x) {
    x ^= x >> 16; x *= 0x7feb352du;
    x ^= x >> 15; x *= 0x846ca68bu;
    return x ^ (x >> 16);
}

static float jitter(uint seed) {
    return (float(hash32(seed) >> 9) + .5f) / 8388608.f;
}

static float2 samples(uint index, uint count) {
    float a = (float(index) + .5f) / float(count);
    float b = float(reverse_bits(index)) * 0x1p-32f + .5f / float(count);
    return float2(a, fract(b));
}

// Equal area screen strata in the same picture order as the player.
static float2 screenUV(uint patchIndex, float2 localUV) {
    return (float2(patchIndex%3,1-patchIndex/3)+localUV)/float2(3.f,2.f);
}

static float3 hemisphere(float3 n, float2 xi) {
    float3 tangent = normalize(cross(n, abs(n.y)<.95f ? float3(0,1,0) : float3(1,0,0)));
    float c;
    float s = sincos(2.f * M_PI_F * xi.y, c);
    return n * sqrt(1.f - xi.x) + sqrt(xi.x) * (c*tangent + s*cross(n,tangent));
}

static float3 facing(Face f, float3 direction) {
    float3 n = normalize(cross(f.b.xyz - f.a.xyz, f.c.xyz - f.a.xyz));
    return dot(n, direction) > 0.f ? -n : n;
}

// Stop at opaque objects. Light through multiple thin layers loses energy
// at every crossing. Positions and shadow ray tolerances are in metres.
static float visibility(primitive_acceleration_structure room, device const Face *faces,
                        float3 p, float3 direction, float length) {
    intersector<triangle_data> query;
    float pass = 1.f;
    float start = .0002f;
    for (uint layer = 0; layer < 32; ++layer) {
        if (start >= length) return pass;
        auto hit = query.intersect(ray(p, direction, start, length), room);
        if (hit.type == intersection_type::none) return pass;
        pass *= faces[hit.primitive_id].a.w;
        if (pass < .001f) return 0.f;
        start = hit.distance + .00025f;
    }
    return 0.f;
}

static void illuminate(thread Transfer &result, primitive_acceleration_structure room,
                       primitive_acceleration_structure tube, device const Face *faces,
                       uint cabinetStart, uint index, Light lamp, float3 p, float3 n,
                       float2 uv, float4 throughput, bool direct) {
    uint channel = uint(lamp.u.w);
// Fixture runs retain window and display emitters as independent slots,
    // including when evaluating the reverse-facing audio installation.
    float3 q = lamp.p.xyz + lamp.u.xyz*(uv.x-.5f) + lamp.v.xyz*(uv.y-.5f);
    const bool crt = channel == 2 && lamp.v.w > 0.f;
    if (crt) {
#ifndef FIXTURES
        if (direct) {
            float3 d = q - p;
            float r2 = max(1.e-6f, dot(d,d));
            result.value[15] += throughput.w * lamp.p.w * max(-d.z,0.f) * max(dot(n,d),0.f)
                              / (r2*(.056f+r2));
        }

#endif
        // The first intersection from the viewer must be a glass triangle.
        // Place the phosphor behind it and trace back out to the receiver.
        intersector<triangle_data> query;
        float3 probe = q + float3(0,0,.12f);
        float3 inward = float3(0,0,-1);
        auto hit = query.intersect(ray(probe, inward, .0002f, .29f), tube);
        if (hit.type == intersection_type::none) return;
        Face panel = faces[cabinetStart + hit.primitive_id];
        if (panel.a.w == 0.f) return;
        q = probe + hit.distance * inward - facing(panel,inward) * lamp.v.w;
        auto exitHit = query.intersect(ray(q,normalize(p-q),.0002f,distance(p,q)),tube);
        if (exitHit.type == intersection_type::none || faces[cabinetStart+exitHit.primitive_id].a.w == 0.f) return;
    }
    float3 delta = q - p;
    float r2 = dot(delta,delta);
    if (r2 < 1.e-8f) return;
    float r = sqrt(r2);
    float3 dir = delta / r;
    float cosine = max(dot(n,dir),0.f);
    if (channel == 1) cosine *= abs(dot(normalize(cross(lamp.u.xyz,lamp.v.xyz)),dir));
    if (channel == 2) cosine *= max(-dir.z,0.f);
    if (channel == 3) cosine *= max(dir.z,0.f);
    if (cosine == 0.f) return;
    float transmission = visibility(room, faces, p, dir, r-.0003f);
    if (transmission == 0.f) return;
    if (lamp.v.w < 0.f) {
        // Projector to fabric. The screen patch then radiates diffusely.
        float3 lens = float3(0,3.27f,3.596f);
        float3 axis = lamp.p.xyz-lens;
        float3 beam = q-lens;
        transmission *= visibility(room, faces, lens, normalize(beam), length(beam)-.0003f);
        float cosA = max(dot(normalize(axis),normalize(beam)),0.f);
        transmission *= .86f * -normalize(beam).z * dot(axis,axis)/dot(beam,beam) * powr(cosA,4.f);
    }
    float flux = lamp.p.w * transmission * cosine / (r2+(channel==4 ? .00013f : .056f));
    float energy = flux * throughput.w;
#ifdef BOUNCES
    // Pair adjacent path lengths. The second row isolates picture light.
    result.value[index/2] += energy;
    if (channel == 2) result.value[8+index/2] += energy;
#elif defined(FIXTURES)
    result.value[index] += energy;
#else
    result.value[crt && !direct ? 3 : channel] += energy;
    if (channel != 2 || (crt && direct)) return;
    uint patchIndex = min(uint(uv.x*3.f),2u) + (uv.y < .5f ? 3u : 0u);
    result.value[5+patchIndex] += energy;
    if (direct) result.value[11] += energy;
    for (uint i=0;i<3;++i) result.value[12+i] += flux * throughput[i];
#endif
}

// Sample transmission or a diffuse reflection without counting the same
// incident energy twice. RGB throughput follows the sequence of hit surfaces.
static bool bounce(primitive_acceleration_structure room, device const Face *faces,
                   thread float3 &p, thread float3 &n, thread float4 &weight,
                   float3 dir, uint seed) {
    intersector<triangle_data> query;
    float start = .0002f;
    for (uint layer=0;layer<32;++layer) {
        auto hit = query.intersect(ray(p,dir,start,32.f),room);
        if (hit.type == intersection_type::none) return false;
        Face f = faces[hit.primitive_id];
        float pass = f.a.w;
        if (pass > 0.f && jitter(seed+layer) < pass) {
            start = hit.distance + .00025f;
            continue;
        }
        weight *= float4(f.colour.xyz, f.b.w) / (1.f-pass);
        if (max(max(weight.x,weight.y),max(weight.z,weight.w)) < 1.e-5f/float(paths)) return false;
        n = facing(f,dir);
        p += hit.distance * dir + .0005f*n;
        return true;
    }
    return false;
}

kernel void transport(device const Receiver *receivers [[buffer(0)]],
                      device const Light *lights [[buffer(1)]],
                      device const Face *faces [[buffer(2)]],
                      primitive_acceleration_structure room [[buffer(3)]],
                      primitive_acceleration_structure tube [[buffer(4)]],
                      device Transfer *output [[buffer(5)]],
                      constant uint4 &args [[buffer(6)]],
                      uint group [[threadgroup_position_in_grid]],
                      uint lane [[thread_index_in_threadgroup]],
                      uint simdGroup [[simdgroup_index_in_threadgroup]],
                      uint index [[thread_index_in_simdgroup]]) {
    uint pointIndex = args.x + group;
    Receiver v = receivers[pointIndex];
    Transfer result = {};
    if (!v.position.w || length_squared(v.normal.xyz)<1.e-10f) {
        if (lane==0) output[pointIndex] = result;
        return;
    }
    float3 normal = normalize(v.normal.xyz);
    float3 origin = v.position.xyz + normal * .002f;
#ifndef BOUNCES
    for (uint j=0;j<args.w;++j) {
        Light lamp = lights[j];
        uint strata = lamp.u.w==2.f ? 6 : 1;
        for (uint patchId=0;patchId<strata;++patchId) {
            float2 localUV = samples(lane,lanes);
            float2 uv = strata==6 ? screenUV(patchId,localUV) : localUV;
            illuminate(result,room,tube,faces,args.y,j,lamp,origin,normal,
                       uv,float4(1.f/float(lanes*strata)),true);
        }
    }
#endif
    // One low-discrepancy hemisphere per receiver. Rotate successive bounces
    // independently of the screen sample to avoid directional bias.
    for (uint k=lane;k<paths;k+=lanes) {
        float3 p=origin, n=normal;
        float4 weight=float4(1.f/float(paths));
        uint seed=hash32(k + pointIndex*paths);
        float2 xi=samples(k,paths);
        xi.y=fract(xi.y + jitter(pointIndex));
        for (uint depth=0;depth<depths;++depth) {
            seed=hash32(seed+1u);
            float3 dir=hemisphere(n,xi);
            if (!bounce(room,faces,p,n,weight,dir,seed)) break;
            for (uint j=0;j<args.w;++j) {
                uint u=seed + 67u*j;
                float2 sampleUV=float2(jitter(u+32u),jitter(u+33u));
                // Evaluate all six patches at the first reflection. Selecting
                // just one here leaves stray bright colours in dark corners.
                uint strata = depth==0 && lights[j].u.w==2.f ? 6 : 1;
                for (uint patchId=0;patchId<strata;++patchId) {
                    float2 uv = strata==6 ? screenUV(patchId,sampleUV) : sampleUV;
#ifdef BOUNCES
                    uint slot = depth;
#else
                    uint slot = j;
#endif
                    illuminate(result,room,tube,faces,args.y,slot,lights[j],p,n,uv,weight/float(strata),false);
                }
            }
            xi=float2(jitter(seed+34u), jitter(seed+35u));
        }
    }
    threadgroup float partial[2][width];
    for (uint j=0;j<width;++j) {
        float sum=simd_sum(result.value[j]);
        if (index==0) partial[simdGroup][j]=sum;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (lane<width) output[pointIndex].value[lane]=partial[0][lane]+partial[1][lane];
}
