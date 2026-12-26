// One pixel per light, in linear RGB. Rows 0/1 run along the top/bottom,
// 2/3 down each side. Row 4 represents the six broad screen emitters.
// Only the integration pass and the screen itself read decoded pixels.
@group(0) @binding(0) var picture:texture_2d<f32>;
@group(0) @binding(1) var linearSampler:sampler;
@group(0) @binding(2) var<uniform> rasterScale:vec4f;
override NATIVE_LIGHT_SAMPLING:bool=false;
override LINEAR_MOVIE:bool=false;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
    return vec4f(f32((i<<1u)&2u)*2.-1.,f32(i&2u)*2.-1.,0.,1.);
}
// Area integrate the visible raster in linear light. Fractional pixels
// straddling two bins share their energy. Unlit glass contributes zero,
// including at the edge of a letterbox. Square-root encoding preserves
// low luminances in the small portable UNORM attachment.
@fragment fn integrate(@builtin(position) pixel:vec4f)->@location(0) vec4f {
    let size=vec2f(textureDimensions(picture));
    let span=size*rasterScale.xy/vec2f(96.,64.);
    let lo=floor(pixel.xy)*span+.5*size*(1.-rasterScale.xy);
    if NATIVE_LIGHT_SAMPLING {
        // Limit only indirect light estimation to 4x4 samples per bin.
        // Stagger strata across bins to avoid aliasing thin stripes. Keep
        // the offsets fixed across frames so a still image never flickers.
        let cell=floor(pixel.xy);
        let phase=fract(cell*vec2f(.75487767,.56984029));
        var sum=vec3f(0.);
        for(var j=0;j<16;j++){
            let grid=vec2f(f32(j%4),f32(j/4));
            let jitter=fract(phase+grid.yx*vec2f(.618034,.414214));
            let at=lo+span*(grid+.1+.8*jitter)*.25;
            // Bins outside the displayed video are black, not edge-clamped.
            if all(at>=vec2f(0.)) && all(at<size) {
                let c=textureLoad(picture,vec2i(at),0).rgb;
                if LINEAR_MOVIE {
                    sum+=max(c,vec3f(0.));
                } else {
                    sum+=select(pow((c+.055)/1.055,vec3f(2.4)),c/12.92,c<=vec3f(.04045));
                }
            }
        }
        return vec4f(sqrt(sum/16.),1.);
    }
    let hi=lo+span;
    let start=vec2i(max(floor(lo),vec2f(0.)));
    let end=vec2i(min(ceil(hi),size));
    var energy=vec3f(0.);
    for(var y=start.y;y<end.y;y++){
        let dy=min(hi.y,f32(y+1))-max(lo.y,f32(y));
        for(var x=start.x;x<end.x;x++){
            let dx=min(hi.x,f32(x+1))-max(lo.x,f32(x));
            let c=textureLoad(picture,vec2i(x,y),0).rgb;
            let linear=select(pow((c+.055)/1.055,vec3f(2.4)),c/12.92,c<=vec3f(.04045));
            energy+=linear*(dx*dy);
        }
    }
    return vec4f(sqrt(energy/(span.x*span.y)),1.);
}

@fragment fn fs(@builtin(position) pixel:vec4f)->@location(0) vec4f {
    let id=floor(pixel.xy);
    let row=i32(id.y);
    let side=row>=2;
    let count=select(12.,8.,side);
    if id.x>=select(count,6.,row==4) {return vec4f(0.);}
    var sum=vec3f(0.);
    if row==4 {
        let base=vec2i(i32(id.x)%3,i32(id.x)/3)*32;
        for(var y=0;y<32;y++){
            for(var x=0;x<32;x++){
                let c=textureLoad(picture,base+vec2i(x,y),0).rgb;
                sum+=c*c;
            }
        }
        return vec4f(sqrt(sum/1024.),1.);
    }
    var inner=vec3f(0.);
    var field=vec3f(0.);
    // Stable, staggered strata break up alignment with text and fine stripes.
    for (var j=0;j<64;j++) {
        let x=f32(j%8);
        let y=f32(j/8);
        let st=(vec2f(x,y)+.5+.78*(fract(vec2f(y,x)*.618034)-.5))/8.;
        let u=(id.x+st.x)/count;
        let depth=.009+.099*st.y;
        let v=select(depth,1.-depth,row%2==1);
        var q=select(vec2f(u,v),vec2f(v,u),side);
        let c=textureSampleLevel(picture,linearSampler,q,0.).rgb;
        sum+=c*c;
        if j<16 {
            let d=.129+.086*st.y*4.;
            let h=select(d,1.-d,row%2==1);
            let b=textureSampleLevel(picture,linearSampler,select(vec2f(u,h),vec2f(h,u),side),0.).rgb;
            inner+=b*b;
            // A deep, converging band still sees the picture behind letterboxing.
            let t=st.y*4.;
            let r=mix(u,.5,.28+.59*t);
            let f=mix(.225,.495,t);
            let w=select(f,1.-f,row%2==1);
            let a=textureSampleLevel(picture,linearSampler,select(vec2f(r,w),vec2f(w,r),side),0.).rgb;
            field+=a*a;
        }
    }
    var light=sum/64.;
    // Prefer the nearest band with a usable signal. Lift shadows before
    // the 8-bit temporal blend, preserving hue and zero radiance on black.
    inner/=16.;
    field/=16.;
    let nearWeight=smoothstep(.001,.023,max(light.r,max(light.g,light.b)));
    let midWeight=smoothstep(.001,.018,max(inner.r,max(inner.g,inner.b)));
    light=mix(mix(field,inner,.24+.76*midWeight),light,.2+.8*nearWeight);
    let peak=max(light.r,max(light.g,light.b));
    light*=pow(max(peak,.001),-.56);
    return vec4f(light,1.);
}
