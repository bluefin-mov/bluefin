#version 300 es
precision highp float;
uniform sampler2D picture;
uniform vec2 rasterScale;
out vec4 color;
// Same emitter layout, integration and black-border handling as light.wgsl.
void main(){
    vec2 id=floor(gl_FragCoord.xy);
    int row=int(id.y);
    bool side=row>=2;
    float count=side?8.:12.;
    if(id.x>=(row==4?6.:count)){color=vec4(0.);return;}
    vec3 sum=vec3(0.),inner=vec3(0.),field=vec3(0.);
    for(int j=0;j<64;j++){
        float x=float(j%8),y=float(j/8);
        vec2 st=(vec2(x,y)+.5+.78*(fract(vec2(y,x)*.618034)-.5))/8.;
        float u=(id.x+st.x)/count;
        float depth=.009+.099*st.y;
        float v=row%2==1?1.-depth:depth;
        vec2 q=side?vec2(v,u):vec2(u,v);
        if(row==4)q=(vec2(mod(id.x,3.),floor(id.x/3.))+st)/vec2(3.,2.);
        q=(q-.5)*rasterScale+.5;
        vec3 c=textureLod(picture,q,0.).rgb*float(all(lessThanEqual(abs(q-.5),vec2(.5))));
        sum+=c*c;
        if(row!=4 && j<16){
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
    if(row!=4) {
        // Prefer the nearest band with a usable signal. Lift shadows before
        // the 8-bit temporal blend, preserving hue and a dim neutral idle bias.
        inner/=16.;
        field/=16.;
        float nearWeight=smoothstep(.001,.023,max(light.r,max(light.g,light.b)));
        float midWeight=smoothstep(.001,.018,max(inner.r,max(inner.g,inner.b)));
        light=mix(mix(field,inner,.24+.76*midWeight),light,.2+.8*nearWeight);
        float peak=max(light.r,max(light.g,light.b));
        light*=pow(max(peak,.001),-.56);
        light+=vec3(.024)*max(0.,1.-peak*12.);
    }else{
        // Preserve dark screen detail in the normalized 8-bit light buffer.
        light=sqrt(light);
    }
    color=vec4(light,1.);
}
