// 页面里的交互。接口回来的文字只用 textContent 放进页面，不拼 HTML；
// 例外只有通知正文，服务器已经把里面的 HTML 转义过。
'use strict';

const { page, lines, user, extra } = JSON.parse(document.getElementById('data').textContent);
const token = document.querySelector('meta[name="csrf-token"]').content;
const app = document.getElementById('app');

function t(key, args = {}) {
  // 名字长的先换，免得 `:time` 吃掉 `:times`
  const names = Object.keys(args).sort((a, b) => b.length - a.length);
  return names.reduce((text, name) => text.split(`:${name}`).join(args[name]), lines[key] ?? key);
}

// 建一个元素。属性里的函数当事件，`null`、`false` 的属性和孩子跳过。
function el(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) {
    if (value === null || value === undefined || value === false) continue;
    if (typeof value === 'function') node.addEventListener(name, value);
    else if (name === 'value') node.value = value;
    else node.setAttribute(name, value === true ? '' : value);
  }
  node.append(...children.flat(Infinity).filter((child) => child !== null && child !== undefined && child !== false));
  return node;
}

function toast(text) {
  if (!text) return;
  document.querySelector('.toast')?.remove();
  const node = el('div', { class: 'toast', role: 'status' }, text);
  document.body.append(node);
  setTimeout(() => node.remove(), 4000);
}

// 发请求，返回 { ok, code, message, data, body }。连不上也不抛异常。
async function send(method, url, body) {
  const headers = { Accept: 'application/json', 'X-CSRF-TOKEN': token };
  if (body && !(body instanceof FormData)) {
    headers['Content-Type'] = 'application/json';
    body = JSON.stringify(body);
  }
  let reply, json;
  try {
    reply = await fetch(url, { method, headers, body, credentials: 'same-origin' });
    if (reply.status === 204) return { ok: true };
    json = await reply.json();
  } catch (e) {
    return { ok: false, message: reply ? `${reply.status}` : String(e) };
  }
  if (reply.status === 419) json.message = t('general.csrf');
  return { ok: reply.ok && !json.code, ...json, body: json };
}

// 改东西：不管成没成都把话说出来，返回成没成。
async function change(method, url, body) {
  const reply = await send(method, url, body);
  toast(reply.message);
  return reply.ok ? reply : null;
}

const query = (args) => new URLSearchParams(Object.entries(args).filter(([, v]) => v !== '' && v !== null && v !== undefined));

// ---------------------------------------------------------------- 对话框

// 弹一个框，返回填的值；取消是 null。`fields` 的每项是 { name, label, type, value, options }。
function ask(title, fields = [], note = '') {
  return new Promise((done) => {
    const inputs = fields.map((f) => {
      const input = f.options
        ? el('select', { name: f.name }, f.options.map(([value, text]) => el('option', { value, selected: value === f.value }, text)))
        : el(f.type === 'textarea' ? 'textarea' : 'input', { name: f.name, type: f.type ?? 'text', value: f.value ?? '', required: !f.optional });
      return el('label', { class: 'field' }, f.label ? el('span', {}, f.label) : null, input);
    });
    const form = el('form', { method: 'dialog' }, el('h2', {}, title), note ? el('p', {}, note) : null, inputs,
      el('div', { class: 'row' },
        el('button', { type: 'button', click: () => box.close() }, t('general.cancel')),
        el('button', { class: 'primary', value: 'ok' }, t('general.confirm'))));
    const box = el('dialog', {}, form);
    let answer = null;
    form.addEventListener('submit', () => (answer = Object.fromEntries(new FormData(form))));
    box.addEventListener('close', () => {
      box.remove();
      done(answer);
    });
    document.body.append(box);
    box.showModal();
  });
}

function show(title, ...content) {
  const box = el('dialog', { close: () => box.remove() }, el('h2', {}, title), ...content,
    el('div', { class: 'row' }, el('button', { type: 'button', click: () => box.close() }, t('general.close'))));
  document.body.append(box);
  box.showModal();
  return box;
}

// ---------------------------------------------------------------- 列表

const labels = { prev: () => t('vendor.datatable.prev'), next: () => t('vendor.datatable.next') };

// 一个分页列表：`url(page)` 给网址，`draw(rows)` 给要放进去的元素。返回重新取的函数。
function pager(place, url, draw) {
  let page = 1;
  let turn = 0;
  const load = async (to = page) => {
    const mine = ++turn;
    const reply = await send('GET', url(to));
    // 后发的先回来时，先发的作废
    if (mine !== turn) return;
    if (!reply.body?.data) return void place.replaceChildren(el('p', { class: 'empty' }, reply.message ?? ''));
    const { data, current_page: now, last_page: last, wrong_query: wrong } = reply.body;
    if (!data.length && now > 1) return load(last);
    page = now;
    const button = (label, to, off) => el('button', { type: 'button', disabled: off, click: () => load(to) }, label);
    place.replaceChildren(
      data.length ? draw(data) : el('p', { class: 'empty' }, wrong ? t('site.wrong-query') : t('general.noResult')),
      last > 1 ? el('nav', { class: 'pages' }, button(labels.prev(), now - 1, now <= 1), el('span', {}, `${now} / ${last}`), button(labels.next(), now + 1, now >= last)) : '');
  };
  load(1);
  return load;
}

const table = (heads, rows) => el('div', { class: 'scroll' }, el('table', {},
  el('thead', {}, el('tr', {}, heads.map((head) => el('th', {}, head)))), el('tbody', {}, rows)));
const row = (...cells) => el('tr', {}, cells.map((cell) => el('td', {}, cell)));
const link = (text, click, bad) => el('button', { type: 'button', class: bad ? 'link bad' : 'link', click }, text);

function searchBox(place, reload, hint = '') {
  let timer;
  const input = el('input', { type: 'search', placeholder: hint || t('vendor.datatable.search'), 'aria-label': t('vendor.datatable.search'),
    input: () => { clearTimeout(timer); timer = setTimeout(() => reload(1), 300); } });
  place.append(input);
  return input;
}

// ---------------------------------------------------------------- 材质预览

const loadImage = (url) => new Promise((done, fail) => {
  const image = new Image();
  image.onload = () => done(image);
  image.onerror = fail;
  image.src = url;
});

// 右边的预览框。`textures/<哈希>` 从本站取。
function previewer(place) {
  const stage = el('div', { class: 'stage' });
  const buttons = el('div', { class: 'row' });
  place.append(el('h2', {}, t('general.texturePreview')), stage, buttons);
  const now = { skin: null, cape: null };
  let viewer = null;
  let flat = false;
  const canvas = el('canvas', { role: 'img', 'aria-label': t('general.texturePreview') });
  stage.append(canvas);
  try {
    viewer = new Skin3D(canvas);
  } catch {
    flat = true;
  }
  const drawFlat = () => {
    const pictures = [now.skin, now.cape].filter((x) => x?.hash).map((x) => el('img', { src: `/preview/hash/${x.hash}`, alt: '' }));
    stage.replaceChildren(...(flat ? pictures : [canvas]));
  };
  if (viewer) {
    const motions = ['walk', 'run', 'stand'];
    const backs = ['white', 'gray', 'black'];
    const play = el('button', { type: 'button', click: () => { viewer.playing = !viewer.playing; name(); } });
    const name = () => (play.textContent = t(viewer.playing ? 'general.pauseAnimation' : 'general.playAnimation'));
    name();
    const next = (list, item) => list[(list.indexOf(item) + 1) % list.length];
    buttons.append(play,
      el('button', { type: 'button', click: () => (viewer.motion = next(motions, viewer.motion)) }, t('general.switchAnimation')),
      el('button', { type: 'button', click: () => (viewer.elytra = !viewer.elytra) }, t('general.switchCapeElytra')),
      el('button', { type: 'button', click: () => (stage.dataset.back = next(backs, stage.dataset.back ?? 'white')) }, t('colors.next')),
      el('button', { type: 'button', click: (e) => {
        flat = !flat;
        e.target.textContent = t(flat ? 'user.switch3dPreview' : 'user.switch2dPreview');
        drawFlat();
        // 画布拿下来时画的循环停了，放回去要重新开
        if (!flat) restart();
      } }, t('user.switch2dPreview')));
  }
  const restart = () => {
    const step = (at) => { if (canvas.isConnected) { if (viewer.playing) viewer.time += 1 / 60; viewer.draw(); requestAnimationFrame(step); } };
    requestAnimationFrame(step);
  };
  // `texture` 是 { hash, type } 或 { url, type }，null 是脱掉
  const wear = async (slot, texture) => {
    now[slot] = texture;
    if (flat) drawFlat();
    if (!viewer) return;
    const image = texture ? await loadImage(texture.url ?? `/textures/${texture.hash}`).catch(() => null) : null;
    if (now[slot] !== texture) return;
    if (slot === 'skin') viewer.setSkin(image, texture?.type === 'alex');
    else {
      viewer.setCape(image);
      // 只看披风时转到背后
      if (image && !now.skin) viewer.angle = Math.PI + 0.45;
    }
  };
  return { skin: (texture) => wear('skin', texture), cape: (texture) => wear('cape', texture), show(texture) { return wear(texture.type === 'cape' ? 'cape' : 'skin', texture); } };
}

const kinds = () => [['steve', 'Steve'], ['alex', 'Alex'], ['cape', t('general.cape')]];
const kindName = (type) => Object.fromEntries(kinds())[type];

// ---------------------------------------------------------------- 各页

const pages = {
  dashboard() {
    const draw = async () => {
      const { body } = await send('GET', '/user/score-info');
      if (!body?.user) return;
      const bar = (name, used, rate, unit) => {
        // 照原版：总量是用掉的加上剩下的积分还能换的
        const total = rate > 0 ? used + Math.floor(body.user.score / rate) : null;
        const text = total === null ? `${used}${unit}` : `${used} / ${total}${unit}`;
        return el('p', {}, `${name}: ${text}`, el('progress', { value: used, max: total || 1 }));
      };
      const wait = body.signWait;
      const hours = wait >= 3600;
      const left = hours ? Math.round(wait / 3600) : Math.ceil(wait / 60);
      const sign = el('button', { type: 'button', class: 'primary', disabled: wait > 0, click: async () => {
        await change('POST', '/user/sign');
        draw();
      } }, wait > 0 ? t('user.signRemainingTime', { time: left, unit: t(hours ? 'user.timeUnitHour' : 'user.timeUnitMin') }) : t('user.sign'));
      app.replaceChildren(
        bar(t('user.used.players'), body.usage.players, body.rate.players, ''),
        bar(t('user.used.storage'), body.usage.storage, body.rate.storage, ' KB'),
        el('p', {}, t('user.cur-score')), el('p', { class: 'score' }, String(body.user.score)), sign);
    };
    draw();
  },

  closet() {
    const preview = previewer(document.getElementById('preview'));
    const picked = { skin: null, cape: null };
    let category = 'skin';
    const list = el('div');
    const tabs = el('select', { 'aria-label': t('skinlib.upload.texture-type'), change: (e) => { category = e.target.value; load(1); } },
      el('option', { value: 'skin' }, t('general.skin')), el('option', { value: 'cape' }, t('general.cape')));
    const bar = el('div', { class: 'row' }, tabs);
    app.append(bar, list);
    const search = searchBox(bar, (to) => load(to), t('user.typeToSearch'));
    bar.append(el('a', { class: 'button', href: '/skinlib/upload' }, t('user.closet.upload')));
    const load = pager(list, (to) => `/user/closet/list?${query({ category, q: search.value, page: to, perPage: 12 })}`, (rows) => el('div', { class: 'items' }, rows.map((item) => {
      const { tid, pivot } = item;
      const pick = () => {
        picked[category] = picked[category]?.tid === tid ? null : item;
        preview[category](picked[category]);
        load();
      };
      const more = async () => {
        const act = (key, run) => el('p', {}, el('button', { type: 'button', click: () => { box.close(); run(); } }, t(key)));
        const box = show(pivot.item_name,
          act('user.renameItem', async () => {
            const got = await ask(t('user.renameClosetItem'), [{ name: 'name', value: pivot.item_name }]);
            if (got && (await change('PUT', `/user/closet/${tid}`, got))) load();
          }),
          act('user.removeItem', async () => {
            if ((await ask(t('user.removeFromClosetNotice'))) && (await change('DELETE', `/user/closet/${tid}`))) load();
          }),
          category === 'skin' && act('user.setAsAvatar', async () => {
            if (await ask(t('user.setAvatar'), [], t('user.setAvatarNotice'))) change('POST', '/user/profile/avatar', { tid });
          }),
          el('p', {}, el('a', { href: `/skinlib/show/${tid}` }, t('user.viewInSkinlib'))));
      };
      return el('div', { class: picked[category]?.tid === tid ? 'item picked' : 'item' },
        el('button', { type: 'button', class: 'pic', click: pick, 'aria-pressed': String(picked[category]?.tid === tid) }, el('img', { src: `/preview/${tid}`, alt: pivot.item_name, loading: 'lazy' })),
        el('div', { class: 'info' }, el('span', { class: 'name' }, pivot.item_name), el('span', { class: 'tag' }, kindName(item.type)),
          el('button', { type: 'button', class: 'plain', 'aria-label': t('general.more'), title: t('general.more'), click: more }, '⋯')));
    })));
    document.getElementById('preview').append(el('div', { class: 'row' },
      el('button', { type: 'button', class: 'primary', click: async () => {
        if (!picked.skin && !picked.cape) return toast(t('user.emptySelectedTexture'));
        const { body } = await send('GET', '/user/player/list');
        if (!Array.isArray(body)) return;
        if (!body.length) return toast(t('user.closet.use-as.empty'));
        const got = await ask(t('user.closet.use-as.title'), [{ name: 'pid', options: body.map((p) => [String(p.pid), p.name]) }]);
        if (got) change('PUT', `/user/player/${got.pid}/textures`, { skin: picked.skin?.tid, cape: picked.cape?.tid });
      } }, t('user.useAs')),
      el('button', { type: 'button', click: () => {
        for (const slot of ['skin', 'cape']) { picked[slot] = null; preview[slot](null); }
        load();
      } }, t('user.resetSelected'))));
  },

  players() {
    const preview = previewer(document.getElementById('preview'));
    let picked = null;
    const list = el('div');
    const load = async () => {
      const { body } = await send('GET', '/user/player/list');
      if (!Array.isArray(body)) return;
      const pick = async (player) => {
        picked = player.pid;
        load();
        for (const slot of ['skin', 'cape']) {
          const tid = player[`tid_${slot}`];
          const info = tid ? (await send('GET', `/skinlib/info/${tid}`)).body : null;
          if (picked !== player.pid) return;
          preview[slot](info?.hash ? info : null);
        }
      };
      list.replaceChildren(body.length ? table(['PID', t('general.player.player-name'), t('user.player.operation')], body.map((player) => {
        const line = row(String(player.pid), link(player.name, () => pick(player)), [
          link(t('user.player.edit-pname'), async () => {
            const got = await ask(t('user.changePlayerName'), [{ name: 'name', value: player.name }], `${extra.rule} ${extra.length}`);
            if (got && (await change('PUT', `/user/player/${player.pid}/name`, got))) load();
          }),
          link(t('user.player.delete-texture'), async () => {
            const got = await ask(t('user.chooseClearTexture'), [{ name: 'type', options: [['skin', t('general.skin')], ['cape', t('general.cape')], ['both', `${t('general.skin')} + ${t('general.cape')}`]] }]);
            if (!got) return;
            const type = got.type === 'both' ? ['skin', 'cape'] : [got.type];
            const done = await change('DELETE', `/user/player/${player.pid}/textures`, { type });
            if (done) pick(done.data);
          }),
          link(t('user.player.delete-player'), async () => {
            if ((await ask(t('user.deletePlayer'), [], `${player.name}: ${t('user.deletePlayerNotice')}`)) && (await change('DELETE', `/user/player/${player.pid}`))) load();
          }, true),
        ]);
        if (player.pid === picked) line.className = 'picked';
        return line;
      })) : el('p', { class: 'empty' }, t('general.noResult')));
      if (picked === null && body.length) pick(body[0]);
    };
    app.append(el('div', { class: 'row' }, el('button', { type: 'button', class: 'primary', click: async () => {
      const got = await ask(t('user.player.add-player'), [{ name: 'name', label: t('general.player.player-name') }], `${extra.rule} ${extra.length} ${extra.cost}`);
      if (got && (await change('POST', '/user/player', got))) load();
    } }, t('user.player.add-player'))), list);
    load();
  },

  profile() {
    document.getElementById('reset-avatar').addEventListener('click', async () => {
      if ((await ask(t('user.resetAvatarConfirm'))) && (await change('POST', '/user/profile/avatar', { tid: 0 }))) setTimeout(() => location.reload(), 800);
    });
  },

  oauth() {
    const apps = el('div');
    const granted = el('div');
    const none = () => el('p', { class: 'empty' }, t('general.noResult'));
    const load = async () => {
      const { body } = await send('GET', '/oauth/clients');
      if (!Array.isArray(body)) return;
      const edit = async (item, name, title) => {
        const got = await ask(t(title), [{ name, value: item[name] }]);
        if (got && (await change('PUT', `/oauth/clients/${item.id}`, { name: item.name, redirect: item.redirect, ...got }))) load();
      };
      apps.replaceChildren(body.length ? table(['id', 'name', 'secret', 'redirect'].map((key) => t(`user.oauth.${key}`)).concat(t('admin.operationsTitle')), body.map((item) =>
        row(String(item.id), item.name, el('code', {}, item.secret ?? ''), item.redirect, [
          link(t('user.oauth.modifyName'), () => edit(item, 'name', 'user.oauth.name')),
          link(t('user.oauth.modifyUrl'), () => edit(item, 'redirect', 'user.oauth.redirect')),
          link(t('site.delete'), async () => {
            if ((await ask(item.name, [], t('user.oauth.confirmRemove'))) && (await change('DELETE', `/oauth/clients/${item.id}`))) load(), loadGranted();
          }, true),
        ]))) : none());
    };
    const loadGranted = async () => {
      const { body } = await send('GET', '/oauth/tokens');
      if (!Array.isArray(body)) return;
      granted.replaceChildren(body.length ? table([t('user.oauth.name'), t('site.scopes'), t('site.granted-at'), t('admin.operationsTitle')], body.map((item) =>
        row(item.client?.name ?? '', item.scopes.join(' '), item.created_at, link(t('site.revoke'), async () => {
          if ((await ask(item.client?.name ?? '', [], t('site.revoke-confirm'))) && (await change('DELETE', `/oauth/tokens/${item.id}`))) loadGranted();
        }, true)))) : none());
    };
    app.append(el('div', { class: 'row' }, el('button', { type: 'button', class: 'primary', click: async () => {
      const got = await ask(t('user.oauth.create'), ['name', 'redirect'].map((name) => ({ name, label: t(`user.oauth.${name}`) })));
      if (got && (await change('POST', '/oauth/clients', got))) load();
    } }, t('user.oauth.create'))), apps, el('h2', {}, t('site.granted-apps')), granted);
    load();
    loadGranted();
  },

  ygg() {
    const button = document.getElementById('ygg-dnd');
    const { url } = button.dataset;
    button.addEventListener('click', () => navigator.clipboard?.writeText(url).then(() => toast(url)));
    // authlib-injector 的约定：启动器从拖过去的文字里认出认证服务器
    button.addEventListener('dragstart', (e) => {
      e.dataTransfer.setData('text/plain', `authlib-injector:yggdrasil-server:${encodeURIComponent(url)}`);
      e.dataTransfer.dropEffect = 'copy';
    });
  },

  'ygg-log'() {
    const heads = ['#', extra.action, extra.all && 'UID', extra.all && t('general.user.email'), t('general.player.player-name'), 'IP', extra.time].filter(Boolean);
    pager(app, (to) => `${extra.list}?page=${to}`, (rows) => table(heads, rows.map((log) => row(...[
      String(log.id), extra.actions[log.action] ?? log.action, extra.all && String(log.uid), extra.all && (log.email ?? ''), log.player_name ?? '', log.ip, log.time,
    ].filter((cell) => cell !== false)))));
  },

  skinlib() {
    const args = new URLSearchParams(location.search);
    const state = { filter: args.get('filter') ?? 'skin', uploader: args.get('uploader') ?? '', sort: args.get('sort') ?? 'time' };
    let mine = new Set();
    const list = el('div');
    const bar = el('div', { class: 'row' });
    app.append(bar, list);
    const choose = (name, label, options) => {
      const select = el('select', { 'aria-label': label, change: (e) => { state[name] = e.target.value; load(1); } },
        options.map(([value, text]) => el('option', { value, selected: value === state[name] }, text)));
      bar.append(select);
      return select;
    };
    const filter = choose('filter', t('skinlib.upload.texture-type'), ['skin', 'steve', 'alex', 'cape'].map((f) => [f, `${t(f === 'cape' ? 'general.cape' : 'general.skin')}${f === 'cape' ? '' : t(`skinlib.filter.${f}`)}`]));
    const sort = choose('sort', t('skinlib.sort.title'), [['time', t('skinlib.sort.time')], ['likes', t('skinlib.sort.likes')]]);
    const who = el('span', { class: 'tag' });
    const search = searchBox(bar, (to) => load(to));
    search.value = args.get('keyword') ?? '';
    bar.append(who);
    if (user) bar.append(
      el('button', { type: 'button', click: () => { state.uploader = String(user.uid); load(1); } }, t('skinlib.seeMyUpload')),
      el('a', { class: 'button', href: '/skinlib/upload' }, t('user.closet.upload')));
    bar.append(el('button', { type: 'button', click: () => {
      Object.assign(state, { filter: 'skin', uploader: '', sort: 'time' });
      [filter.value, sort.value, search.value] = ['skin', 'time', ''];
      load(1);
    } }, t('skinlib.reset')));
    const load = pager(list, (to) => {
      who.textContent = state.uploader ? t('skinlib.filter.uploader', { uid: state.uploader }) : t('skinlib.filter.allUsers');
      const args = query({ ...state, keyword: search.value });
      history.replaceState(null, '', `?${args}`);
      args.set('page', to);
      return `/skinlib/list?${args}`;
    }, (rows) => el('div', { class: 'items' }, rows.map((item) => el('div', { class: 'item' },
      el('a', { href: `/skinlib/show/${item.tid}` }, el('img', { src: `/preview/${item.tid}`, alt: item.name, loading: 'lazy' })),
      el('div', { class: 'info' }, el('span', { class: 'name' }, item.name), el('span', { class: 'tag' }, kindName(item.type)),
        !item.public && el('span', { class: 'tag' }, t('skinlib.private')),
        like(item, mine, load))))));
    if (user) send('GET', '/user/closet/ids').then(({ body }) => { if (Array.isArray(body)) { mine = new Set(body); load(); } });
  },

  texture() {
    const preview = previewer(document.getElementById('preview'));
    const tex = extra;
    preview.show(tex);
    const edit = (label, title, field, url) => tex.mine && el('button', { type: 'button', class: 'link', click: async () => {
      const got = await ask(title, [field]);
      if (got && (await change('PUT', `/texture/${tex.tid}/${url}`, got))) setTimeout(() => location.reload(), 600);
    } }, label);
    const mine = new Set(tex.in_closet ? [tex.tid] : []);
    const line = (name, ...value) => el('tr', {}, el('th', {}, name), el('td', {}, value));
    const likes = el('td', {}, String(tex.likes));
    const actions = el('div', { class: 'row' });
    const redraw = () => {
      likes.textContent = String(tex.likes);
      actions.replaceChildren(...[
        user ? like(tex, mine, redraw, true) : el('a', { class: 'button', href: '/auth/login' }, t('skinlib.show.anonymous')),
        user && mine.has(tex.tid) && el('button', { type: 'button', click: async () => {
          const { body } = await send('GET', '/user/player/list');
          if (!Array.isArray(body) || !body.length) return toast(t('user.closet.use-as.empty'));
          const got = await ask(t('user.closet.use-as.title'), [{ name: 'pid', options: body.map((p) => [String(p.pid), p.name]) }]);
          if (got) change('PUT', `/user/player/${got.pid}/textures`, { [tex.type === 'cape' ? 'cape' : 'skin']: tex.tid });
        } }, t('skinlib.apply')),
        tex.download && el('a', { class: 'button', href: `/raw/${tex.tid}`, download: `${tex.name}.png` }, t('skinlib.show.download')),
        user && el('button', { type: 'button', click: async () => {
          const note = tex.report > 0 ? t('skinlib.report.positive', { score: tex.report }) : tex.report < 0 ? t('skinlib.report.negative', { score: -tex.report }) : '';
          const got = await ask(t('skinlib.report.title'), [{ name: 'reason', label: t('skinlib.report.reason'), type: 'textarea' }], note);
          if (got) change('POST', '/skinlib/report', { tid: tex.tid, reason: got.reason });
        } }, t('skinlib.report.title')),
      ].filter(Boolean));
    };
    redraw();
    app.append(el('section', { class: 'card' }, el('h2', {}, t('skinlib.show.detail')), actions, el('table', {},
      line(t('skinlib.show.name'), tex.name, ' ', edit(t('skinlib.show.edit'), t('skinlib.setNewTextureName'), { name: 'name', value: tex.name }, 'name')),
      line(t('skinlib.show.model'), kindName(tex.type), ' ', edit(t('skinlib.show.edit'), t('skinlib.setNewTextureModel'), { name: 'type', value: tex.type, options: kinds() }, 'type')),
      line('Hash', el('code', {}, tex.hash)),
      line(t('skinlib.show.size'), `${tex.size} KB`),
      el('tr', {}, el('th', {}, t('skinlib.show.likes')), likes),
      line(t('skinlib.show.uploader'), tex.uploader_exists ? el('a', { href: `/skinlib?filter=${tex.type === 'cape' ? 'cape' : 'skin'}&uploader=${tex.uploader}` }, tex.nickname) : tex.nickname, tex.staff ? [' ', el('span', { class: 'tag' }, 'STAFF')] : null),
      line(t('skinlib.show.upload-at'), tex.upload_at))));
    if (tex.mine) app.append(el('section', { class: 'card' }, el('p', {}, t('skinlib.show.manage-notice')), el('div', { class: 'row' },
      el('button', { type: 'button', click: async () => {
        if ((await ask(t(tex.public ? 'skinlib.setPrivateNotice' : 'skinlib.setPublicNotice'))) && (await change('PUT', `/texture/${tex.tid}/privacy`))) setTimeout(() => location.reload(), 600);
      } }, t(tex.public ? 'skinlib.setAsPrivate' : 'skinlib.setAsPublic')),
      el('button', { type: 'button', class: 'bad', click: async () => {
        if ((await ask(t('skinlib.deleteNotice'))) && (await change('DELETE', `/texture/${tex.tid}`))) setTimeout(() => (location.href = '/skinlib'), 600);
      } }, t('skinlib.show.delete-texture')))));
  },

  upload() {
    const preview = previewer(document.getElementById('preview'));
    const field = (label, input) => el('label', { class: 'field' }, el('span', {}, label), input);
    const name = el('input', { name: 'name', required: true, maxlength: 255 });
    const type = el('select', { name: 'type', change: () => look() }, kinds().map(([value, text]) => el('option', { value }, text)));
    const file = el('input', { name: 'file', type: 'file', accept: 'image/png,.png', required: true, change: () => {
      if (file.files[0] && !name.value) name.value = file.files[0].name.replace(/\.png$/i, '');
      look();
    } });
    const secret = el('input', { type: 'checkbox', change: () => cost() });
    const costs = el('p', { class: 'hint' });
    const note = el('p', { class: 'hint' });
    let url = null;
    const look = () => {
      cost();
      if (url) URL.revokeObjectURL(url);
      url = file.files[0] ? URL.createObjectURL(file.files[0]) : null;
      preview.skin(url && type.value !== 'cape' ? { url, type: type.value } : null);
      preview.cape(url && type.value === 'cape' ? { url, type: 'cape' } : null);
    };
    const cost = () => {
      note.textContent = secret.checked ? `${t('skinlib.upload.privacy-notice')} ${extra.private_notice}` : extra.award > 0 ? t('skinlib.upload.award', { score: extra.award }) : '';
      const kb = file.files[0] ? Math.ceil(file.files[0].size / 1024) : 0;
      costs.textContent = kb ? t('skinlib.upload.cost', { score: kb * (secret.checked ? extra.private : extra.public) + extra.closet }) : '';
    };
    const button = el('button', { class: 'primary' }, t('skinlib.upload.button'));
    app.append(el('form', { class: 'card', submit: async (e) => {
      e.preventDefault();
      if (!file.files[0]) return toast(t('skinlib.emptyUploadFile'));
      const body = new FormData();
      for (const [key, value] of [['name', name.value], ['type', type.value], ['public', secret.checked ? '0' : '1'], ['file', file.files[0]]]) body.append(key, value);
      button.disabled = true;
      button.textContent = t('skinlib.uploading');
      const reply = await send('POST', '/texture', body);
      button.disabled = false;
      button.textContent = t('skinlib.upload.button');
      toast(reply.message);
      // 已经有一样的时也带着编号，去看那一个
      if (reply.data?.tid) setTimeout(() => (location.href = `/skinlib/show/${reply.data.tid}`), 900);
    } }, field(t('skinlib.upload.texture-name'), name), el('p', { class: 'hint' }, extra.rule), field(t('skinlib.upload.texture-type'), type),
      field(t('skinlib.upload.select-file'), file), el('label', { class: 'check' }, secret, el('span', {}, t('skinlib.upload.set-as-private'))), note, costs, button));
    cost();
  },

  async admin() {
    const receiver = document.querySelector('select[name="receiver"]');
    const fit = () => document.querySelectorAll('[data-for]').forEach((label) => {
      label.hidden = label.dataset.for !== receiver.value;
      label.querySelector('input').required = !label.hidden;
    });
    receiver.addEventListener('change', fit);
    fit();
    const { body } = await send('GET', '/admin/chart');
    if (body?.xAxis) chart(document.getElementById('chart'), body);
  },

  'admin-users'() {
    const permissions = { '-1': t('admin.banned'), 0: t('admin.normal'), 1: t('admin.admin'), 2: t('admin.superAdmin') };
    const bar = el('div', { class: 'row' });
    const list = el('div');
    app.append(bar, list);
    const search = searchBox(bar, (to) => load(to), 'score>500 sort:-score');
    const load = pager(list, (to) => `/admin/users/list?${query({ q: search.value, page: to })}`, (rows) =>
      table(['UID', t('general.user.email'), t('general.user.nickname'), t('general.user.score'), t('admin.permission'), t('admin.verification'), t('general.user.register-at'), t('admin.operationsTitle')], rows.map((u) => {
        const edit = (key, title, field, url) => el('p', {}, el('button', { type: 'button', click: async () => {
          box.close();
          const got = await ask(title, [field]);
          if (got && (await change('PUT', `/admin/users/${u.uid}/${url}`, got))) load();
        } }, t(key)));
        let box;
        const choices = [[-1, t('admin.banned')], [0, t('admin.normal')], [1, t('admin.admin')]].map(([n, text]) => [String(n), text]);
        const more = () => (box = show(u.nickname || u.email,
          edit('admin.changeEmail', t('admin.newUserEmail'), { name: 'email', type: 'email', value: u.email }, 'email'),
          el('p', {}, el('button', { type: 'button', click: async () => { box.close(); if (await change('PUT', `/admin/users/${u.uid}/verification`)) load(); } }, t('admin.toggleVerification'))),
          edit('admin.changeNickName', t('admin.newUserNickname'), { name: 'nickname', value: u.nickname }, 'nickname'),
          edit('admin.changePassword', t('admin.newUserPassword'), { name: 'password', type: 'password' }, 'password'),
          edit('admin.changeScore', t('admin.newScore'), { name: 'score', type: 'number', value: u.score }, 'score'),
          edit('admin.changePermission', t('admin.newPermission'), { name: 'permission', value: String(u.permission), options: choices }, 'permission'),
          el('p', {}, el('a', { href: `/skinlib?uploader=${u.uid}` }, t('general.skinlib'))),
          el('p', {}, el('button', { type: 'button', class: 'bad', click: async () => {
            box.close();
            if ((await ask(t('admin.deleteUserNotice'), [], u.email)) && (await change('DELETE', `/admin/users/${u.uid}`))) load();
          } }, t('admin.deleteUser')))));
        return row(String(u.uid), u.email, u.nickname, String(u.score), permissions[u.permission], t(u.verified ? 'admin.verified' : 'admin.unverified'), u.register_at, link(t('general.more'), more));
      })));
  },

  'admin-players'() {
    const bar = el('div', { class: 'row' });
    const list = el('div');
    app.append(bar, list);
    const search = searchBox(bar, (to) => load(to), 'uid:1');
    const load = pager(list, (to) => `/admin/players/list?${query({ q: search.value, page: to })}`, (rows) =>
      table(['PID', t('general.player.player-name'), t('general.player.owner'), t('general.player.previews'), t('general.player.last-modified'), t('admin.operationsTitle')], rows.map((p) => {
        const put = async (title, fields, url, note) => {
          const got = await ask(title, fields, note);
          if (got && (await change('PUT', `/admin/players/${p.pid}/${url}`, got))) load();
        };
        const pictures = [p.tid_skin, p.tid_cape].filter(Boolean).map((tid) => el('a', { href: `/skinlib/show/${tid}` }, el('img', { src: `/preview/${tid}`, alt: String(tid), height: 64, loading: 'lazy' })));
        return row(String(p.pid), p.name, String(p.uid), pictures, p.last_modified, [
          link(t('admin.changeTexture'), () => put(t('admin.changeTexture'), [
            { name: 'type', label: t('admin.textureType'), options: [['skin', t('general.skin')], ['cape', t('general.cape')]] },
            { name: 'tid', label: t('report.tid'), type: 'number', value: 0 }], 'textures', t('admin.pidNotice'))),
          link(t('admin.changePlayerName'), () => put(t('admin.changePlayerNameNotice'), [{ name: 'player_name', value: p.name }], 'name')),
          link(t('admin.changeOwner'), () => put(t('admin.changePlayerOwner'), [{ name: 'uid', type: 'number', value: p.uid }], 'owner')),
          link(t('admin.deletePlayer'), async () => {
            if ((await ask(t('admin.deletePlayerNotice'), [], p.name)) && (await change('DELETE', `/admin/players/${p.pid}`))) load();
          }, true),
        ]);
      })));
  },

  'admin-reports'() {
    const bar = el('div', { class: 'row' });
    const list = el('div');
    app.append(bar, list);
    const search = searchBox(bar, (to) => load(to), 'status:0');
    const load = pager(list, (to) => `/admin/reports/list?${query({ q: search.value, page: to })}`, (rows) => el('div', { class: 'items' }, rows.map((r) => {
      const act = (key, action, bad) => link(t(key), async () => {
        if (await change('PUT', `/admin/reports/${r.id}`, { action })) load();
      }, bad);
      const person = (who, uid) => `${who?.nickname ?? '?'} (UID ${uid})`;
      return el('div', { class: 'item' },
        el('a', { href: `/skinlib/show/${r.tid}` }, r.texture ? el('img', { src: `/preview/${r.tid}`, alt: r.texture.name, loading: 'lazy' }) : el('span', { class: 'empty' }, `#${r.tid}`)),
        el('div', { class: 'info' }, el('span', { class: 'tag' }, t(`report.status.${r.status}`)), el('span', { class: 'tag' }, r.report_at)),
        el('div', { class: 'info' }, `${t('report.reporter')}: ${person(r.informer, r.reporter)}`),
        el('div', { class: 'info' }, `${t('skinlib.show.uploader')}: ${person(r.texture_uploader, r.uploader)}`),
        el('div', { class: 'info' }, el('span', { class: 'name' }, `${t('report.reason')}: ${r.reason}`)),
        el('div', { class: 'info' }, act('report.delete', 'delete', true), act('report.ban', 'ban', true), act('report.reject', 'reject')));
    })));
  },

  i18n() {
    const load = pager(app, (to) => `/admin/i18n/list?page=${to}`, (rows) =>
      table([t('admin.i18n.group'), t('admin.i18n.key'), t('admin.i18n.text'), t('admin.operationsTitle')], rows.map((l) => row(l.group, l.key, l.text ?? t('admin.i18n.empty'), [
        link(t('admin.i18n.modify'), async () => {
          const got = await ask(t('admin.i18n.updating'), [{ name: 'text', type: 'textarea', value: l.text ?? '' }]);
          if (got && (await change('PUT', `/admin/i18n/${l.id}`, got))) load();
        }),
        link(t('admin.i18n.delete'), async () => {
          if ((await ask(t('admin.i18n.confirmDelete'))) && (await change('DELETE', `/admin/i18n/${l.id}`))) load();
        }, true),
      ]))));
  },

  options() {
    document.getElementById('clear-cache')?.addEventListener('click', () => change('DELETE', '/admin/cache'));
  },

  home() {
    const bar = document.querySelector('.bar.clear');
    if (!bar) return;
    const fit = () => bar.classList.toggle('solid', scrollY > innerHeight * 0.6);
    addEventListener('scroll', fit, { passive: true });
    fit();
  },
};

// 收藏按钮，`mine` 是衣柜里有的编号。
function like(item, mine, redraw, wide) {
  const has = mine.has(item.tid);
  const label = t(!user ? 'skinlib.anonymous' : has ? 'skinlib.removeFromCloset' : 'skinlib.addToCloset');
  return el('button', { type: 'button', class: wide ? 'primary' : 'plain', title: label, 'aria-label': label, disabled: !user, click: async () => {
    if (has) {
      if (!(await ask(t('user.removeFromClosetNotice')))) return;
      if (!(await change('DELETE', `/user/closet/${item.tid}`))) return;
      mine.delete(item.tid);
      item.likes--;
    } else {
      const got = await ask(t('skinlib.setItemName'), [{ name: 'name', value: item.name }], t('skinlib.applyNotice'));
      if (!got || !(await change('POST', '/user/closet', { tid: item.tid, name: got.name }))) return;
      mine.add(item.tid);
      item.likes++;
    }
    redraw();
  } }, wide ? label : `${has ? '♥' : '♡'} ${item.likes}`);
}

// 折线图：最近 31 天两条线。
function chart(place, { labels: names, xAxis, data }) {
  const svg = (tag, attrs, ...children) => {
    const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [name, value] of Object.entries(attrs)) node.setAttribute(name, value);
    node.append(...children);
    return node;
  };
  const [w, h, left, bottom] = [760, 240, 34, 24];
  const top = Math.max(4, ...data.flat());
  const x = (i) => left + 6 + (i * (w - left - 26)) / (xAxis.length - 1);
  const y = (n) => 10 + (h - bottom - 10) * (1 - n / top);
  const root = svg('svg', { viewBox: `0 0 ${w} ${h}`, role: 'img', 'aria-label': names.join(', ') });
  for (let i = 0; i <= 4; i++) {
    const n = (top * i) / 4;
    root.append(svg('line', { class: 'grid-line', x1: left, x2: w, y1: y(n), y2: y(n) }), svg('text', { x: left - 6, y: y(n) + 4, 'text-anchor': 'end' }, String(Math.round(n * 10) / 10)));
  }
  xAxis.forEach((day, i) => { if (i % 5 === 0) root.append(svg('text', { x: x(i), y: h - 6, 'text-anchor': 'middle' }, day.slice(5))); });
  data.forEach((line, k) => {
    const kind = 'ab'[k];
    root.append(svg('polyline', { class: kind, points: line.map((n, i) => `${x(i)},${y(n)}`).join(' ') }));
    line.forEach((n, i) => root.append(svg('circle', { class: kind, cx: x(i), cy: y(n), r: 3 }, svg('title', {}, `${xAxis[i]}  ${names[k]}: ${n}`))));
  });
  place.replaceChildren(el('div', { class: 'keys' }, names.map((name, k) => el('span', {}, el('i', { class: 'ab'[k] }), name))), root);
}

// ---------------------------------------------------------------- 每页都有的

// 带 data-ajax 的表单：用 JSON 提交，结果写在按钮上面。
function submitForm(form) {
  const message = form.querySelector('.message');
  const say = (text, good) => {
    if (!message) return toast(text);
    message.textContent = text;
    message.classList.toggle('good', good);
    message.hidden = !text;
  };
  return async (e) => {
    e?.preventDefault();
    const body = Object.fromEntries(new FormData(form));
    const robot = form.querySelector('.g-recaptcha');
    if (robot) {
      body.captcha = body['g-recaptcha-response'];
      delete body['g-recaptcha-response'];
      if (!body.captcha && robot.dataset.size === 'invisible') {
        window.recaptchaDone = () => submitForm(form)();
        return void window.grecaptcha?.execute();
      }
    }
    if ('confirm' in body && body.confirm !== (body.new_password ?? body.password)) return say(t('auth.invalidConfirmPwd'), false);
    delete body.confirm;
    const button = form.querySelector('button:not([type="button"])');
    button.disabled = true;
    const reply = await send('POST', form.getAttribute('action'), body);
    button.disabled = false;
    say(reply.message, reply.ok);
    if (reply.ok) {
      const next = reply.data?.redirectTo ?? form.dataset.next;
      if (next) setTimeout(() => (location.href = next), 700);
      return;
    }
    form.querySelector('[data-captcha]')?.click();
    if (robot) window.grecaptcha?.reset();
    // 错多了要验证码，这一页还没有它的框
    if (reply.data?.login_fails > 3 && !robot && !form.querySelector('[data-captcha]')) {
      say(`${reply.message} ${t('auth.tooManyFails.captcha')}`, false);
      setTimeout(() => location.reload(), 1500);
    }
  };
}

document.querySelectorAll('form[data-ajax]').forEach((form) => form.addEventListener('submit', submitForm(form)));
window.recaptchaDone ??= () => {};
document.querySelectorAll('[data-captcha]').forEach((image) => image.addEventListener('click', (e) => {
  e.preventDefault();
  image.src = `/auth/captcha?${Date.now()}`;
  const input = image.closest('form').querySelector('[name="captcha"]');
  input.value = '';
}));
document.querySelector('[data-dark]')?.addEventListener('click', async () => {
  if ((await send('PUT', '/user/dark-mode')).ok) document.documentElement.classList.toggle('dark');
});
// 点别处收起菜单
document.addEventListener('click', (e) => document.querySelectorAll('.menu[open]').forEach((menu) => { if (!menu.contains(e.target)) menu.open = false; }));

const notices = document.getElementById('notices');
async function loadNotices() {
  const { body } = await send('GET', '/user/notifications');
  if (!Array.isArray(body)) return;
  const badge = notices.querySelector('summary b');
  badge.textContent = String(body.length);
  badge.hidden = !body.length;
  if (!body.length) return;
  notices.querySelector('div').replaceChildren(...body.map((n) => el('button', { type: 'button', class: 'plain', click: async () => {
    const reply = await send('POST', `/user/notifications/${n.id}`);
    if (!reply.ok) return toast(reply.message);
    const content = el('div');
    // 服务器转好的 Markdown，里面夹的 HTML 已经转义
    content.innerHTML = reply.body.content;
    show(reply.body.title, content, el('p', { class: 'hint' }, reply.body.time)).addEventListener('close', () => location.reload());
  } }, n.title)));
}
if (notices) loadNotices();

// 窄屏上菜单横着排，当前这一项要看得见
const side = document.querySelector('.side');
const here = side?.querySelector('[aria-current]');
if (here) side.scrollLeft = here.offsetLeft - (side.clientWidth - here.offsetWidth) / 2;

pages[page]?.();
