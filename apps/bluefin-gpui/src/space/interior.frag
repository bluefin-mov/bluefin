#version 300 es
precision highp float;
in vec3 p,n,base;
in vec2 uv;
flat in int m;
uniform vec3 eye;
uniform sampler2D atlas, printTex, decoder, recordArt, chassis, interiorMap, lightmap, timber,hardware;
uniform highp int finishId;
uniform sampler2D transferMap,waterfront,stillLife;
flat in vec3 cell0,cell1,cell2,cell3,cell4,cell5;
in float distanceScale;
uniform vec4 lamp, feet,aperture;
uniform float time, amplitude, spin;
uniform bool composite, auditorium, cabinet, hasPicture, led, lines, curved;
out vec4 color;
in vec3 edgeLight;

float noise(vec2 v){
    vec3 a=fract(vec3(v.xyx)*vec3(.1031,.103,.0973));
    a+=dot(a,a.yzx+33.33);
    return fract((a.x+a.y)*a.z);
}
float pattern(vec2 v){
    vec2 i=floor(v),f=fract(v); f=f*f*(3.-2.*f);
    return mix(mix(noise(i),noise(i+vec2(1.,0.)),f.x),mix(noise(i+vec2(0.,1.)),noise(i+1.),f.x),f.y);
}
// Eight light transport charts per furnished room. R is hemispherical
// visibility, G the ceiling softbox and B the paired wall lights.
vec3 exposureAt(int surface,vec2 st){
    vec2 tile=vec2(float(surface%4),float(surface/4 + finishId*2));
    return texture(lightmap,(tile+clamp(st,.006,.994))/vec2(4.,8.)).rgb;
}
vec3 board(vec2 st,inout vec3 N,inout float shine){
    vec2 tile=.003+.994*fract(st*vec2(.65,1.26));
    vec2 uv0=tile/vec2(1.,3.);
    vec2 dx=dFdx(st)*vec2(.65,.42),dy=dFdy(st)*vec2(.65,.42);
    vec3 albedo=textureGrad(timber,uv0,dx,dy).rgb;
    vec2 slope=textureGrad(timber,uv0+vec2(0.,1./3.),dx,dy).xy*2.-1.;
    float roughness=textureGrad(timber,uv0+vec2(0.,2./3.),dx,dy).r;
    vec3 tangent=abs(N.x)>.7?vec3(0,0,1):vec3(1,0,0);
    N=normalize(N+.68*(slope.x*tangent+slope.y*cross(N,tangent)));
    shine=.19*(1.-roughness)+.016;
    return mix(vec3(.76),albedo*vec3(2.8,3.7,4.3),.65);
}
float blob(vec2 q){return 1./(1.+dot(q,q));}
vec3 light(vec3 at,vec3 N,vec3 V,float gloss){
    vec3 d=at-p;
    vec3 L=normalize(d);
    float soft=.11+max(0.,dot(N,L));
    float specular=pow(max(0.,dot(N,normalize(L+V))),gloss);
    return vec3(soft,specular,1.)/(.42+dot(d,d));
}
// The panorama is 1774 x 887. These masks stay registered to the room
// when the camera rotates. The glazing is self-luminous, with cutouts
// for the reading lamp, the table and the foreground plant.
float footprint(vec2 p,vec2 centre,vec2 r){
    vec2 q=(p-centre)/r;
    return dot(q,q);
}
bool pane(vec2 p) {
    bool west=p.x>167. && p.x<441. && p.y>235.+(p.x-166.)*.292 && p.y<559.-(p.x-166.)*.105;

    if(!west) {
        return false;
    }
    if ((p.x>242. && p.x<262.) || (p.x>325. && p.x<345.) || (p.x>390. && p.x<407.)) {return false;}
    bool shade=footprint(p,vec2(313.,432.),vec2(29.,25.))<1. && p.y<438.;
    bool stem=abs(p.x-313.)<2.8 && p.y>430. && p.y<520.;
    bool table=footprint(p,vec2(316.,534.),vec2(53.,9.))<1. || (p.y>504. && p.y<540. && p.x>285. && p.x<346.);
    bool foliage=p.x<244. && p.y>393.+(p.x-194.)*.14 && p.y<467.;
    bool planter=p.x<260. && (p.y>511. || (abs(p.x-201.)<13. && p.y>455.));
    return !(shade || stem || table || planter || foliage);
}
float pool(vec2 p,vec2 centre,vec2 r){
    float q=1.+footprint(p,centre,r);
    return 1./(q*q);
}
// In the seat projection a light can strike an object on the table,
// the polished stone below it, or the console behind it. Separate these
// layers before adding the reflected image and the grazing strip light.
float softOval(vec2 p,vec2 centre,vec2 r) {
    return 1.-smoothstep(.77,1.12,footprint(p,centre,r));
}
vec3 cutGlass(vec2 p) {
    float vase=softOval(p,vec2(841.,622.),vec2(23.,27.));
    float tumbler=(1.-smoothstep(16.,19.,abs(p.x-894.)))*(1.-smoothstep(17.,21.,abs(p.y-658.)));
    float neck=(1.-smoothstep(10.,14.,abs(p.x-999.)))*(1.-smoothstep(13.,17.,abs(p.y-589.)));
    float body=(1.-smoothstep(20.,26.,abs(p.x-999.)))*(1.-smoothstep(21.,26.,abs(p.y-625.)));
    return vec3(vase,tumbler,max(neck,body));
}
float petals(vec2 p) {
    float peach=softOval(p,vec2(811.,584.),vec2(31.,31.));
    float ivory=softOval(p,vec2(856.,558.),vec2(37.,24.));
    float pink=softOval(p,vec2(905.,581.),vec2(19.,23.));
    return max(max(peach,ivory),max(pink,softOval(p,vec2(841.,585.),vec2(36.,22.))));
}
vec3 highlights(vec2 detail,vec2 p,vec3 photo,vec3 left,vec3 right,vec3 glass,float bloom) {
    // Retain the cut facets and petal veins from the photograph. Derive
    // the local slope in texture space so glints track the object on zoom.
    float dx=textureLod(stillLife,detail+vec2(.00064,0.),0.).g-textureLod(stillLife,detail-vec2(.00064,0.),0.).g;
    float dy=textureLod(stillLife,detail+vec2(0.,.00119),0.).g-textureLod(stillLife,detail-vec2(0.,.00119),0.).g;
    float slope=clamp(length(vec2(dx,dy))*2.27,0.,1.);
    float axis=dot(glass,(vec3(p.x)-vec3(841.,895.,1001.))/vec3(21.,18.,24.));
    float rim=pow(min(1.,abs(axis)),4.);
    float facing=clamp(.5+.39*axis+dx*.71,.025,.975);
    vec3 source=mix(left,right,facing);
    float shine=smoothstep(.12,.77,photo.g);
    float crystal=max(max(glass.x,glass.y),glass.z);
    float facet=shine*(.113+.37*slope)+slope*slope*.061;
    float thickness=smoothstep(.16,.52,photo.r);
    float fresnel=.041+.62*rim*rim;
    vec3 transmission=vec3(.95,.89,.78)*(.007+.036*thickness)*(.43+fresnel);
    vec3 glint=source*(vec3(facet*(.47+.46*fresnel))+transmission)*crystal;
    // Thin petals scatter transmitted light, with the brightest response
    // at their edges. The opaque centre stays shaded.
    vec3 scatter=mix(left,right,clamp(.46+(p.x-840.)*.004+dx*.89,.16,.84));
    vec3 paper=photo*photo*(.096+.121*thickness)+photo*(.018+.040*slope);
    return glint+scatter*paper*bloom;
}
vec3 fixtures(vec2 p,vec3 photo,float level,vec3 balance){
    // Pools from the standing lamps, the votives and the ceiling cans.
    // Preserve the baked contact shadows and falloff in the materials.
    float left=pool(p,vec2(313.,469.),vec2(64.,90.));
    float right=pool(p,vec2(1460.,516.),vec2(115.,84.));
    float candle=pool(p,vec2(1050.,630.),vec2(108.,47.));
    float wash=pool(p,vec2(754.,319.),vec2(143.,221.))+pool(p,vec2(1020.,319.),vec2(143.,221.));
    float table=pool(p,vec2(877.,615.),vec2(350.,112.));
    float direct=0.;
    if(p.y<255.){
        float a=abs(p.x-887.);
        direct=pool(vec2(a,p.y),vec2(141.,186.),vec2(19.,12.))
            +pool(vec2(a,p.y),vec2(500.,199.),vec2(22.,14.))
            +pool(vec2(a,p.y),vec2(860.,106.),vec2(31.,16.));
    }
    float bulbs=direct+pool(p,vec2(313.,431.),vec2(33.,6.))
        +pool(p,vec2(1460.,486.),vec2(40.,7.))+pool(p,vec2(1049.,619.),vec2(21.,19.))
        +pool(p,vec2(299.,526.),vec2(12.,13.));
    float local=left+right+candle;
    vec3 diffuse=photo*photo;
    vec3 cold=vec3(.36,.58,.96)*(.009+.043*pool(p,vec2(347.,569.),vec2(205.,91.)));
    vec3 residual=min(diffuse,vec3(.105))*cold*(1.-smoothstep(.02,.4,bulbs));
    vec3 warm=mix(vec3(1.,.92,.82),balance,vec3(.38));
    float bounce=1.38+.79*wash+.99*local+.67*table;
    vec3 glow=vec3(1.,.63,.31)*(.028*local+(.043+diffuse.r*2.8)*bulbs);
    return residual+level*(diffuse*warm*bounce+glow);
}
void main(){
    vec3 N=normalize(n);
    vec3 V=normalize(eye-p);
    vec3 a=base;
    vec3 emission=vec3(0.);
    vec3 tint=lamp.rgb*lamp.rgb;
    float shine=.026;
    float pitch=length(vec2(dFdx(uv.y/distanceScale),dFdy(uv.y/distanceScale)));
    if(m==53){
        vec3 view=textureLod(waterfront,uv,0.).rgb;
        // High transmission head-on and increasing Fresnel loss at grazing angles.
        float mu=clamp(max(abs(V.x),abs(V.z))*.86+.14,0.,1.);
        float f=.044+.956*pow(1.-mu,5.);
        vec3 skyline=view*vec3(.81,.868,.927)*(1.-f*.64);
        color=vec4(skyline+f*vec3(.018,.026,.04),1.);return;
    }
    if(m==52){
        vec2 roomUV=uv/distanceScale;
        vec3 photo=textureLod(interiorMap,roomUV,0.).rgb;
        float seam=min(roomUV.x,1.-roomUV.x);
        if(seam<.022){photo=mix(photo,textureLod(interiorMap,vec2(1.-roomUV.x,roomUV.y),0.).rgb,.5*(1.-smoothstep(0.,.022,seam)));}
        vec3 ray=p-eye;
        float contact=1.;
        if(ray.y<-.001 && feet.x>0.){
            vec2 floorHit=eye.xz+ray.xz*((.722-eye.y)/ray.y)-vec2(0.,-1.59);
            float c=cos(spin);float s=sin(spin);
            vec2 pos=abs(mat2(vec2(c,s),vec2(-s,c))*floorHit-vec2(0.,feet.y));
            vec2 toe=max(vec2(abs(pos.x-feet.x)-feet.z,pos.y-feet.w),vec2(0.));
            vec2 hull=max(pos-vec2(feet.x+feet.z,feet.w),vec2(0.));
            contact=(1.-.68*blob(hull*12.))*(1.-.92*blob(toe*74.));
        }
        vec3 energy=(.028+1.55*lamp.w)*mix(vec3(1.),lamp.rgb,vec3(.41));
        vec3 room=photo*photo*contact*energy;
        // Relight the inlaid strips and their existing indirect spill.
        // The side masks isolate the photographed teal and magenta light
        // from the grooves, cones and wood. The ledge faces the bottom edge.
        if(finishId==10){
            vec2 pixel=roomUV*vec2(1774.,887.);
            // Seven glazed bays wrap behind the seat. Resolve the frame
            // in the tangent plane of each bay, continuous across +/- pi.
            if(ray.z>-.031*abs(ray.x) && textureSize(waterfront,0).x>1){
                float angle=atan(ray.x,ray.z);
                float bay=fract(angle/.44+.5)-.5;
                float height=ray.y/(length(ray.xz)*cos(.44*bay));
                float jamb=min(1.54-abs(angle),(.5-abs(bay))*.44);
                float gap=min(jamb,min(.437-height,.428+height));
                if(gap>.011) {discard;}
                if(height<.534 && height>-.514) {
                    float glint=exp(-abs(gap-.006)*640.)+.6*exp(-abs(gap+.011)*280.);
                    float bevel=.012+.017*smoothstep(.0,.01,gap);
                    vec3 metal=vec3(.63,.77,.94)*(bevel+glint*.072);
                    vec3 cove=exp(-abs(height-.493)*236.)*lamp.w*vec3(.86,.461,.193);
                    color=vec4(metal*(.63+lamp.w)+cove,1.);return;
                }
                if(height<=-.514){
                    vec2 seat=vec2(.5+angle*.159,.849+.147*smoothstep(.56,2.8,-height));
                    vec3 cloth=textureLod(interiorMap,seat,0.).rgb;
                    photo=mix(photo,cloth,1.-smoothstep(.74,1.52,abs(angle)));
                }
            }
            if(pane(pixel) && !(pixel.x<287. && pixel.y>352. && photo.g>photo.b+.023 && photo.g>photo.r+.017)){
                if(textureSize(waterfront,0).x>1){discard;}
                color=vec4(photo,1.);return;
            }
            float visibility=1.;
            // Project one continuous, higher-resolution material over the
            // table, bouquet, reflected stems, contact shadows and carpet.
            // The reference view looks down 0.55556 radians from the seat.
            float depth=-.5274154*ray.y-.8496076*ray.z;
            vec2 detail=.5+vec2(.7858782*ray.x,1.4647192*(.5274154*ray.z-.8496076*ray.y))/max(.001,depth);
            vec2 bounds=abs(detail-vec2(.5,.482));
            float feather=(1.-smoothstep(.374,.494,bounds.x))*(1.-smoothstep(.282,.358,bounds.y));
            if(depth>.001 && feather>.001 && textureSize(stillLife,0).x>1){
                float stepSize=clamp(pitch*1.23,.00016,.0042);
                vec2 du=vec2(.29,.17)*stepSize;
                vec2 dv=vec2(-.09,.54)*stepSize;
                vec3 still=.25*(textureLod(stillLife,detail+du,0.).rgb+textureLod(stillLife,detail-du,0.).rgb
                     +textureLod(stillLife,detail+dv,0.).rgb+textureLod(stillLife,detail-dv,0.).rgb);
                visibility=.25*(textureLod(stillLife,detail+du,0.).a+textureLod(stillLife,detail-du,0.).a
                    +textureLod(stillLife,detail+dv,0.).a+textureLod(stillLife,detail-dv,0.).a);
                photo=mix(photo,still*vec3(.962,.997,1.046),feather);
            }
            room=fixtures(pixel,photo,lamp.w,lamp.rgb);
            if(hasPicture){
                vec2 coord=vec2(roomUV.x,clamp(roomUV.y*.5,.001,.499));
                vec3 high=textureLod(transferMap,coord,0.).rgb;
                vec3 low=textureLod(transferMap,coord+vec2(0.,.5),0.).rgb;
                float factor=1.702*1.702/max(.001,-aperture.x*aperture.y*1.67*.94);
                vec3 incident=(mat3(cell0,cell1,cell2)*(high*high)
                               +mat3(cell3,cell4,cell5)*(low*low))*(factor/3.);
                vec3 reflectance=min(vec3(.81),.013+.058*base+photo*.28+photo*photo*1.88);
                room+=incident*reflectance*1.76;
                // Intersect the reflected eye ray with the panel. Evaluate
                // the slab analytically to keep its highlight continuous
                // across silhouettes and grazing triangles.
                if(pixel.y>529. && pixel.y<708. && abs(pixel.x-887.)<241.){
                    vec3 glass=cutGlass(pixel);
                    float bloom=petals(pixel);
                    float crystal=max(glass.x,max(glass.y,glass.z));
                    float coaster=softOval(pixel,vec2(894.,677.),vec2(26.,8.));
                    float tray=softOval(pixel,vec2(1014.,642.),vec2(84.,23.));
                    float books=softOval(pixel,vec2(760.,643.),vec2(87.,38.));
                    float wax=softOval(pixel,vec2(1049.,628.),vec2(21.,24.));
                    float bare=1.-max(max(crystal,bloom),max(max(coaster,tray),max(books,wax)));
                    vec3 left=(cell0*.39+cell3*.38+cell1*.13+cell4*.1)*factor;
                    vec3 right=(cell2*.39+cell5*.38+cell1*.13+cell4*.1)*factor;
                    if(max(bloom,crystal)>.001){
                        room+=highlights(detail,pixel,photo,left,right,glass,bloom*(1.-visibility));
                    }
                    // Short pools of transmitted colour at the three contact
                    // points. A small displaced reflection falls on the stone.
                    float caustic=.064*pool(pixel,vec2(846.,645.),vec2(24.,4.))
                        +.15*pool(pixel,vec2(894.,677.),vec2(16.,3.))
                        +.128*pool(pixel,vec2(997.,650.),vec2(26.,4.));
                    vec3 light=mix(left,right,clamp((pixel.x-757.)/300.,0.,1.));
                    room+=light*caustic*vec3(1.,.79,.53)*(.17+photo.r);
                    // Warm, short secondary reflections are attenuated on
                    // the stone and partly hidden by the base of each object.
                    float mirrored=.035*pool(pixel,vec2(845.,656.),vec2(26.,15.))
                        +.029*pool(pixel,vec2(895.,687.),vec2(19.,11.))
                        +.018*pool(pixel,vec2(996.,665.),vec2(27.,13.));
                    room+=light*mirrored*photo.g*2.7;
                    float marble=bare*(1.-smoothstep(.91,1.03,footprint(pixel,vec2(887.,651.),vec2(233.,51.))));
                    if(marble>.001 && ray.y<-.01){
                        vec3 samplePoint=eye+ray*((.731-eye.y)/ray.y);
                        vec3 reflected=vec3(ray.x,-ray.y,ray.z);
                        float t=(samplePoint.z+1.572)/max(.001,-reflected.z);
                        vec3 pos=samplePoint+reflected*t-vec3(0.,1.278,-1.572);
                        vec2 st=.5+pos.xy*aperture.xy/1.702;
                        vec2 r=abs(st-.5);
                        float lobe=(1.-smoothstep(.33,.62,max(r.x,r.y)))*marble;
                        if(lobe>.001){
                            vec2 dx=vec2(.038,.017);
                            vec2 dy=vec2(.013,-.057);
                            vec3 c=.25*(textureLod(decoder,st-dx,0.).rgb+textureLod(decoder,st+dx,0.).rgb+textureLod(decoder,st-dy,0.).rgb+textureLod(decoder,st+dy,0.).rgb);
                            float fresnel=.045+.955*pow(1.-abs(V.y),5.);
                            float shadow=1.-.79*pool(pixel,vec2(842.,659.),vec2(35.,19.))
                                -.58*pool(pixel,vec2(891.,682.),vec2(25.,12.));
                            room+=c*c*lobe*fresnel*(.24+photo.g*.85)*max(.08,shadow);
                        }
                    }
                }
            }
            float panel=abs(roomUV.x-.5);
            float overhead=1.-smoothstep(.235,.324,roomUV.y);
            float side=smoothstep(.136,.174,panel)*(1.-smoothstep(.32,.395,panel)*(1.-overhead));
            float chroma=roomUV.x<.5?min(photo.g,photo.b)-photo.r:min(photo.b,photo.r)-photo.g;
            float luminous=side*smoothstep(.012,.105,chroma);
            float trim=(1.-smoothstep(.134,.157,panel))*visibility;
            float consoleGlow=trim*exp(-abs(roomUV.y-.590)*51.);
            float cove=side*exp(-abs(roomUV.y-.251-(panel-.15)*.54)*15.);
            float wallGlow=side*exp(-abs(panel-.208)*31.)*(1.-smoothstep(.59,.72,roomUV.y))*smoothstep(.16,.32,roomUV.y);
            float floorStrip=trim*exp(-abs(roomUV.y-.644)*172.);
            float reflection=trim*exp(-abs(roomUV.y-.66)*42.)*smoothstep(.035,.19,photo.r);
            float mask=max(luminous,consoleGlow);
            float value=max(photo.r,max(photo.g,photo.b));
            room=mix(room,vec3(.003+.045*value*value)*energy,mask);
            float strength=mask*value*value*1.35+.051*cove+.028*wallGlow+.14*consoleGlow+.18*floorStrip+.067*reflection;
            if(led && strength>.001){
                room+=strength*(hasPicture?edgeLight:lamp.rgb*lamp.w*.4);
            }
        }
        if(ray.z<-.001 && led && aperture.x>0. && abs(spin)<.14){
            vec2 st=ray.xy/(-ray.z)*aperture.xy+aperture.zw;
            vec2 edge=clamp(st,vec2(0.),vec2(1.));
            float ratio=-aperture.y/aperture.x;
            float distance=length((st-edge)*vec2(ratio,1.));
            // Lambertian diffuse reflection of a finite strip just behind the bezel.
            float falloff=1./(1.+107.*distance*distance);
            if(finishId==10){
                // The plaster ends at the wooden reveals, cove and credenza.
                vec2 limits=abs(roomUV-vec2(.5,.42));
                float plaster=(1.-smoothstep(.14,.158,limits.x))*(1.-smoothstep(.151,.178,limits.y));
                falloff*=plaster;
                room*=1.-.45*exp(-distance*49.)*plaster;
            }else if(finishId==8){
                falloff*=(1.-smoothstep(.106,.14,abs(roomUV.x-.5)))*(1.-smoothstep(.568,.597,roomUV.y));
            }
            if(distance<.47 && distance>.0 && falloff>.0001){
                if(hasPicture){
                    vec3 spill=edgeLight;
                    room+=spill*falloff*(.38+photo*.42)*(1.-smoothstep(.27,.47,distance));
                }else if(composite){
                    float through=.62*falloff*(1.-smoothstep(.12,.28,distance));
                    color=vec4(sqrt(room)*(1.-through*.48),1.-through);return;
                }
            }
        }
        color=vec4(sqrt(room/(1.+room*.2)),1.);return;
    }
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
        a*=board(st,N,shine);
        if(m==25){float joint=abs(fract(st.y*6.)-.5);a*=1.-.4*smoothstep(.475,.5,joint);}

    }
    if(m==32){
        float u=p.x+p.z;
        a*=.97+.044*pattern(vec2(u,p.y)*24.)+.035*noise(floor(vec2(u,p.y)*380.));
        if(base.r>base.g+.1){
            a*=board(vec2(p.y,u),N,shine);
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
    if(m==36){
        float grazing=pow(1.-abs(dot(V,N)),3.);
        a*=.83+.26*noise(floor(p.xy*420.));
        a+=vec3(.19,.052,.025)*grazing;
        shine=.012;
    }
    if(m==37) emission=base*vec3(1.,.75,.36)*(.18+3.8*lamp.w);
    if(m==38) {shine=.36;a*=.94+.06*noise(floor(uv*450.));}
    if(m==39) emission=a*(.23+lamp.w*1.9);
    if(m>=40&&m<52){
        int tile=m-40;
        a=texture(hardware,(vec2(float(tile%3),float(tile/3))+clamp(uv,.004,.996))/vec2(3.,4.)).rgb;
        emission=a*a*(.18+lamp.w*.55);shine=.12;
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
        if(composite){
            float glint=.07*lamp.w*exp(-dot(hl,hl));
            color=vec4(glint*lamp.rgb,1.-shade+glint);
            return;
        }
        color=vec4(signal*shade+.07*lamp.rgb*lamp.w*exp(-dot(hl,hl)),1.);return;
    }
    // Reuse the fixed camera's material references on the room geometry.
    // The console lip, work surface and front panels meet in world space.
    vec3 baked=vec3(1.);
    if(finishId>=0&&!cabinet&&!auditorium){
        if(m==25||m==18) baked=exposureAt(0,p.xz/vec2(6.,5.)+.5);
        else if(p.y>3.189 && N.y<-.9) baked=exposureAt(1,p.xz/vec2(6.,5.)+.5);
        else if(m==32){
            if(abs(N.z)>.95)baked=exposureAt(p.z<0.?2:3,vec2(p.x/6.+.5,p.y/3.2));
            else baked=exposureAt(p.x<0.?4:5,vec2(p.z/5.+.5,p.y/3.2));
        }
        else if(m==17&&abs(p.y-.722)<.002&&N.y>.95&&abs(p.x)<1.42&&p.z<0.)
            baked=exposureAt(6,vec2(p.x/2.83+.5,(p.z+2.28)/1.38));
        else if(p.y<.72 && abs(p.x)<1.42 && abs(p.z+.925)<.06)
            baked=exposureAt(7,vec2(p.x/2.83+.5,p.y/.72));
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
            a=texture(interiorMap,st).rgb*1.29;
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
    // Localised soft light pools, a broad neutral key and low indirect fill.
    vec3 side=light(vec3(-1.25,2.21,-2.03),N,V,38.)+light(vec3(1.25,2.21,-2.03),N,V,38.)*.82;
    vec3 key=light(vec3(-.76,2.9,.56),N,V,54.)*3.1;
    vec3 l=side*mix(.09,1.,baked.b)+key*mix(.055,1.,baked.g)+light(vec3(-1.68,1.32,1.83),N,V,48.)*.75;
    vec3 bounce=vec3(.031,.04,.065)+lamp.w*vec3(.17,.13,.095);
    vec3 incident=bounce+lamp.w*(.22+tint)*l.x*1.44;
    floorAO*=.15+.85*baked.r*baked.r;
    if(!auditorium){
        // Amber sconce pools on plaster and a sheen along polished edges.
        vec2 offset=vec2(abs(p.x)-1.25,p.y-2.14);
        float pool=blob(offset*vec2(3.,2.))*smoothstep(1.76,2.49,-p.z);
        incident+=tint*lamp.w*pool*2.8;
        float rim=pow(1.-clamp(abs(dot(V,N)),0.,1.),4.);
        incident+=shine*rim*lamp.w*vec3(.8,.61,.43);
    }else{
        float lampDistance=abs(fract((p.z+1.98)/1.02+.5)-.5);
        float glow=blob(vec2(lampDistance*5.,(p.y-1.78)*1.8))*smoothstep(2.24,2.97,abs(p.x));
        float curtain=blob(vec2((abs(p.x)-2.42)*4.,(p.y-.26)*1.18))*smoothstep(1.88,2.16,-p.z);
        float cove=blob(vec2((p.y-3.08)*12.,0.));
        incident=vec3(.055,.048,.06)+lamp.w*vec3(.30,.19,.15)*(.42+.8*max(0.,N.y));
        incident+=tint*(.05+lamp.w)*(glow*1.3+curtain*2.2+cove*1.5);
        if(hasPicture && m==36){
            vec3 reflected=textureLod(decoder,vec2(clamp(p.x*.2+.5,.0,1.),.76),0.).rgb;
            incident+=reflected*reflected*(.26+.48*max(0.,N.y-N.z));
        }
    }
    if(auditorium && finishId==4 && !cabinet && p.z<.45 && (p.z< -2.06 || p.y>2.85 || abs(p.x)>2.88)){
        // Reproject the offline camera into stationary world coordinates.
        vec2 uv0=vec2(.5)+vec2(p.x,(1.54-p.y)/2.25)*(.479/max(.01,.48-p.z));
        float frame=(1.-smoothstep(.47,.507,abs(uv0.x-.5)))*(1.-smoothstep(.47,.5,abs(uv0.y-.5)));
        vec3 film=texture(interiorMap,uv0).rgb;
        float mask=frame*(1.-smoothstep(.579,.6,uv0.y));
        vec3 lit=film*film*(.08+lamp.w*vec3(1.56,1.46,1.35))*(.75+.45*lamp.rgb);
        a*=1.-mask*.74;
        emission+=lit*mask;
    }
    if(led&&hasPicture&&!cabinet){
        vec2 q=auditorium?vec2(p.x/4.4+.5,.5-(p.y-1.54)/2.2):vec2(p.x*.56+.5,1.-(p.y-.715)*1.21);
        vec2 edge=clamp(q,.04,.96);
        vec3 lightColor=textureLod(decoder,edge,0.).rgb;
        float falloff=blob((q-edge)*4.)*blob(vec2(p.z+2.,0.)*2.4);
        incident+=3.7*lightColor*lightColor*falloff;
    }
    float occlusion=max(.035,floorAO);
    vec3 linear=(a*a*incident+shine*l.y*lamp.w*tint)*occlusion+emission;
    color=vec4(sqrt(linear/(1.+.37*linear)),1.);
}
