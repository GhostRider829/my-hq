/* Moving ASCII behind the page. Each frame: march a 3D shape at 2x3 samples per character,
   pick the character whose own shape fits those six samples best, then draw it from a glyph sheet.
   Shape matching follows Alex Harri, "ASCII characters are not pixels" (MIT, github.com/alexharri/website).
   The one-function-per-cell idea is from play.core by Andreas Gysin. Distance functions after Inigo Quilez. */
(function () {
  "use strict";
  const hosts = [...document.querySelectorAll("[data-ascii]")];
  const sheet = document.createElement("canvas");
  const gl = sheet.getContext("webgl2", { alpha: true, premultipliedAlpha: true, antialias: false, powerPreference: "low-power" });
  const btn = document.getElementById("motion");
  if (!gl || !hosts.length) { if (btn) btn.hidden = true; return; }

  const CHARS = " " + Array.from({ length: 94 }, (_, i) => String.fromCharCode(33 + i)).join("");
  const SHAPES = { folder: 0, bubble: 1, kettlebell: 2, phone: 3, lock: 4, question: 5, install: 6, floppy: 7, none: 8 };
  const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
  const ACCENT = rgb(getComputedStyle(document.documentElement).getPropertyValue("--blue").trim());
  // Four gradient stops, then whether the ground is light (dense means dark) or dark (dense means lit).
  const PAL = {
    paper: [["#f0a63a", "#ff6a1f", "#d81e3c", "#3a0d1c"], 1],
    ink: [["#c01f4e", "#ff4a26", "#ffad33", "#fff3d2"], 0],
    home: [["#c01f4e", "#ff4a26", "#ffad33", "#fff3d2"], 0, "#ffc65c"],                                    // third entry: a brighter accent for the dark first screen
    blue: [["#2fa3cf", "#ff9d3c", "#ffc35c", "#fff3d2"], 0],
    amber: [["#ff5a1c", "#d3261f", "#8a1030", "#2a0c14"], 1],
  };

  const VS = "#version 300 es\nvoid main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,0,1);}";
  const HEAD = "#version 300 es\nprecision highp float;precision highp int;precision highp sampler2D;out vec4 o;\n";

  const SCENE = `
uniform vec2 uCell,uOrg,uAt,uPtr,uSpin,uPage;uniform float uH,uSize,uT,uMix,uLight,uField,uFlip,uBand;uniform vec4 uQ[5];uniform int uZero;uniform sampler2D uI0,uI1;
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
float box(vec3 p,vec3 b,float r){vec3 q=abs(p)-b+r;return length(max(q,0.))+min(max(q.x,max(q.y,q.z)),0.)-r;}
float box2(vec2 p,vec2 b,float r){vec2 q=abs(p)-b+r;return length(max(q,0.))+min(max(q.x,q.y),0.)-r;}
float cap(vec3 p,vec3 a,vec3 b,float r){vec3 u=p-a,v=b-a;return length(u-v*clamp(dot(u,v)/dot(v,v),0.,1.))-r;}
float smin(float a,float b,float k){float h=max(k-abs(a-b),0.)/k;return min(a,b)-h*h*k*.25;}
float ext(float d,float z,float h){vec2 w=vec2(d,abs(z)-h);return min(max(w.x,w.y),0.)+length(max(w,0.));}
float tri(vec2 p,vec2 a,vec2 b,vec2 c){vec2 e0=b-a,e1=c-b,e2=a-c,v0=p-a,v1=p-b,v2=p-c;
  vec2 q0=v0-e0*clamp(dot(v0,e0)/dot(e0,e0),0.,1.),q1=v1-e1*clamp(dot(v1,e1)/dot(e1,e1),0.,1.),q2=v2-e2*clamp(dot(v2,e2)/dot(e2,e2),0.,1.);
  float s=sign(e0.x*e2.y-e0.y*e2.x);vec2 d=min(min(vec2(dot(q0,q0),s*(v0.x*e0.y-v0.y*e0.x)),vec2(dot(q1,q1),s*(v1.x*e1.y-v1.y*e1.x))),vec2(dot(q2,q2),s*(v2.x*e2.y-v2.y*e2.x)));
  return -sqrt(d.x)*sign(d.y);}
float map(vec3 p){
#if K==0
  {float d=box(p-vec3(0,0,-.16),vec3(1.,.7,.05),.04);
    d=min(d,box(p-vec3(-.56,.76,-.16),vec3(.4,.14,.05),.04));
    d=min(d,box(p-vec3(.06,.16,-.03),vec3(.84,.66,.025),.02));
    vec3 q=p-vec3(0,-.68,.02);q.yz=rot(.3)*q.yz;return min(d,box(q-vec3(0,.56,0),vec3(1.,.56,.05),.04));}
#endif
#if K==1
  {float d=ext(box2(p.xy-vec2(0,.14),vec2(1.,.64),.36),p.z,.15)-.04;
    d=min(d,ext(tri(p.xy,vec2(-.62,-.35),vec2(-.05,-.35),vec2(-.66,-.88)),p.z,.13)-.03);
    vec3 q=p-vec3(0,.14,0);q.x=abs(abs(q.x)-.23)-.23;q.x=p.x-clamp(round(p.x/.46),-1.,1.)*.46;
    return max(d,-(length(vec3(q.xy,abs(p.z)-.22))-.16));}
#endif
#if K==2
  {vec3 q=p-vec3(0,-.3,0);float d=max(length(q)-.66,-q.y-.56);
    float l=box2(p.xy-vec2(0,.42),vec2(.42,.4),.26);return smin(d,length(vec2(l,p.z))-.115,.14);}
#endif
#if K==3
  {float d=ext(box2(p.xy,vec2(.52,1.02),.16),p.z,.06)-.03;d=max(d,-box(p-vec3(0,0,.12),vec3(.46,.94,.06),.04));
    d=min(d,box(p-vec3(0,.86,.08),vec3(.14,.035,.03),.03));
    d=min(d,box(p-vec3(0,-.84,.07),vec3(.2,.022,.04),.02));
    vec3 q=p-vec3(0,.02,.07);q.x-=clamp(round(q.x/.29),-1.,1.)*.29;q.y-=clamp(round((q.y-.145)/.29),-2.,1.)*.29+.145;return min(d,box(q,vec3(.095,.095,.05),.04));}
#endif
#if K==4
  {float d=box(p-vec3(0,-.34,0),vec3(.72,.56,.24),.1);
    float l=box2(p.xy-vec2(0,.2),vec2(.44,.62),.44);d=min(d,length(vec2(l,p.z))-.12);
    float h=min(length(p.xy-vec2(0,-.24))-.13,box2(p.xy-vec2(0,-.46),vec2(.055,.2),.02));
    return max(d,-max(h,.12-abs(p.z)));}
#endif
#if K==5
  {vec2 q=p.xy-vec2(0,.44);float r=.42,d;
    if(q.x<0.&&q.y<0.)d=min(length(q-vec2(-r,0)),length(q-vec2(0,-r)));else d=abs(length(q)-r);
    d=min(d,length(p.xy-vec2(0,clamp(p.y,-.34,.02))));d=length(vec2(d,p.z))-.17;return min(d,length(p-vec3(0,-.82,0))-.2);}
#endif
#if K==6
  {float d=box(p-vec3(0,.52,0),vec3(.2,.5,.2),.04);
    d=min(d,ext(tri(p.xy,vec2(-.56,.12),vec2(.56,.12),vec2(0,-.5)),p.z,.18)-.03);
    d=min(d,box(p-vec3(0,-.84,0),vec3(.98,.12,.3),.05));vec3 q=p;q.x=abs(q.x);return min(d,box(q-vec3(.87,-.58,0),vec3(.11,.36,.3),.05));}
#endif
#if K==7
  {float d=ext(max(box2(p.xy,vec2(.88),.05),(p.x+p.y-1.55)*.707),p.z,.08)-.02;
    d=max(d,-box(p-vec3(0,-.42,.12),vec3(.62,.4,.06),.02));
    vec3 q=p-vec3(0,-.42,.08);q.y-=clamp(round(q.y/.22),-1.,1.)*.22;d=min(d,box(q,vec3(.48,.045,.03),.02));
    float s=box(p-vec3(-.02,.62,.1),vec3(.46,.27,.05),.02);return min(d,max(s,-box(p-vec3(.18,.62,.14),vec3(.11,.19,.09),.02)));}
#endif
return 9.;}
// 1 where the surface is a contrasting part: dots, screen, keyhole, label.
float part(vec3 p){
#if K==0
  return abs(p.z+.03)<.036&&p.y<.83&&abs(p.x-.06)<.87?(fract(p.y*5.5)>.6&&abs(p.x-.06)<.7?1.:0.):p.z<-.09?.7:0.;
#endif
#if K==1
  return p.z>.0&&length(vec2(p.x-clamp(round(p.x/.46),-1.,1.)*.46,p.y-.14))<.175?1.:0.;
#endif
#if K==2
  return p.y>.3?.75:length(p.xy-vec2(0,-.3))<.27&&p.z>0.?1.:0.;
#endif
#if K==3
  return abs(p.x)<.465&&abs(p.y)<.945&&p.z>.0&&p.z<.088?-1.:uLight>.5?.8:0.;   // -1: leave it nearly blank
#endif
#if K==4
  return p.y>.24?.7:min(length(p.xy-vec2(0,-.24))-.13,box2(p.xy-vec2(0,-.46),vec2(.055,.2),.02))<.012&&p.z>0.?1.:0.;
#endif
#if K==5
  return p.y<-.58?.8:0.;
#endif
#if K==6
  return p.y<-.6||abs(p.x)>.7?.8:0.;
#endif
#if K==7
  return p.z<.03?0.:abs(p.x)<.63&&p.y<-.01?(p.z>.09?0.:1.):abs(p.x+.02)<.47&&p.y>.34?.8:0.;
#endif
return 0.;}
float hash(vec2 p){return fract(sin(dot(p,vec2(41.3,289.1)))*43758.5);}
void main(){
  vec2 px=uOrg+vec2(gl_FragCoord.x,uH-gl_FragCoord.y)*uCell;      // page position, y down
  vec2 c=(px-uAt)/uSize;c.y=-c.y;
  
#if K==9
  {bool wide=uPage.x>uPage.y*2.;vec2 q=px/uPage;float side=wide?floor(q.x*2.):floor(q.y*2.);
    vec2 uv=wide?vec2(fract(q.x*2.),q.y):vec2(q.x,fract(q.y*2.));vec2 s=side<.5?texture(uI0,uv).rg:texture(uI1,uv).rg;
    float in_=smoothstep(.35,.7,s.g),n=hash(floor(gl_FragCoord.xy/vec2(2,3)));
    float v=(.2+.8*pow(s.r,1.15))*in_*step(n,uFlip*1.02);
    float y=q.y,x=px.x/190.;                                     // quiet ridgelines behind the person
    if(in_<.5&&wide)for(int i=0;i<6;i++){float f=float(5-i),k=f/5.;float c0=.55+k*.42-.07*(1.1+sin(x*(1.1+.15*f)+f*2.4+uT*(.2+.05*f))+.5*sin(x*2.7-f*1.7-uT*.25));
      if(y>c0){float dd=y-c0;o=vec4(exp(-dd*16.)*(.22+.3*k)*smoothstep(0.,.3,1.-s.g),.02+.3*k,.6,1);return;}}
    o=vec4(v,clamp(.2+v*.62+.3*(.5-uv.y)+.08*sin(uv.x*5.+uv.y*3.-uT*.6),0.,1.),1,1);return;}
#endif
  float R=length(c),lum=0.,t=0.,al=0.,near=1.;
  if(R<1.62){
    vec3 ro=vec3(c*1.0,3.),rd=normalize(vec3(c*.12,-1));float s=0.,d=0.;bool hit=false;
    mat2 ry=rot(uSpin.x),rx=rot(uSpin.y);
    for(int i=0;i<56;i++){vec3 p=ro+rd*s;p.yz=rx*p.yz;p.xz=ry*p.xz;d=map(p);near=min(near,d);if(d<.004){hit=true;break;}s+=d*.92;if(s>5.)break;}
    if(hit){vec3 p=ro+rd*s;p.yz=rx*p.yz;p.xz=ry*p.xz;vec3 n=vec3(0);float ao=0.;
      for(int i=uZero;i<5;i++){if(i==4)n=normalize(n);vec3 e=i==4?n*.14:(2.*vec3(((i+3)>>1)&1,(i>>1)&1,i&1)-1.)*.004;float m=map(p+e);if(i==4)ao=clamp(m/.14,0.,1.);else n+=e*m;}
      vec3 w=n;w.xz=transpose(ry)*w.xz;w.yz=transpose(rx)*w.yz;
      float df=max(dot(w,normalize(vec3(-.5,.62,.75))),0.);
      float rim=pow(1.-max(w.z,0.),2.2),pt=part(p),lit=df*(.3+.7*ao),blank=step(pt,-.5);pt=max(pt,0.);
      float sweep=.5+.34*c.y-.24*c.x+.14*sin(c.x*2.6+c.y*1.4+uT*.7);
      if(uLight>.5){lum=mix(clamp(.2+.75*pow(1.-lit,1.3)+.35*rim,0.,1.),.66+.34*(1.-lit),pt);t=clamp(mix(.62-.75*sweep+.35*rim+.2*(1.-lit)+(uBand>0.?.3:0.),1.-.2*sweep,pt),0.,1.);}
      else{lum=mix(clamp(.16+.95*pow(lit,1.25)+.3*rim,0.,1.),.12+.2*lit,pt);t=clamp(mix(.16+.62*sweep+.3*lit,.3,pt),0.,1.);}
      lum=mix(lum,.07,blank);lum*=step(uMix,hash(floor(gl_FragCoord.xy/vec2(2,3))));al=1.;}
  }
  if(al<.5){
    float halo=smoothstep(.02,.13,near),v=0.,mark=0.;al=uLight>.5?.62:.85;
    if(uBand>0.){                                               // ridgelines, nearest in front
      float y=(px.y-uBand)/(uPage.y-uBand),x=px.x/190.;
      for(int i=0;i<9;i++){float f=float(8-i),k=f/8.;            // f=8 is the front ridge
        float crest=.36+k*.68-(.05+.11*(1.-k*.4))*(1.1+sin(x*(1.05+.13*f)+f*2.4+uT*(.16+.05*f))+.55*sin(x*2.3-f*1.7-uT*.23)+.25*sin(x*5.1+f*4.+uT*.4));
        float dd=y-crest;if(dd>0.){if(uLight>.5&&(f==6.||uPage.x<700.&&f==4.)&&dd*(uPage.y-uBand)<8.)mark=1.;v=exp(-dd*(13.-5.*k))*(.42+.58*k)*smoothstep(.015,.09,y);t=.1+.75*k-.5*dd+.12*sin(x*.8+uT*.3);break;}}
      vec2 m=(px-uPtr)/150.;v+=.35*exp(-dot(m,m)*2.)*step(.04,v);
      al=uLight>.5?.8:.72;v*=halo*mix(.0,1.,smoothstep(.95,1.75,length(c*vec2(1.,1.08))));
      if(uLight>.5)t=t*.62;if(mark*v>.06){v=.75;al=.9;}
    }else{
      vec2 q=c+.16*vec2(sin(c.y*2.3+uT*.31),cos(c.x*2.1-uT*.27));float g=length(q),an=atan(q.y,q.x);
      float ph=g*13.-uT*1.3+1.3*sin(an*3.+uT*.25)+.7*sin(an*5.-uT*.17);v=smoothstep(.3,1.,sin(ph)*.5+.5);
      float keep=smoothstep(1.12,1.5,R)*(.62+.38*exp(-pow(max(g-1.35,0.)*1.3,2.)));    // rings start clear of the object and run to every edge
      for(int i=0;i<5;i++){vec4 b=uQ[i];if(b.z>0.){float k=b.w<0.?.4:0.;vec2 e=abs(px-b.xy)-vec2(b.z,abs(b.w));float fd=length(max(e,0.));if(b.w<0.)fd=smoothstep(0.,46.,fd);else{fd=smoothstep(18.,130.,fd);fd=smoothstep(0.,.5,fd*1.5-.75*hash(floor(gl_FragCoord.xy/vec2(2,3))));}keep*=mix(k,1.,fd);}}    // calmer behind the words
      mark=step(abs(mod(ph,6.2832)-3.5),.3)*step(.03,keep);v*=keep;
      vec2 m=(px-uPtr)/uSize;float md=length(m);v+=.5*exp(-md*md*10.)*smoothstep(.2,1.,sin(md*26.-uT*4.)*.5+.5)*exp(-pow(max(g-.9,0.),2.));
      t=.04+.35*min(g,1.35+.12*g)+.15*sin(an+uT*.4);v*=halo;if(mark*halo>.5){v=.7*smoothstep(0.,.35,keep);al=.9;}    // the thin outer edge of each ring is the accent
    }
    lum=clamp(v*uField,0.,1.);t=clamp(t,0.,1.);
  }
  o=vec4(lum,t,al,1);}`;

  const MATCH = HEAD + `
uniform sampler2D uS,uV;uniform int uN;
void main(){ivec2 b=ivec2(gl_FragCoord.xy)*ivec2(2,3);float s[6];float t=0.,a=0.,mx=0.,sum=0.;
  for(int i=0;i<6;i++){vec4 v=texelFetch(uS,b+ivec2(i%2,2-i/2),0);s[i]=v.x;mx=max(mx,v.x);sum+=v.x;t+=v.y/6.;a=max(a,v.z);}
  if(mx<.035){o=vec4(0);return;}
  for(int i=0;i<6;i++)s[i]=pow(s[i]/mx,1.9)*mx;                    // sharpen edges inside the cell
  vec3 p=vec3(s[0],s[1],s[2]),q=vec3(s[3],s[4],s[5]);float best=1e9;int k=0;
  for(int i=0;i<uN;i++){vec3 x=texelFetch(uV,ivec2(i,0),0).xyz-p,y=texelFetch(uV,ivec2(i,1),0).xyz-q;float d=dot(x,x)+dot(y,y);if(d<best){best=d;k=i;}}
  o=vec4(float(k)/255.,t,a,sum/6.);}`;

  const DRAW = HEAD + `
uniform sampler2D uC,uG;uniform vec2 uPx;uniform vec3 uP[4],uA;uniform float uH;uniform int uN;
vec3 ramp(float t){t*=3.;return t<1.?mix(uP[0],uP[1],t):t<2.?mix(uP[1],uP[2],t-1.):mix(uP[2],uP[3],t-2.);}
void main(){vec2 p=gl_FragCoord.xy;p.y=uH-p.y;ivec2 c=ivec2(p/uPx);vec2 f=p-vec2(c)*uPx;
  int rows=int(uH/uPx.y+.5);vec4 v=texelFetch(uC,ivec2(c.x,rows-1-c.y),0);int k=int(v.x*255.+.5);
  if(k==0){o=vec4(0);return;}
  float g=texelFetch(uG,ivec2(int(uPx.x)*k+int(f.x),int(f.y)),0).a;
  float a=g*mix(.5,1.,smoothstep(.05,.6,v.w))*min(1.,v.z*1.05);
  bool hot=abs(v.z-.9)<.02;if(hot)a=g*mix(.6,1.,smoothstep(.05,.4,v.w));    // .9 marks an accent cell
  o=vec4((hot?uA:ramp(v.y))*a,a);}`;

  function program(fs) {
    const p = gl.createProgram();
    for (const [t, s] of [[gl.VERTEX_SHADER, VS], [gl.FRAGMENT_SHADER, fs]]) {
      const h = gl.createShader(t); gl.shaderSource(h, s); gl.compileShader(h);
      gl.attachShader(p, h);
    }
    gl.linkProgram(p); return p;
  }
  // Compile off to the side: ask whether it's done, never wait on it.
  const par = gl.getExtension("KHR_parallel_shader_compile");
  async function ready(ps) {
    while (par && !gl.isContextLost() && ps.some((p) => !gl.getProgramParameter(p, par.COMPLETION_STATUS_KHR))) await new Promise((r) => setTimeout(r, 40));
    return ps.map(finish);
  }
  function shape(k) {
    const s = shapes[k]; if (s) return s === "wait" ? null : s;
    shapes[k] = "wait"; ready([program(HEAD + "#define K " + k + "\n" + SCENE)]).then(([r]) => { shapes[k] = r; }, (e) => console.warn("ASCII shape", k, e.message));
    return null;
  }
  function finish(p) {
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) || gl.getAttachedShaders(p).map((s) => gl.getShaderInfoLog(s)).join(" "));
    const u = {};
    for (let i = 0, n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i < n; i++) { const k = gl.getActiveUniform(p, i).name; u[k.replace("[0]", "")] = gl.getUniformLocation(p, k); }
    return { p, u };
  }
  const tex = (unit, filter) => {
    const t = gl.createTexture(); gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return t;
  };

  const FONT = '700 {}px "Heros","Helvetica Neue",Arial,sans-serif';
  const shapes = {};                                                // one small program per shape, built when it is first needed
  let match, draw, tScene, tCell, tGlyph, tVec, fScene, fCell, img = null;
  let dpr = 1, cw = 6, ch = 9, W = 0, H = 0, CX = 0, CY = 0;

  // Draw every character squeezed into one tight cell, no side bearings, so neighbours nearly touch.
  function glyphs(w, h) {
    const c = document.createElement("canvas"); c.width = w * CHARS.length; c.height = h;
    const x = c.getContext("2d", { willReadFrequently: true }); x.font = FONT.replace("{}", h * 1.08); x.textBaseline = "alphabetic"; x.fillStyle = "#fff";
    [...CHARS].forEach((g, i) => {
      if (i === 0) return;
      const m = x.measureText(g), gw = m.actualBoundingBoxLeft + m.actualBoundingBoxRight, k = Math.min(1, (w * .98) / gw);
      x.save(); x.beginPath(); x.rect(i * w, 0, w, h); x.clip();
      x.translate(i * w + w / 2, h * .83); x.scale(k, 1); x.fillText(g, m.actualBoundingBoxLeft - gw / 2, 0); x.restore();
    });
    return [c, x];
  }
  function vectors() {
    const w = 24, h = 36, [c, x] = glyphs(w, h), d = x.getImageData(0, 0, c.width, h).data, n = CHARS.length, v = new Float32Array(n * 6), max = new Float32Array(6);
    for (let i = 0; i < n; i++) for (let s = 0; s < 6; s++) {
      let a = 0; const x0 = i * w + (s % 2) * 12, y0 = (s >> 1) * 12;
      for (let yy = 0; yy < 12; yy++) for (let xx = 0; xx < 12; xx++) a += d[((y0 + yy) * c.width + x0 + xx) * 4 + 3];
      v[i * 6 + s] = a; max[s] = Math.max(max[s], a);
    }
    const out = new Float32Array(n * 2 * 4);
    for (let i = 0; i < n; i++) for (let s = 0; s < 6; s++) out[((s < 3 ? 0 : n) + i) * 4 + (s % 3)] = v[i * 6 + s] / max[s];
    return out;
  }
  async function setup() {
    [match, draw] = await ready([MATCH, DRAW].map(program));
    tScene = tex(0, gl.NEAREST); tCell = tex(1, gl.NEAREST); tGlyph = tex(2, gl.NEAREST); tVec = tex(3, gl.NEAREST);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, CHARS.length, 2, 0, gl.RGBA, gl.FLOAT, vectors());
    fScene = gl.createFramebuffer(); fCell = gl.createFramebuffer();
    gl.bindVertexArray(gl.createVertexArray()); W = H = 0;
  }
  function room(w, h) {                                             // grow the shared buffers, never shrink
    if (w <= W && h <= H) return;
    W = Math.max(W, w); H = Math.max(H, h); sheet.width = W; sheet.height = H; CX = Math.ceil(W / cw); CY = Math.ceil(H / ch);
    [[0, tScene, fScene, CX * 2, CY * 3], [1, tCell, fCell, CX, CY]].forEach(([u, t, f, x, y]) => {
      gl.activeTexture(gl.TEXTURE0 + u); gl.bindTexture(gl.TEXTURE_2D, t); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, x, y, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
      gl.bindFramebuffer(gl.FRAMEBUFFER, f); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0);
    });
  }
  function cells() {
    dpr = Math.min(devicePixelRatio || 1, 2); const base = coarse ? 7.5 : dpr < 1.2 ? 6 : dpr < 1.75 ? 5.5 : innerWidth < 1024 ? 4.2 : 5;
    cw = Math.max(5, Math.round(base * dpr)); ch = Math.round(cw * 1.5);
    gl.activeTexture(gl.TEXTURE2); gl.bindTexture(gl.TEXTURE_2D, tGlyph); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, glyphs(cw, ch)[0]);
    W = H = 0;
  }

  /* ---- one canvas per section */
  let coarse = false;
  const arts = hosts.map((host) => {
    const d = host.dataset, c = document.createElement("canvas"); c.className = "ascii"; c.setAttribute("aria-hidden", "true"); host.append(c);
    return { host, c, x: c.getContext("2d"), names: d.ascii.split(" "), pal: PAL[d.pal || "paper"], at: (d.at || ".8 .5").split(" ").map(Number), atS: (d.atS || d.at || ".8 .5").split(" ").map(Number),
      size: d.size || "20vw 300", field: +(d.field || 1), seed: Math.random() * 20, tilt: [0, 0], w: 0, h: 0, key: "" };
  });
  function measure(a) {
    const w = a.host.clientWidth, h = Math.min(a.host.clientHeight, "band" in a.host.dataset ? 4000 : 1700); if (!w || !h) return;
    a.w = w; a.h = h; a.c.width = Math.round(w * dpr); a.c.height = Math.round(h * dpr); a.c.style.width = w + "px"; a.c.style.height = h + "px"; a.key = "";
    const o = a.host.getBoundingClientRect();                       // words the rings go quiet behind: centre, half size; a minus height means only partly quiet
    a.quiet = a.host.id !== "top" ? [] : [".bar .mark", ".bar nav", "h1", ".pitch>*", ".under"].map((s) => {
      const b = [...document.querySelectorAll(s)].map((e) => e.getBoundingClientRect()), f = (k, m) => m(...b.map((x) => x[k])), r = { left: f("left", Math.min), top: f("top", Math.min) };
      r.width = f("right", Math.max) - r.left; r.height = f("bottom", Math.max) - r.top; return [r.left - o.left + r.width / 2, r.top - o.top + r.height / 2, r.width / 2, (s === "h1" ? -1 : 1) * r.height / 2]; });
    const small = innerWidth < 1024, p = small ? a.atS : a.at, s = a.size.split(" "); a.band = "band" in a.host.dataset ? parseFloat(getComputedStyle(a.host).paddingBottom) : 0; a.px = [p[0] * w, a.band ? h - a.band * (1 - p[1]) : p[1] > 1 ? p[1] : p[1] * h]; a.r = Math.min(parseFloat(s[0]) * innerWidth / 100, +s[1]) * (small && !a.band ? 1.8 : 1); if (a.band) a.r = a.band * +s[1] / 1000;
  }
  const ptr = { x: -9999, y: -9999 };
  addEventListener("pointermove", (e) => { if (e.pointerType !== "touch") { ptr.x = e.clientX; ptr.y = e.clientY; } }, { passive: true });
  document.documentElement.addEventListener("pointerleave", () => { ptr.x = ptr.y = -9999; });

  const HOLD = 5.2, TURN = 1.1;
  let clock = 0;
  function paint(a, now) {
    const r = a.host.getBoundingClientRect(), vh = innerHeight;
    let y0 = Math.max(a.band ? a.h - a.band * 1.12 : 0, -r.top - 60), y1 = Math.min(a.h, vh - r.top + 60); if (y1 <= y0) return;
    const X = cw / dpr, Y = ch / dpr; y0 = Math.floor(y0 / Y) * Y;
    const cols = Math.ceil(a.w / X), rows = Math.ceil((y1 - y0) / Y), w = cols * cw, h = rows * ch;
    const key = [y0, cols, rows, clock, ptr.x, ptr.y, img && img.key].join(); if (key === a.key) return; a.key = key;
    room(w, h);
    const t = clock + a.seed, isImg = a.names[0] === "photo"; if (isImg && !img) { a.key = ""; return; }
    const n = a.names.length, cyc = Math.max(0, clock - 4) / (HOLD + TURN), i = Math.floor(cyc) % n, m = n > 1 ? Math.max(0, ((cyc % 1) * (HOLD + TURN) - HOLD) / TURN) : 0;
    const scene = shape(isImg ? 9 : SHAPES[a.names[m < .5 ? i : (i + 1) % n]]); if (n > 1) shape(SHAPES[a.names[(i + 1) % n]]);
    if (!scene) { a.key = ""; return; }
    const u = scene.u;
    gl.disable(gl.BLEND); gl.useProgram(scene.p); gl.bindFramebuffer(gl.FRAMEBUFFER, fScene); gl.viewport(0, 0, cols * 2, rows * 3);
    gl.uniform2f(u.uCell, X / 2, Y / 3); gl.uniform1f(u.uH, rows * 3); gl.uniform2f(u.uOrg, 0, y0); gl.uniform1f(u.uT, t);
    gl.uniform1i(u.uZero, 0); gl.uniform2f(u.uPage, a.w, a.h); gl.uniform1f(u.uBand, a.band ? a.h - a.band : 0); gl.uniform1i(u.uI0, 4); gl.uniform1i(u.uI1, 5);
    if (isImg) {
      gl.uniform1f(u.uFlip, img.flip);
    } else {
            const px = ptr.x - r.left, py = ptr.y - r.top, near = ptr.x > -999 && py > -200 && py < a.h + 200;
      a.tilt[0] += ((near ? Math.max(-1, Math.min(1, (px - a.px[0]) / 700)) : 0) - a.tilt[0]) * .08; a.tilt[1] += ((near ? Math.max(-1, Math.min(1, (py - a.px[1]) / 500)) : 0) - a.tilt[1]) * .08;
      gl.uniform1f(u.uMix, m > 0 ? Math.min(1, 1.25 * (1 - Math.abs(2 * m - 1))) : 0);
      gl.uniform2f(u.uAt, a.px[0], a.px[1] + Math.sin(t * .8) * a.r * .035); gl.uniform1f(u.uSize, a.r); gl.uniform2f(u.uPtr, near ? px : -9999, near ? py : -9999);
      gl.uniform2f(u.uSpin, Math.sin(t * .55) * .36 + a.tilt[0] * .6 + m * m * (3 - 2 * m) * 6.2832, .14 + Math.sin(t * .43) * .12 + a.tilt[1] * .4);
      gl.uniform1f(u.uLight, a.pal[1]); gl.uniform1f(u.uField, innerWidth < 1024 && !a.band && !a.quiet.length ? 0 : a.field);
      const q = new Float32Array(20); a.quiet.forEach((v, k) => q.set(v, k * 4)); gl.uniform4fv(u.uQ, q);
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.useProgram(match.p); gl.bindFramebuffer(gl.FRAMEBUFFER, fCell); gl.viewport(0, 0, cols, rows); gl.uniform1i(match.u.uS, 0); gl.uniform1i(match.u.uV, 3); gl.uniform1i(match.u.uN, CHARS.length);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.useProgram(draw.p); gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.viewport(0, 0, w, h); gl.uniform1i(draw.u.uC, 1); gl.uniform1i(draw.u.uG, 2); gl.uniform2f(draw.u.uPx, cw, ch); gl.uniform1f(draw.u.uH, h);
    gl.uniform3fv(draw.u.uP, a.pal[0].flatMap(rgb)); gl.uniform3fv(draw.u.uA, a.pal[2] ? rgb(a.pal[2]) : ACCENT); gl.drawArrays(gl.TRIANGLES, 0, 3);
    a.x.clearRect(0, 0, a.c.width, a.c.height); a.x.drawImage(sheet, 0, H - h, w, h, 0, Math.round(y0 * dpr), w, h); if (!a.on) { a.on = true; a.c.classList.add("on"); }
  }

  /* ---- the photo wall, redrawn in type */
  const pairs = [...document.querySelectorAll(".wall .two")];
  let want = -1;
  async function photo(i) {
    if (i === want) return; want = i;
    try {
      const ims = await Promise.all([...pairs[i].children].map(async (n) => { const m = new Image(); m.src = n.src.replace("/ex/", "/cut/").replace(".jpg", ".webp"); await m.decode(); return m; }));
      if (want !== i) return;
      ims.forEach((m, k) => { gl.activeTexture(gl.TEXTURE4 + k); gl.bindTexture(gl.TEXTURE_2D, tPhoto[k]); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, m); gl.generateMipmap(gl.TEXTURE_2D); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); });
      img = { key: i + "/0", i, flip: 0, at: clock };
      pairs.forEach((p, k) => p.closest("figure").classList.toggle("up", k === i));
    } catch (e) { want = -1; }
  }
  let tPhoto = [], picked = 0;
  pairs.forEach((p, i) => { const f = p.closest("figure"); f.addEventListener("pointerenter", () => { if (arts.some((a) => a.names[0] === "photo")) { picked = clock; photo(i); } }); f.addEventListener("click", () => { picked = clock; photo(i); }); });

  /* ---- loop: 30 a second, only what's on screen, nothing while the tab is hidden */
  let moving = !matchMedia("(prefers-reduced-motion: reduce)").matches, last = 0, slow = 0, lost = false;
  const say = () => { btn.textContent = moving ? "Pause motion" : "Play motion"; };
  if (btn) { say(); btn.addEventListener("click", () => { moving = !moving; say(); document.dispatchEvent(new CustomEvent("motion", { detail: moving })); }); }
  function frame(now) {
    requestAnimationFrame(frame); if (lost || document.hidden || now - last < 32) return;
    const dt = Math.min(.1, (now - last) / 1000); last = now; if (moving) clock += dt;
    slow = slow * .97 + (dt > .07 ? .03 : 0); if (slow > .5) { slow = 0; if (!coarse) { coarse = true; cells(); arts.forEach(measure); } else if (moving) { moving = false; if (btn) say(); } }   // no real GPU: bigger cells, then a still picture
    if (img) { img.flip = moving ? Math.min(1, (clock - img.at) / .7) : 1; img.key = img.i + "/" + img.flip.toFixed(2);
      if (moving && clock - Math.max(img.at, picked) > 6) photo((img.i + 1) % pairs.length); }
    arts.forEach((a) => a.w && paint(a, now));
    if (arts[0].on && !Object.values(shapes).includes("wait")) { const next = [1, 9, 3, 4, 7, 5, 6, 2].find((k) => !shapes[k]); if (next !== undefined) shape(next); }
  }
  sheet.addEventListener("webglcontextlost", (e) => { e.preventDefault(); lost = true; });
  sheet.addEventListener("webglcontextrestored", () => { boot().then(() => { lost = false; }, () => {}); });
  async function boot() { Object.keys(shapes).forEach((k) => delete shapes[k]); await setup(); tPhoto = [tex(4, gl.LINEAR), tex(5, gl.LINEAR)]; tPhoto.forEach((t, k) => { gl.activeTexture(gl.TEXTURE4 + k); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, null); }); cells(); want = -1; img = null; arts.forEach(measure); if (arts.some((a) => a.names[0] === "photo")) photo(0); }
  document.fonts.load('700 20px "Heros"').catch(() => {}).then(async () => {
    try { await boot(); } catch (e) { console.warn("ASCII background off:", e.message); if (btn) btn.hidden = true; return; }
    const ro = new ResizeObserver((es) => es.forEach((e) => { const a = arts.find((x) => x.host === e.target); if (a) measure(a); })); hosts.forEach((h) => ro.observe(h));
    addEventListener("resize", () => { if (Math.min(devicePixelRatio || 1, 2) !== dpr) { cells(); arts.forEach(measure); } });
    requestAnimationFrame(frame);
  });
})();
