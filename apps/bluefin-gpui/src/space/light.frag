#version 300 es
precision highp float;
uniform sampler2D picture;
out vec4 color;
// Same emitter layout, integration and black-border handling as light.wgsl.
void main(){
    vec2 id=floor(gl_FragCoord.xy);
    int row=int(id.y);
    bool side=row>=2;
    float count=side?8.:12.;
    if(id.x>=(row==4?6.:count)){color=vec4(0.);return;}
    vec3 sum=vec3(0.),inner=vec3(0.);
    for(int j=0;j<64;j++){
        float x=float(j%8),y=float(j/8);
        vec2 st=(vec2(x,y)+.5+.78*(fract(vec2(y,x)*.618034)-.5))/8.;
        float u=(id.x+st.x)/count;
        float depth=.009+.099*st.y;
        float v=row%2==1?1.-depth:depth;
        vec2 q=side?vec2(v,u):vec2(u,v);
        if(row==4)q=(vec2(mod(id.x,3.),floor(id.x/3.))+st)/vec2(3.,2.);
        vec3 c=textureLod(picture,q,0.).rgb;
        sum+=c*c;
        if(row!=4 && j<16){
            float d=.129+.086*st.y*4.;
            float h=row%2==1?1.-d:d;
            vec3 b=textureLod(picture,side?vec2(h,u):vec2(u,h),0.).rgb;
            inner+=b*b;
        }
    }
    vec3 light=sum/64.;
    if(row!=4) {
        float signal=smoothstep(.001,.019,max(light.r,max(light.g,light.b)));
        light=mix(inner/16.,light,.14+.86*signal);
    }
    color=vec4(light,1.);
}
