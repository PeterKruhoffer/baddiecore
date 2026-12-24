// The cover: patent leather with a zip, over the page in page.js. The leather, the zip's tape and its teeth are one
// WebGL shader, and the pull is a slider that opens them.
const $ = (s) => document.querySelector(s);
const stage = $("#stage"), leather = $("#leather"), pull = $("#pull"), print = $("#print"), left = $("#print-left"), right = $("#print-right"), inside = $("#inside");
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
const covers = {
  black: { hide: [0.022, 0.02, 0.021], thread: [0.83, 0, 0.435] },
  pink: { hide: [0.83, 0, 0.435], thread: [1, 0.99, 0.98] },
  bone: { hide: [0.9, 0.865, 0.82], thread: [0.83, 0, 0.435] },
};
let cover = covers.pink;

// ---------- The leather ----------

const vertex = "attribute vec2 a;void main(){gl_Position=vec4(a,0.,1.);}";
const fragment = `
precision highp float;
uniform vec2 size; uniform float scale,slider,wide,calm;uniform vec2 light;uniform vec3 hide,thread;
const float power=1.25;
float hash(vec2 p){p=fract(p*vec2(123.34,456.21));p+=dot(p,p+45.32);return fract(p.x*p.y);}
float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*f*(f*(f*6.-15.)+10.);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y);}
float half_(float y){float t=max(0.,(slider-y)/size.y);return size.x*wide*pow(t,power);}
float slope(float y){float t=max(1e-5,(slider-y)/size.y);return size.x*wide*power*pow(t,power-1.)/size.y*step(y,slider);}
// The studio the leather and the metal reflect: soft boxes above and beside, and a dim floor.
float studio(vec3 r){
  float a=smoothstep(.30,.42,r.y)*(1.-smoothstep(.60,.70,r.y));
  float b=smoothstep(.42,.50,r.x)*(1.-smoothstep(.60,.66,r.x))*.8;
  float c=smoothstep(-.62,-.55,r.x)*(1.-smoothstep(-.46,-.40,r.x))*.55;
  float d=smoothstep(-.60,-.50,r.y)*(1.-smoothstep(-.42,-.30,r.y))*.22;
  return a+b+c+d;
}
// Creases run out from the closed end of the zip, where the leather is pulled together.
float height(vec2 p,float side){
  vec2 q=p/190.;
  vec2 warp=vec2(noise(q*1.1+3.*side),noise(q*1.1+9.));
  float h=noise(q*vec2(.8,1.7)+warp*1.5+side*7.)*46.;
  h+=noise(q*vec2(2.1,3.6)+warp*2.2)*12.;
  vec2 from=vec2(abs(p.x-size.x*.5),p.y-slider);
  float angle=atan(from.y,from.x),far=length(from);
  h+=(noise(vec2(angle*5.+side*4.,far/420.))-.5)*34.*exp(-far/360.)*smoothstep(0.,90.,far);
  return h;
}
void main(){
  vec2 p=vec2(gl_FragCoord.x,size.y*scale-gl_FragCoord.y)/scale;
  float cx=size.x*.5,side=sign(p.x-cx),w=half_(p.y),k=slope(p.y);
  float stretch=sqrt(1.+k*k),d=(abs(p.x-cx)-w)/stretch;
  // Arc length along the edge from the closed end, so that the teeth keep their spacing.
  float y1=min(p.y+k*d/stretch,slider),run=slider-y1,arc=0.;
  if(d>-12.&&d<14.){for(int i=0;i<10;i++){float yy=y1+run*(float(i)+.5)/10.,s=slope(yy);arc+=sqrt(1.+s*s);}arc=arc*run/10.;}
  if(p.y>slider)arc=slider-p.y;
  if(d<-160.){gl_FragColor=vec4(0.);return;}
  vec3 col=vec3(0.);float alpha=0.;
  // The shadow the cover throws on what is under it.
  if(d<0.)alpha=.62*exp(d/26.)+.10*exp(d/110.);
  float tape=smoothstep(-.6,.6,d-1.);
  if(d>0.){
    float edge=30.;
    if(d<edge){
      float weave=.5+.5*sin(p.y*2.1+floor(d/2.)*3.14159);
      col=vec3(.055,.05,.05)+.035*weave;
      col*=mix(.55,1.,smoothstep(0.,10.,d))*mix(.35,1.,smoothstep(edge,edge-12.,d));
    }else{
      vec2 e=vec2(1.5,0.);
      float r=clamp((d-edge)/24.,0.,1.),roll=sqrt(max(0.,1.-(1.-r)*(1.-r)));
      float h=height(p,side);
      vec2 g=vec2(height(p+e.xy,side)-h,height(p+e.yx,side)-h)/1.5;
      vec2 out_=normalize(vec2(side,-k));
      g+=out_*(1.-r)*2.6*step(r,.999);
      // The seam beside the zip pulls the leather in, with a stitch every 13 pixels.
      float seam=d-edge-34.;
      g+=out_*seam*.09*exp(-seam*seam/60.);
      vec3 n=normalize(vec3(-g,1.));
      vec3 v=normalize(vec3((p-size*vec2(.5,.42))/size.y*.55,-1.6));
      vec3 re=reflect(v,n);re.y=-re.y;re.xy+=light;
      float shine=studio(re);
      float quiet=mix(1.,.2,calm*smoothstep(.44,.62,p.y/size.y));
      // A colored hide shows its folds in its own color, and a black one only in what it reflects.
      float fold=.62+.5*dot(n,normalize(vec3(-.35,-.6,.75)));
      col=hide*mix(fold,.98,.6*(1.-quiet));
      // Reflections go toward warm white. Added to a pink hide they would turn violet.
      col=mix(col,vec3(1.,.965,.955),clamp(shine*.8*quiet+.1*pow(1.-max(0.,n.z),1.4)*quiet,0.,1.));
      float st=abs(fract((p.y*stretch)/13.)-.5)*13.;
      float stitch=smoothstep(1.7,.9,abs(seam))*smoothstep(4.6,3.8,st);
      col=mix(col,thread*(.8+.4*shine),stitch);
      col*=mix(.3,1.,smoothstep(0.,.35,r));
    }
    alpha=max(alpha*(1.-tape),tape);col*=tape;
  }
  // The teeth. Each side is half a step off the other, so they mesh when closed.
  float gap=14.,at=mod(arc+(side>0.?gap*.5:0.),gap)-gap*.5;
  float t=p.y>slider?abs(p.x-cx):d;
  vec2 b=abs(vec2(t-2.,at))-vec2(6.8,2.7);
  float sd=length(max(b,0.))+min(max(b.x,b.y),0.)-1.5;
  if(sd<.8){
    float up=clamp(-sd/2.6,0.,1.);
    vec2 dir=vec2(sign(t-2.)*smoothstep(3.,7.,abs(t-2.)),sign(at)*smoothstep(.2,3.,abs(at)));
    vec3 n=normalize(vec3(dir*(1.-up)*1.5+vec2(0.,at*.12),1.));
    float m=.30+.75*smoothstep(-.5,.7,-n.y*.9-n.x*side*.4)+.5*smoothstep(.86,.99,n.z)*smoothstep(-6.,4.,t);
    float on=smoothstep(.8,-.2,sd);
    vec3 metal=vec3(.93,.90,.88)*clamp(m,.08,1.12);
    col=mix(col,metal,on);alpha=mix(alpha,1.,on);
  }
  gl_FragColor=vec4(min(col,vec3(alpha)),alpha);
}`;

// It is drawn off screen and copied, because Chromium cut a strip off a WebGL canvas that the top bar partly covers.
const metal = document.createElement("canvas"), view = leather.getContext("2d");
const gl = metal.getContext("webgl", { alpha: true, premultipliedAlpha: true, antialias: false, preserveDrawingBuffer: true });
let uniforms;
function prepare() {
  const program = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.bindAttribLocation(program, 0, "a");
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return;
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
  uniforms = Object.fromEntries(["size", "scale", "slider", "wide", "calm", "light", "hide", "thread"].map((n) => [n, gl.getUniformLocation(program, n)]));
}
if (gl) {
  prepare();
  metal.addEventListener("webglcontextlost", (e) => { e.preventDefault(); uniforms = null; draw(); });
  metal.addEventListener("webglcontextrestored", () => { prepare(); draw(); });
}

// ---------- Where everything is ----------

// `open` is 0 when closed and 1 with the pull at the bottom. At `off` the cover has left the screen.
// `flare` is how far the two sides fall apart. It follows `open` with a little swing.
let W, H, tall, off, bottom, scale, sharp = 1;
let open = 0, speed = 0, flare = 0, flareSpeed = 0, swing = 0, swingSpeed = 0, light = [0, 0], lightGoal = [0, 0];
const highest = 62, power = 1.25;
// On a phone the pull stops above the patch with the words.
const rest = () => (tall ? Math.min(0.45, (print.offsetTop - 122 - highest) / (bottom - highest)) : 0.64);
const between = (a, b, t) => a + (b - a) * Math.max(0, Math.min(1, t));
const flareAt = () => between(tall ? 2.6 : 1, tall ? 3.6 : 2.3, (open - rest()) / (off - rest()));
const slider = () => highest + open * (bottom - highest);
const half = (y) => W * flare * Math.max(0, (slider() - y) / H) ** power;

function draw() {
  const y = slider(), done = open >= off - 0.001;
  pull.style.translate = `0 ${y}px`;
  pull.style.setProperty("--swing", `${swing}deg`);
  // The leather pushes its words aside when its edge reaches them. On a phone the pull pushes the patch down.
  if (tall) print.style.translate = `0 ${Math.max(0, y + 130 - print.offsetTop)}px`;
  else {
    print.style.translate = "";
    left.style.translate = `${-Math.max(0, half(left.offsetTop) + 70 - (W / 2 - left.offsetLeft - left.offsetWidth))}px`;
    right.style.translate = `${Math.max(0, half(right.offsetTop) + 70 - (right.offsetLeft - W / 2))}px`;
  }
  if (inside.inert === done) {
    inside.inert = !done;
    print.inert = pull.inert = done;
    leather.style.visibility = pull.style.visibility = print.style.visibility = done ? "hidden" : "";
  }
  const percent = Math.round(Math.min(1, open) * 100);
  pull.setAttribute("aria-valuenow", percent);
  pull.setAttribute("aria-valuetext", percent ? `${percent}% open` : "Closed");
  if (done) return;
  view.clearRect(0, 0, leather.width, leather.height);
  if (!uniforms) return plain(y);
  gl.uniform2f(uniforms.size, W, H);
  gl.uniform1f(uniforms.scale, leather.width / W);
  gl.uniform1f(uniforms.slider, y);
  gl.uniform1f(uniforms.wide, flare);
  gl.uniform1f(uniforms.calm, tall ? 0.5 : 1);
  gl.uniform2f(uniforms.light, ...light);
  gl.uniform3f(uniforms.hide, ...cover.hide);
  gl.uniform3f(uniforms.thread, ...cover.thread);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  view.drawImage(metal, 0, 0);
}
/** The cover without WebGL: flat, with the same edges. */
function plain(y) {
  const css = (color) => `rgb(${color.map((c) => c * 255)})`;
  view.setTransform(leather.width / W, 0, 0, leather.width / W, 0, 0);
  for (const side of [-1, 1]) {
    const edge = (out) => { for (let i = 0; i <= 40; i++) { const at = (y * i) / 40; view.lineTo(W / 2 + side * (half(at) + out), at); } view.lineTo(W / 2 + side * out, H); };
    view.beginPath(); edge(0); view.lineTo(W / 2 + side * W * 4, H); view.lineTo(W / 2 + side * W * 4, 0);
    view.fillStyle = css(cover.hide); view.fill();
    view.lineWidth = 9; view.strokeStyle = "#cfc8c2"; view.setLineDash([5, 5]); view.beginPath(); edge(4); view.stroke();
    view.lineWidth = 2; view.strokeStyle = css(cover.thread); view.setLineDash([8, 5]); view.beginPath(); edge(60); view.stroke();
  }
  view.setLineDash([]);
  view.setTransform(1, 0, 0, 1, 0, 0);
}
function size() {
  const gone = open === off;
  W = stage.clientWidth; H = stage.clientHeight; tall = W < H;
  bottom = H - 196;
  off = (H * 1.36 - highest) / (bottom - highest);
  scale = Math.min(devicePixelRatio || 1, W > 1000 ? 1.5 : 2) * sharp;
  leather.width = metal.width = Math.round(W * scale);
  leather.height = metal.height = Math.round(H * scale);
  if (uniforms) gl.viewport(0, 0, metal.width, metal.height);
  // Beyond 1 it is on its way in or out, and only stays there while it moves.
  open = gone ? off : Math.min(open, goal === null ? 1 : off);
  flare = flareAt();
  draw();
}

// ---------- How it moves ----------

// While held, the slider follows the pointer closely. Let go, it keeps its speed and slows down, or runs to `goal`.
let held = null, goal = null, then = null, frame = 0, before = 0, touched = false, slow = 0;
function step(now) {
  // The first frame has no frame before it. Its time can be earlier than the click that asked for it.
  const dt = before ? Math.min(0.12, (now - before) / 1000) : 0.016, parts = Math.ceil(dt / 0.006);
  // When a device cannot keep up, the leather is drawn with fewer pixels, and sooner the further behind it is.
  const took = before ? now - before : 0;
  if (took > 30 && took < 1000) { if ((slow += took / 30) > 8 && sharp > 0.5) { sharp *= 0.75; slow = 0; size(); } } else slow = Math.max(0, slow - 1);
  before = now;
  const was = speed;
  for (let i = 0; i < parts; i++) {
    const t = dt / parts;
    if (held) {
      const next = open + (held.at - open) * (1 - Math.exp(-t / 0.022));
      speed += ((next - open) / t - speed) * (1 - Math.exp(-t / 0.04));
      open = next;
    } else if (goal !== null) {
      const stiff = goal === off ? 46 : 70;
      speed += (stiff * (goal - open) - 2 * Math.sqrt(stiff) * 0.96 * speed) * t;
      open += speed * t;
    } else {
      speed *= Math.exp(-t * 6);
      open += speed * t;
    }
    // The stop at the top knocks the tab.
    if (open < 0) { swingSpeed += speed * 260; open = 0; speed = 0; }
    if (!held && goal === null && open > 0.84) goal = off;
    flareSpeed += (150 * (flareAt() - flare) - 15 * flareSpeed) * t;
    flare += flareSpeed * t;
    const lean = held ? Math.max(-34, Math.min(34, held.side * 0.32)) : 0;
    swingSpeed += (170 * (lean - swing) - (held ? 16 : 6.5) * swingSpeed) * t;
    swing += swingSpeed * t;
    for (const k of [0, 1]) light[k] += (lightGoal[k] - light[k]) * (1 - Math.exp(-t / 0.18));
  }
  // A sudden change of speed swings the tab a little.
  swingSpeed += Math.max(-60, Math.min(60, (speed - was) * 14)) * (swing < 0 ? -1 : 1);
  if (goal !== null && Math.abs(goal - open) < 0.002 && Math.abs(speed) < 0.02) {
    open = goal; speed = 0; goal = null;
    const done = then; then = null;
    draw();
    done?.();
  }
  if (goal === off && open > off - 0.02) { open = off; speed = 0; goal = null; const done = then; then = null; draw(); done?.(); }
  draw();
  const moving = held || goal !== null || Math.abs(speed) > 0.002 || Math.abs(flareSpeed) > 0.004 || Math.abs(flareAt() - flare) > 0.002 || Math.abs(swing) > 0.1 || Math.abs(swingSpeed) > 1 || Math.hypot(lightGoal[0] - light[0], lightGoal[1] - light[1]) > 0.002;
  frame = moving && open !== off ? requestAnimationFrame(step) : 0;
  if (!frame && sharp < 1 && open !== off) { sharp = 1; size(); }
}
function wake() {
  if (frame) return;
  before = 0;
  frame = requestAnimationFrame(step);
}
function run(to, done) {
  if (still) {
    open = to; flare = flareAt(); speed = 0;
    draw();
    return done?.();
  }
  goal = to; then = done ?? null;
  wake();
}
const openAll = (done) => { touched = true; run(off, done); };

size();
stage.dataset.cover = "pink";
if (still) run(rest());
else {
  flare = flareAt();
  setTimeout(() => touched || run(rest()), 350);
}
new ResizeObserver(() => { if (!touched && goal === null && open > 0) open = rest(); size(); }).observe(stage);

// ---------- The pull ----------

const at = (e) => (e.clientY - stage.getBoundingClientRect().y - highest) / (bottom - highest);
const side = (e) => e.clientX - stage.getBoundingClientRect().x - W / 2;
pull.addEventListener("pointerdown", (e) => {
  if (e.button || !e.isPrimary) return;
  touched = true;
  goal = null;
  pull.setPointerCapture(e.pointerId);
  held = { at: open, side: 0, grab: open - at(e), from: [e.clientX, e.clientY], reach: 0, middle: side(e), trail: [[e.timeStamp, open]] };
  wake();
});
pull.addEventListener("pointermove", (e) => {
  if (!held || !e.isPrimary) return;
  held.at = Math.max(0, Math.min(1.02, at(e) + held.grab));
  // Moves between two frames arrive as one event that holds them all.
  const all = e.getCoalescedEvents?.() ?? [];
  for (const move of all.length ? all : [e]) held.trail.push([move.timeStamp, at(move) + held.grab]);
  held.side = -(side(e) - held.middle);
  held.reach = Math.max(held.reach, Math.hypot(e.clientX - held.from[0], e.clientY - held.from[1]));
  if (still) { open = held.at; flare = flareAt(); draw(); } else wake();
});
for (const type of ["pointerup", "pointercancel"]) pull.addEventListener(type, (e) => {
  if (!held) return;
  const { reach, at: aim, trail } = held;
  held = null;
  // The speed of the hand comes from its last moves, because a quick flick can be over before the next frame.
  const last = trail.filter(([time]) => e.timeStamp - time < 80), [from, to] = [last[0], last.at(-1)];
  const flick = last.length > 1 ? (to[1] - from[1]) / Math.max(0.008, (to[0] - from[0]) / 1000) : 0;
  // The slider glides 1/6 of its speed, so this also takes it the rest of the way to the hand.
  if (!still) speed = flick + (aim - open) * 6;
  // A tap, a flick down or a pull past the last words opens it all the way. A flick up closes it.
  if ((type === "pointerup" && reach < 5) || open > 0.84 || flick > 1.3) openAll();
  else if (flick < -1.3) run(0);
  else wake();
});
pull.addEventListener("keydown", (e) => {
  const aim = goal ?? open;
  const to = { ArrowUp: aim - 0.1, ArrowLeft: aim - 0.1, ArrowDown: aim + 0.1, ArrowRight: aim + 0.1, PageUp: aim - 0.3, PageDown: aim + 0.3, Home: 0, End: 1, Enter: 1, " ": 1 }[e.key];
  if (to === undefined) return;
  e.preventDefault();
  touched = true;
  if (to > 0.94) openAll(() => (inside.querySelector(".move") ?? $("#add")).focus({ preventScroll: true }));
  else run(Math.max(0, to));
});
// What shows through the opening opens it as well.
stage.addEventListener("click", (e) => {
  const box = stage.getBoundingClientRect(), y = e.clientY - box.y;
  if (inside.inert && !pull.contains(e.target) && y > 54 && y < slider() && Math.abs(e.clientX - box.x - W / 2) < half(y)) openAll();
});
for (const button of inside.querySelectorAll(".covers button")) button.addEventListener("click", () => {
  cover = covers[button.dataset.cover];
  stage.dataset.cover = button.dataset.cover;
  if (inside.contains(document.activeElement)) document.activeElement.blur();
  run(rest(), () => pull.focus({ preventScroll: true }));
});
// The reflections follow the mouse.
if (!still && matchMedia("(hover: hover) and (pointer: fine)").matches) stage.addEventListener("pointermove", (e) => {
  if (open === off) return;
  const box = stage.getBoundingClientRect();
  lightGoal = [((e.clientX - box.x) / W - 0.5) * 0.16, ((e.clientY - box.y) / H - 0.5) * -0.12];
  wake();
});
