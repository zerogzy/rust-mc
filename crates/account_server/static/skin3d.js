// 皮肤、披风、鞘翅的 3D 预览，直接用 WebGL 画。坐标的单位是皮肤上的一格，脚底是 0，脸朝 +z。
'use strict';

const Skin3D = (() => {
  const VERTEX = `attribute vec3 at; attribute vec2 uv; attribute float light; uniform mat4 view;
    varying vec2 tex; varying float shade; void main() { gl_Position = view * vec4(at, 1.0); tex = uv; shade = light; }`;
  const FRAGMENT = `precision mediump float; varying vec2 tex; varying float shade; uniform sampler2D skin;
    void main() { vec4 c = texture2D(skin, tex); if (c.a < 0.1) discard; gl_FragColor = vec4(c.rgb * shade, 1.0); }`;

  const multiply = (a, b) => {
    const out = new Array(16).fill(0);
    for (let c = 0; c < 4; c++)
      for (let r = 0; r < 4; r++) for (let k = 0; k < 4; k++) out[c * 4 + r] += a[k * 4 + r] * b[c * 4 + k];
    return out;
  };
  const move = (x, y, z) => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1];
  const turnX = (a) => [1, 0, 0, 0, 0, Math.cos(a), Math.sin(a), 0, 0, -Math.sin(a), Math.cos(a), 0, 0, 0, 0, 1];
  const turnY = (a) => [Math.cos(a), 0, -Math.sin(a), 0, 0, 1, 0, 0, Math.sin(a), 0, Math.cos(a), 0, 0, 0, 0, 1];
  const turnZ = (a) => [Math.cos(a), Math.sin(a), 0, 0, -Math.sin(a), Math.cos(a), 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
  const lens = (aspect) => {
    const f = 1 / Math.tan(0.35), near = 1, far = 300;
    return [f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, (2 * far * near) / (near - far), 0];
  };

  // 一个长方体的六个面。中心在原点，(u, v) 是材质上的左上角，照游戏的展开方式。
  function box([w, h, d], [u, v], { grow = 0, mirror = false, height = 64 } = {}) {
    const [x, y, z] = [w / 2 + grow, h / 2 + grow, d / 2 + grow];
    const side = { right: [u, v + d, d, h], left: [u + d + w, v + d, d, h] };
    if (mirror) [side.right, side.left] = [side.left, side.right];
    // 每个面从左上角起，先往右再往下：左上、右上、左下
    const faces = [
      [[u + d, v + d, w, h], [-x, y, z], [x, y, z], [-x, -y, z], 1],
      [[u + d + w + d, v + d, w, h], [x, y, -z], [-x, y, -z], [x, -y, -z], 0.85],
      [side.right, [-x, y, -z], [-x, y, z], [-x, -y, -z], 0.75],
      [side.left, [x, y, z], [x, y, -z], [x, -y, z], 0.75],
      [[u + d, v, w, d], [-x, y, -z], [x, y, -z], [-x, y, z], 1],
      [[u + d + w, v, w, d], [-x, -y, -z], [x, -y, -z], [-x, -y, z], 0.6],
    ];
    const out = [];
    for (const [[fu, fv, fw, fh], a, b, c, light] of faces) {
      const e = b.map((n, i) => n + c[i] - a[i]);
      let [l, r] = [fu / 64, (fu + fw) / 64];
      if (mirror) [l, r] = [r, l];
      const [t, m] = [fv / height, (fv + fh) / height];
      const point = (p, pu, pv) => out.push(...p, pu, pv, light);
      point(a, l, t); point(b, r, t); point(c, l, m);
      point(c, l, m); point(b, r, t); point(e, r, m);
    }
    return out;
  }

  // 老皮肤的帽子层整块不透明的是没画，游戏也不显示
  function hatIsBlank(image) {
    const canvas = document.createElement('canvas');
    canvas.width = 64;
    canvas.height = 32;
    const pen = canvas.getContext('2d');
    pen.imageSmoothingEnabled = false;
    pen.drawImage(image, 0, 0, 64, 32);
    const { data } = pen.getImageData(32, 0, 32, 16);
    for (let i = 3; i < data.length; i += 4) if (data[i] < 128) return false;
    return true;
  }

  class Viewer {
    // 浏览器没有 WebGL 时抛异常，由调用方改用平面图
    constructor(canvas) {
      this.canvas = canvas;
      const gl = canvas.getContext('webgl', { alpha: true, antialias: true });
      if (!gl) throw new Error('WebGL');
      this.gl = gl;
      const program = gl.createProgram();
      for (const [kind, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]]) {
        const shader = gl.createShader(kind);
        gl.shaderSource(shader, source);
        gl.compileShader(shader);
        gl.attachShader(program, shader);
      }
      gl.linkProgram(program);
      if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
      gl.useProgram(program);
      gl.enable(gl.DEPTH_TEST);
      this.view = gl.getUniformLocation(program, 'view');
      this.places = ['at', 'uv', 'light'].map((name) => gl.getAttribLocation(program, name));
      this.places.forEach((place) => gl.enableVertexAttribArray(place));
      this.skin = null;
      this.cape = null;
      this.angle = 0.45;
      this.tilt = 0.12;
      this.time = 0;
      this.playing = !matchMedia('(prefers-reduced-motion: reduce)').matches;
      this.motion = 'walk';
      this.elytra = false;
      this.drag();
      let last = 0;
      const tick = (now) => {
        if (!canvas.isConnected) return;
        if (this.playing) this.time += Math.min(now - last, 100) / 1000;
        last = now;
        this.draw();
        requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    }

    drag() {
      let from = null;
      this.canvas.addEventListener('pointerdown', (e) => {
        from = [e.clientX, e.clientY];
        this.canvas.setPointerCapture(e.pointerId);
      });
      this.canvas.addEventListener('pointermove', (e) => {
        if (!from) return;
        this.angle += (e.clientX - from[0]) * 0.012;
        this.tilt = Math.max(-1.2, Math.min(1.2, this.tilt + (e.clientY - from[1]) * 0.012));
        from = [e.clientX, e.clientY];
      });
      for (const end of ['pointerup', 'pointercancel']) this.canvas.addEventListener(end, () => (from = null));
    }

    texture(image) {
      const { gl } = this;
      const texture = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
      for (const name of ['MIN', 'MAG']) gl.texParameteri(gl.TEXTURE_2D, gl[`TEXTURE_${name}_FILTER`], gl.NEAREST);
      for (const name of ['S', 'T']) gl.texParameteri(gl.TEXTURE_2D, gl[`TEXTURE_WRAP_${name}`], gl.CLAMP_TO_EDGE);
      return texture;
    }

    mesh(points) {
      const { gl } = this;
      const buffer = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(points), gl.STATIC_DRAW);
      return { buffer, count: points.length / 6 };
    }

    free(model) {
      if (!model) return;
      this.gl.deleteTexture(model.texture);
      Object.values(model.parts).forEach((part) => this.gl.deleteBuffer(part.buffer));
    }

    // image 是加载好的图，null 是脱掉
    setSkin(image, slim) {
      this.free(this.skin);
      this.skin = null;
      if (!image) return;
      const height = (image.naturalHeight / image.naturalWidth) * 64;
      const old = height < 64;
      const arm = slim ? 3 : 4;
      const part = (size, inner, outer, mirror) => {
        const points = box(size, inner, { height, mirror });
        if (outer) points.push(...box(size, outer, { height, grow: size[0] === 8 && size[1] === 8 ? 0.5 : 0.25 }));
        return this.mesh(points);
      };
      this.skin = {
        texture: this.texture(image),
        arm,
        parts: {
          head: part([8, 8, 8], [0, 0], old && hatIsBlank(image) ? null : [32, 0]),
          body: part([8, 12, 4], [16, 16], old ? null : [16, 32]),
          rightArm: part([arm, 12, 4], [40, 16], old ? null : [40, 32]),
          leftArm: old ? part([arm, 12, 4], [40, 16], null, true) : part([arm, 12, 4], [32, 48], [48, 48]),
          rightLeg: part([4, 12, 4], [0, 16], old ? null : [0, 32]),
          leftLeg: old ? part([4, 12, 4], [0, 16], null, true) : part([4, 12, 4], [16, 48], [0, 48]),
        },
      };
    }

    setCape(image) {
      this.free(this.cape);
      this.cape = null;
      if (!image) return;
      this.cape = {
        texture: this.texture(image),
        parts: {
          cape: this.mesh(box([10, 16, 1], [0, 0], { height: 32 })),
          leftWing: this.mesh(box([10, 20, 2], [22, 0], { height: 32, grow: 0.5 })),
          rightWing: this.mesh(box([10, 20, 2], [22, 0], { height: 32, grow: 0.5, mirror: true })),
        },
      };
    }

    draw() {
      const { gl, canvas } = this;
      const scale = Math.min(devicePixelRatio || 1, 2);
      const [w, h] = [Math.round(canvas.clientWidth * scale), Math.round(canvas.clientHeight * scale)];
      if (!w || !h) return;
      if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
      gl.viewport(0, 0, w, h);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);

      let world = lens(w / h);
      for (const step of [move(0, 0, -62), turnX(this.tilt), turnY(this.angle), move(0, -16, 0)]) world = multiply(world, step);
      const speed = this.motion === 'run' ? 9 : 5;
      const reach = { walk: 0.55, run: 1.1, stand: 0 }[this.motion];
      const swing = Math.sin(this.time * speed) * reach;
      const breathe = Math.sin(this.time * 1.6) * 0.04 + 0.05;

      const put = (part, ...steps) => {
        gl.bindBuffer(gl.ARRAY_BUFFER, part.buffer);
        [[3, 0], [2, 12], [1, 20]].forEach(([size, at], i) => gl.vertexAttribPointer(this.places[i], size, gl.FLOAT, false, 24, at));
        gl.uniformMatrix4fv(this.view, false, new Float32Array(steps.reduce(multiply, world)));
        gl.drawArrays(gl.TRIANGLES, 0, part.count);
      };
      if (this.skin) {
        gl.bindTexture(gl.TEXTURE_2D, this.skin.texture);
        const { parts, arm } = this.skin;
        put(parts.head, move(0, 28, 0));
        put(parts.body, move(0, 18, 0));
        // 手绕肩膀摆，脚绕胯摆
        put(parts.rightArm, move(-5, 22, 0), turnX(swing), turnZ(-breathe), move(1 - arm / 2, -4, 0));
        put(parts.leftArm, move(5, 22, 0), turnX(-swing), turnZ(breathe), move(arm / 2 - 1, -4, 0));
        put(parts.rightLeg, move(-2, 12, 0), turnX(-swing), move(0, -6, 0));
        put(parts.leftLeg, move(2, 12, 0), turnX(swing), move(0, -6, 0));
      }
      if (this.cape) {
        gl.bindTexture(gl.TEXTURE_2D, this.cape.texture);
        const { cape, leftWing, rightWing } = this.cape.parts;
        if (this.elytra) {
          put(leftWing, move(5, 24, -2), turnX(0.26), turnZ(0.26), turnY(Math.PI), move(5, -10, 1));
          put(rightWing, move(-5, 24, -2), turnX(0.26), turnZ(-0.26), turnY(Math.PI), move(-5, -10, 1));
        } else {
          // 披风朝外的一面画在材质的正面上，所以转半圈挂在背后
          put(cape, move(0, 24, -2), turnX(0.12 + reach * 0.35 + breathe), turnY(Math.PI), move(0, -8, 0.5));
        }
      }
    }
  }
  return Viewer;
})();
