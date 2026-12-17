#version 300 es
precision highp float;
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 texcoord;
layout(location=3) in float material;
layout(location=4) in vec3 albedo;
uniform mat4 projection, view;
uniform vec3 eye;
uniform float spin;
uniform vec4 visitor;
uniform vec3 fabric;
uniform bool cabinet;
out vec3 p,n,base;
out vec2 uv;
flat out int m;
void main(){
    bool guest=visitor.w>0.;
    float angle=guest?-visitor.z:spin;
    float c=cos(angle),s=sin(angle);
    mat3 turn=mat3(c,0.,-s, 0.,1.,0., s,0.,c);
    p=cabinet?turn*position+vec3(0.,.722,-1.59):position;
    n=cabinet?turn*normal:normal;
    if(guest){p=turn*position+vec3(visitor.x,0.,visitor.y);n=turn*normal;}
    gl_Position=projection*view*vec4(p-eye,1.);
    uv=texcoord;
    m=int(material+.5);
    base=(guest && m==35)?fabric:albedo;
}
