#version 300 es
precision highp float;
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 texcoord;
layout(location=3) in float material;
layout(location=4) in vec3 albedo;
layout(location=5) in vec4 paths;
out vec4 transport;
uniform mat4 projection, view;
uniform vec3 eye;
uniform float spin, amplitude;
uniform vec4 feet;
uniform vec4 visitor;
uniform vec3 fabric;
uniform bool cabinet;
out vec3 p,n,base;
out vec2 uv;
flat out int m;
uniform bool led,hasPicture;
uniform vec4 aperture;
uniform sampler2D decoder;
out vec3 edgeLight;
uniform highp int finishId;
flat out vec3 cell0,cell1,cell2,cell3,cell4,cell5;
vec3 radiance(vec2 cell){
    vec3 sum=vec3(0.);
    for(int j=0;j<2;j++)for(int k=0;k<2;k++){
        vec2 q=(cell+(vec2(k,j)+.5)/2.)/vec2(3.,2.);
        vec3 rgb=textureLod(decoder,q,0.).rgb;
        sum+=rgb*rgb;
    }
    return sum/4.;
}
vec3 strip(vec2 q,vec2 inset){
    vec2 pos=clamp(q,.027,.973);
    vec3 rim=textureLod(decoder,pos,0.).rgb;
    vec3 inside=textureLod(decoder,pos+inset,0.).rgb;
    return mix(rim*rim,inside*inside,.21+.61*(1.-smoothstep(.0,.09,max(rim.r,max(rim.g,rim.b)))));
}
// Individually sampled perimeter LEDs. Integrate in cabinet coordinates,
// with emitter cosine, receiver cosine, finite die size and inverse square
// falloff. This runs on the room vertices only. The transport bake supplies
// visibility and indirect light. Separate strip UVs drive the wall inlays.
uniform vec4 panelBox,stripBox;
out vec3 ledFlux;
vec3 ledBank(vec3 point,vec3 normal){
    bool calibrated=stripBox.z==0.;
    vec2 size=calibrated?vec2(panelBox.w,-panelBox.w*aperture.x/aperture.y)*.957:stripBox.zw;
    vec3 pos=point-vec3(0.,.722,-1.59);
    float c=cos(spin),s=sin(spin);
    mat3 local=mat3(c,0.,s, 0.,1.,0., -s,0.,c);
    vec3 center=calibrated?panelBox.xyz-vec3(0.,0.,.055):vec3(0.,stripBox.x,stripBox.y);
    vec3 d=local*pos-center;
    if(d.z>=0.)return vec3(0.);
    vec3 receive=local*normal;
    vec3 incident=vec3(0.);
    for(int j=0;j<40;j++){
        float u=(float(j%12)+.5)/12.;
        float v=(float(j%8)+.5)/8.;
        vec2 edge=j>=24?vec2(float((j-24)/8),v):vec2(u,float(j/12));
        float width=(j>=24?size.y/8.:size.x/12.)/(calibrated?.957:1.);
        vec2 l=(edge-.5)*size*vec2(1.,-1.);
        vec3 delta=vec3(l,0.)-d;
        float r2=dot(delta,delta)+.32*width*width;
        float weight=width*max(0.,dot(receive,delta))*delta.z/(r2*r2);
        vec3 rgb=textureLod(decoder,clamp(edge,.021,.979),0.).rgb;
        incident+=rgb*rgb*weight;
    }
    return incident*.148;
}
vec3 perimeterColor(vec3 ray) {
    vec2 d=ray.xy*aperture.xy+(aperture.zw-.5)*max(0.,-ray.z);
    float radius=max(.00001,max(abs(d.x),abs(d.y)));
    vec2 edge=0.5+0.5*d/radius;
    bool side=abs(d.x)>abs(d.y);
    vec2 axis=side?vec2(0.,.046):vec2(.027,0.);
    vec2 inset=(.5-edge)*.216;
    vec3 mid=strip(edge,inset);
    vec3 nearPair=strip(edge+axis,inset)+strip(edge-axis,inset);
    vec3 farPair=strip(edge+2.*axis,inset)+strip(edge-2.*axis,inset);
    return (mid*4.+nearPair*2.+farPair)*.1;
}
vec3 ledColor(vec3 c) {
    return max(vec3(0.),c*1.11-vec3(.11*dot(c,vec3(.213,.715,.072))))*amplitude;
}
void main(){
    transport=paths;
    bool guest=visitor.w>0.;
    float angle=guest?-visitor.z:spin;
    float c=cos(angle),s=sin(angle);
    mat3 turn=mat3(c,0.,-s, 0.,1.,0., s,0.,c);
    p=cabinet?turn*position+vec3(0.,.722,-1.59):position;
    n=cabinet?turn*normal:normal;
    if(guest){p=turn*position+vec3(visitor.x,0.,visitor.y);n=turn*normal;}
    if(material==54.){
        float travel=feet.x*(panelBox.w*.5+.012);
        p.x+=sign(position.x)*(travel*(1.-texcoord.x)-.002);
        n=normalize(vec3(normal.x*2.96/(3.333-travel),0.,1.));
    }
    edgeLight=vec3(0.);
    ledFlux=vec3(0.);
    bool tube=finishId<=6 || (finishId==7 && stripBox.y<-.14);
    if(material==52. && led && hasPicture && aperture.x>0. && !tube && finishId!=9) {
        ledFlux=ledBank(p,n);
        edgeLight=perimeterColor(p-(finishId==10?vec3(0.,1.278,.13):vec3(0.,1.211,.714)));
    }
    ledFlux=ledColor(ledFlux);
    edgeLight=ledColor(edgeLight);
    gl_Position=projection*view*vec4(p-eye,1.);
    cell0=cell1=cell2=cell3=cell4=cell5=vec3(0.);
    if(material==52.){
        if(hasPicture && finishId!=10 && finishId!=9) {
            // A sparse area sample is enough for indirect colour.
            cell0=radiance(vec2(1,0));cell1=radiance(vec2(1,1));
            cell0=(cell0+cell1)*.5;
            if(tube){
                vec3 side=mix(radiance(vec2(0.,1.)),radiance(vec2(2.,1.)),smoothstep(-.85,.85,p.x));
                cell0=mix(cell0,side,.42);
                edgeLight=ledColor(.52*cell0);
                cell0*=1.76*amplitude;
            }
            cell1=cell2=cell3=cell4=cell5=cell0;
        }else if(hasPicture){
            cell0=radiance(vec2(0,0));cell1=radiance(vec2(1,0));cell2=radiance(vec2(2,0));
            cell3=radiance(vec2(0,1));cell4=radiance(vec2(1,1));cell5=radiance(vec2(2,1));
        }
    }
    uv=texcoord;
    m=int(material+.5);
    base=(guest && m==35)?fabric:albedo;
}
