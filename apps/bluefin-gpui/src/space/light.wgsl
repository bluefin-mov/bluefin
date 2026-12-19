// One pixel per light, in linear RGB. Rows 0/1 run along the top/bottom,
// 2/3 down each side. Row 4 represents the six broad screen emitters.
// Only this pass and the screen material can read the video.
@group(0) @binding(0) var picture:texture_2d<f32>;
@group(0) @binding(1) var linearSampler:sampler;
@group(0) @binding(2) var<uniform> rasterScale:vec4f;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
    return vec4f(f32((i<<1u)&2u)*2.-1.,f32(i&2u)*2.-1.,0.,1.);
}
@fragment fn fs(@builtin(position) pixel:vec4f)->@location(0) vec4f {
    let id=floor(pixel.xy);
    let row=i32(id.y);
    let side=row>=2;
    let count=select(12.,8.,side);
    if id.x>=select(count,6.,row==4) {return vec4f(0.);}
    var sum=vec3f(0.);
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
        if row==4 {q=(vec2f(id.x%3.,floor(id.x/3.))+st)/vec2f(3.,2.);}
        q=(q-.5)*rasterScale.xy+.5;
        let c=textureSampleLevel(picture,linearSampler,q,0.).rgb*select(0.,1.,all(abs(q-.5)<=vec2f(.5)));
        sum+=c*c;
        if row!=4 && j<16 {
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
    if row!=4 {
        // Prefer the nearest band with a usable signal. Lift shadows before
        // the 8-bit temporal blend, preserving hue and a dim neutral idle bias.
        inner/=16.;
        field/=16.;
        let nearWeight=smoothstep(.001,.023,max(light.r,max(light.g,light.b)));
        let midWeight=smoothstep(.001,.018,max(inner.r,max(inner.g,inner.b)));
        light=mix(mix(field,inner,.24+.76*midWeight),light,.2+.8*nearWeight);
        let peak=max(light.r,max(light.g,light.b));
        light*=pow(max(peak,.001),-.56);
        light+=vec3f(.024)*max(0.,1.-peak*12.);
    }else{
        // Preserve dark screen detail in the normalized 8-bit light buffer.
        light=sqrt(light);
    }
    return vec4f(light,1.);
}
