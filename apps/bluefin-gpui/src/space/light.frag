#version 300 es
precision highp float;
uniform highp sampler2D picture;
uniform bool reducing;
uniform vec2 rasterScale;
out vec4 color;
// Same emitter layout, integration and black-border handling as light.wgsl.
void main(){
    vec2 id=floor(gl_FragCoord.xy);
    int row=int(id.y);
    vec3 sum=vec3(0.);
    if(reducing){
        vec2 size=vec2(textureSize(picture,0));
        vec2 span=size*rasterScale/vec2(96.,64.);
        vec2 lo=id*span+.5*size*(1.-rasterScale);
        vec2 hi=lo+span;
        ivec2 start=ivec2(max(floor(lo),vec2(0.)));
        ivec2 end=ivec2(min(ceil(hi),size));
        for(int y=start.y;y<end.y;y++){
            float dy=min(hi.y,float(y+1))-max(lo.y,float(y));
            for(int x=start.x;x<end.x;x++){
                float dx=min(hi.x,float(x+1))-max(lo.x,float(x));
                vec3 c=texelFetch(picture,ivec2(x,y),0).rgb;
                vec3 linear=mix(pow((c+.055)/1.055,vec3(2.4)),c/12.92,lessThanEqual(c,vec3(.04045)));
                sum+=linear*(dx*dy);
            }
        }
        color=vec4(sqrt(sum/(span.x*span.y)),1.);
        return;
    }
    bool side=row>=2;
    float count=side?8.:12.;
    if(id.x>=(row==4?6.:count)){color=vec4(0.);return;}
    if(row==4){
        ivec2 base=ivec2(int(id.x)%3,int(id.x)/3)*32;
        for(int y=0;y<32;y++){
            for(int x=0;x<32;x++){
                vec3 c=texelFetch(picture,base+ivec2(x,y),0).rgb;
                sum+=c*c;
            }
        }
        color=vec4(sqrt(sum/1024.),1.);
        return;
    }
    vec3 inner=vec3(0.),field=vec3(0.);
    for(int j=0;j<64;j++){
        float x=float(j%8),y=float(j/8);
        vec2 st=(vec2(x,y)+.5+.78*(fract(vec2(y,x)*.618034)-.5))/8.;
        float u=(id.x+st.x)/count;
        float depth=.009+.099*st.y;
        float v=row%2==1?1.-depth:depth;
        vec2 q=side?vec2(v,u):vec2(u,v);
        vec3 c=textureLod(picture,q,0.).rgb;
        sum+=c*c;
        if(j<16){
            float d=.129+.086*st.y*4.;
            float h=row%2==1?1.-d:d;
            vec3 b=textureLod(picture,side?vec2(h,u):vec2(u,h),0.).rgb;
            inner+=b*b;
            float t=st.y*4.;
            float r=mix(u,.5,.28+.59*t);
            float f=mix(.225,.495,t);
            float w=row%2==1?1.-f:f;
            vec3 a=textureLod(picture,side?vec2(w,r):vec2(r,w),0.).rgb;
            field+=a*a;
        }
    }
    vec3 light=sum/64.;
    // Prefer the nearest band with a usable signal. Lift shadows before
    // the 8-bit temporal blend, preserving hue and zero radiance on black.
    inner/=16.;
    field/=16.;
    float nearWeight=smoothstep(.001,.023,max(light.r,max(light.g,light.b)));
    float midWeight=smoothstep(.001,.018,max(inner.r,max(inner.g,inner.b)));
    light=mix(mix(field,inner,.24+.76*midWeight),light,.2+.8*nearWeight);
    float peak=max(light.r,max(light.g,light.b));
    light*=pow(max(peak,.001),-.56);
    color=vec4(light,1.);
}
