#version 300 es
precision highp float;
in vec3 p,n,base;
in vec2 uv;
flat in int m;
uniform vec3 eye;
uniform sampler2D atlas, printTex, decoder, recordArt, chassis, interiorMap;
uniform int finishId;
uniform vec4 lamp, feet;
uniform float time, amplitude, spin;
uniform bool cabinet, hasPicture, led, lines, curved;
out vec4 color;

float noise(vec2 v){
    vec3 a=fract(vec3(v.xyx)*vec3(.1031,.103,.0973));
    a+=dot(a,a.yzx+33.33);
    return fract((a.x+a.y)*a.z);
}
float pattern(vec2 v){
    vec2 i=floor(v),f=fract(v); f=f*f*(3.-2.*f);
    return mix(mix(noise(i),noise(i+vec2(1.,0.)),f.x),mix(noise(i+vec2(0.,1.)),noise(i+1.),f.x),f.y);
}
float wood(vec2 v){
    float curl=pattern(v*vec2(3.,17.));
    return .74+.29*pattern(vec2(v.x*5.,v.y*130.+curl*2.))+.12*curl+.04*sin(v.y*750.+curl*8.);
}
float blob(vec2 q){return 1./(1.+dot(q,q));}
vec3 light(vec3 at,vec3 N,vec3 V,float gloss){
    vec3 d=at-p;
    vec3 L=normalize(d);
    float soft=.11+max(0.,dot(N,L));
    float specular=pow(max(0.,dot(N,normalize(L+V))),gloss);
    return vec3(soft,specular,1.)/(.42+dot(d,d));
}
void main(){
    vec3 N=normalize(n);
    vec3 V=normalize(eye-p);
    vec3 a=base;
    vec3 emission=vec3(0.);
    vec3 tint=lamp.rgb*lamp.rgb;
    float shine=.026;
    if(m<16){
        vec2 tile=vec2(float(m%4),float(m/4));
        vec2 local=uv;
        if(m==14)local.y=.134+.866*uv.y;
        a=texture(atlas,(tile+clamp(local,.003,.997))*.25).rgb;
        if(m==8||m==9||m==12||m==13||m==15)shine=.15;
        if(m==10) emission=lamp.w*tint*2.7;
    }
    if(m==35){float v=sin(uv.y*150.)*cos(uv.x*100.);a*=.94+.06*v;emission=.047*a;}
    if(m==30){a=texture(chassis,uv).rgb;shine=.06;}
    if(m==17||m==25){
        vec2 st=abs(N.y)>.6?p.xz:vec2(p.x+p.z,p.y);
        a*=wood(st);
        if(m==25){float joint=abs(fract(st.y*6.)-.5);a*=1.-.4*smoothstep(.475,.5,joint);}
        shine=.082;
    }
    if(m==32){
        float u=p.x+p.z;
        a*=.97+.044*pattern(vec2(u,p.y)*24.)+.035*noise(floor(vec2(u,p.y)*380.));
        if(base.r>base.g+.1){
            a*=wood(vec2(p.y,u));
            a*=1.-.6*smoothstep(.47,.50,abs(fract(u*5.)-.5));
        }
        // Crown and baseboard occlusion.
        a*=.64+.36*smoothstep(.04,.57,min(p.y,3.17-p.y));
    }
    if(m==18||m==24){
        vec2 f=(uv-.5)*2.;
        float thread=cos(uv.y*600.)*cos(uv.x*430.);
        a*=.83+.14*thread;
        if(m==18){float band=max(abs(f.x),abs(f.y));a*=.86+.16*cos(band*44.);if(band>.85&&band<.92)a=vec3(.73,.52,.34)*(.77+.2*thread);}
    }
    if(m==19){a=texture(printTex,uv).rgb;emission=a*a*.24;}
    if(m==21){a=texture(recordArt,uv).rgb;emission=a*a*.23;}
    if(m==31){
        vec2 d=uv-.5;float r=length(d);if(r>.5)discard;
        a=vec3(.071+.017*sin(r*670.)+.15*pow(abs(dot(normalize(d),vec2(.85,.527))),21.));
    }
    if(m==22){shine=.43;a*=.93+.07*noise(floor(uv*vec2(20.,460.)));}
    if(m==23)emission=tint*lamp.w*2.;
    if(m==27){
        float tick=step(.87,fract(uv.x*66.))*step(.32,uv.y);
        a=vec3(.12,.105,.09);
        emission=(.1+.64*tick)*lamp.rgb*(.12+lamp.w);
        emission+=vec3(1.,.18,.03)*step(abs(uv.x-.416),.005);
    }
    if(m==33){
        vec2 xy=vec2(fract(uv.x*2.)-.5,uv.y-1.07);
        float phi=atan(xy.x,-xy.y);
        float arc=step(.12,uv.y)*step(uv.y,.34)*step(.84,fract(phi*17.));
        float needle=step(abs(phi-(amplitude-.5)*.60-.04*step(.5,uv.x)),.013)*step(.19,uv.y);
        float mask=(1.-needle)*(1.-arc)*step(.02,fract(uv.x*2.));
        emission=lamp.rgb*mask*(.041+.85*lamp.w)*(.85-.42*uv.y);
        a=vec3(.31,.255,.166)*mask;
    }
    if(m==20||m==26){
        vec2 t=uv;
        if(m==26&&curved){vec2 q=t*2.-1.;t+=q*(dot(q,q)-1.)*.041;}
        vec3 signal=hasPicture?texture(decoder,clamp(t,.0,1.)).rgb:vec3(.045,.061,.085);
        if(any(greaterThan(abs(t-.5),vec2(.5))))signal*=0.;
        float pitch=max(.00001,length(vec2(dFdx(t.y),dFdy(t.y))));
        float fields=min(240.,.30/pitch);
        float shade=lines&&m==26?1.-.12*(1.+cos(t.y*fields*6.2831853)):1.;
        vec2 hl=(uv-vec2(.19,.086))*vec2(2.7,10.);
        color=vec4(signal*shade+.07*lamp.rgb*lamp.w*exp(-dot(hl,hl)),1.);return;
    }
    // Reuse the fixed camera's material references on the room geometry.
    // The console lip, work surface and front panels meet in world space.
    if(finishId>=0&&!cabinet){
        float desk=vec4(.645,.684,.679,.69)[finishId];
        if(m==32&&p.z< -2.49){
            vec2 at=vec2(p.x/4.+.5,(3.15-p.y)*.244);
            if(finishId==0){
                at.x+=.044;
                if(at.x>.305&&at.x<.782&&at.y<.248)at.y=.499-at.y;
            }
            float edge=smoothstep(.0,.09,min(at.x,1.-at.x))*smoothstep(.0,.08,.61-at.y);
            a=mix(a,texture(interiorMap,clamp(at,.002,.998)).rgb*1.45,edge);
        }
        if(m==17&&abs(p.y-.722)<.002&&N.y>.95&&abs(p.x)<1.42&&p.z<0.){
            vec2 st=vec2(.5+p.x*.337,desk+(p.z+1.59)*.045);
            a=texture(interiorMap,st).rgb*1.38;
            shine=.18;
        }
        if(m==24&&p.y<.655&&abs(p.x)<1.42&&p.z<0.){
            vec2 st=vec2(.5+p.x*.342,.737+.23*uv.y);
            a=texture(interiorMap,st).rgb*1.85;
        }
    }
    float floorAO=1.;
    if(p.y>3.19&&N.y<-.95){
        float edge=min(3.-abs(p.x),2.5-abs(p.z));
        floorAO*=.42+.58*smoothstep(0.,.52,edge);
        a*=.61+.033*noise(floor(p.xz*700.));
    }
    if(m==25||m==18){
        floorAO-=.69*blob((abs(p.xz)-vec2(2.02,.17))*vec2(3.5,3.));
        floorAO-=.75*blob((p.xz-vec2(0.,1.89))*vec2(1.54,3.3));
        floorAO-=.84*blob((p.xz-vec2(0.,-1.68))*vec2(1.06,2.7));
    }
    if(!cabinet && abs(p.y-.722)<.002 && N.y>.95){
        // Transform the table into cabinet space so contact stays under
        // both feet as the set rotates. No extra textures or shadow pass.
        float c=cos(spin),s=sin(spin);
        vec2 local=mat2(c,s,-s,c)*(p.xz-vec2(0.,-1.59));
        vec2 q=abs(local-vec2(0.,feet.y));
        vec2 foot=max(abs(q-vec2(feet.x,0.))-feet.zw,vec2(0.));
        vec2 body=max(q-vec2(feet.x+feet.z,feet.w),vec2(0.));
        floorAO*=(1.-.76*blob(body*11.))*(1.-.94*blob(foot*90.));
    }
    if(m==32&&p.z< -2.49){
        vec2 border=abs(vec2(p.x,p.y-2.411))-vec2(.894,.491);
        floorAO*=1.-.82*exp(-25.*length(max(border,vec2(0.))));
        floorAO*=1.-.64*blob((vec2(abs(p.x),p.y)-vec2(1.11,1.04))*vec2(4.5,3.));
        floorAO*=1.-.71*blob((vec2(p.x,p.y)-vec2(0.,.70))*vec2(1.,2.5));
    }
    if(m==17||m==24)floorAO*=.57+.43*smoothstep(.1,.79,p.y);
    if(m==17&&abs(N.y)<.05)floorAO*=.67+.33*smoothstep(0.,.17,abs(p.y-.679));
    vec3 l=light(vec3(-1.25,2.21,-2.03),N,V,35.)+light(vec3(1.25,2.21,-2.03),N,V,35.)*.64
          +light(vec3(-.81,2.36,.11),N,V,56.)*2.3+light(vec3(-1.68,1.32,1.83),N,V,48.)*.84;
    vec3 bounce=vec3(.047,.059,.092)+lamp.w*vec3(.14,.127,.106);
    vec3 incident=bounce+lamp.w*(.21+tint)*l.x*1.35;
    if(led&&hasPicture&&!cabinet){
        vec2 q=vec2(p.x*.56+.5,1.-(p.y-.715)*1.21);
        vec2 edge=clamp(q,.04,.96);
        vec3 lightColor=textureLod(decoder,edge,0.).rgb;
        float falloff=blob((q-edge)*4.)*blob(vec2(p.z+2.,0.)*2.4);
        incident+=3.7*lightColor*lightColor*falloff;
    }
    vec3 linear=a*a*incident*max(.07,floorAO)+shine*l.y*lamp.w*tint+emission;
    color=vec4(sqrt(linear/(1.+.37*linear)),1.);
}
