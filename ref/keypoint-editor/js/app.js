(function () {
  "use strict";

  /* ============================================================
     KEYPOINT EDITOR — interaction logic
     State drives the DOM. The DOM only ever carries semantic
     state classes (.is-active / .is-on / .is-off / .is-saved),
     never raw utility strings — so styling stays in the CSS.
     ============================================================ */

  /* ---- keypoint model (single source of truth) ---- */
  const KP = {
    eye:      { name: 'eye',      tone: 'secondary', x: 51, y: 41, conf: 1.00, xy: '978,581', placed: true, bg: '50% 40%' },
    ear:      { name: 'ear',      tone: 'warn',      x: 49, y: 42, conf: 1.00, xy: '928,593', placed: true, bg: '48% 42%' },
    c7:       { name: 'c7',       tone: 'error',     x: 48, y: 43, conf: 0.73, xy: '902,605', placed: true, bg: '47% 43%' },
    shoulder: { name: 'shoulder', tone: 'secondary', conf: 0, placed: false },
    elbow:    { name: 'elbow',    tone: 'secondary', conf: 0, placed: false },
    wrist:    { name: 'wrist',    tone: 'secondary', conf: 0, placed: false },
  };
  const ORDER = ['eye', 'ear', 'c7', 'shoulder', 'elbow', 'wrist'];
  const TONE_STROKE = { secondary: '#67df70', warn: '#facc15', error: '#ffb4ab' };
  const CLS_NAME = { '1': 'Natural', '2': 'Flexion', '3': 'Extension', '0': '—' };

  const state = {
    active: 'eye',
    checked: new Set(ORDER.filter(k => KP[k].placed)),
    cls: '1',
    frame: 21,
    total: 601,
    dirty: true,
    hist: [],
    future: [],
  };

  const $ = s => document.querySelector(s);
  const list    = $('#kp-list');
  const reticle = $('#active-reticle');
  const mag     = $('#mag-view');

  /* ---- render table rows ---- */
  function confBar(c) {
    if (c <= 0) return '';
    const pct = Math.round(c * 100);
    const mod = c >= 0.9 ? 'good' : (c >= 0.5 ? 'warn' : 'bad');
    return `<div class="conf-bar"><div class="conf-bar__fill conf-bar__fill--${mod}" style="height:${pct}%"></div></div>`;
  }

  function renderRows() {
    list.innerHTML = ORDER.map(k => {
      const p = KP[k];
      const placed = p.placed;
      const off = !state.checked.has(k);
      const confTxt = placed ? p.conf.toFixed(2) : '0.00';
      const xy = placed ? p.xy : '---,---';
      const kpTone   = placed ? 'tone-' + p.tone : 'tone-muted';
      const xyTone   = placed ? 'tone-on' : 'tone-outline';
      const confTone = placed ? (p.conf >= 0.9 ? 'tone-secondary' : 'tone-error') : 'tone-outline';
      return `<div class="kp-row${off ? ' is-off' : ''}" data-kp="${k}">
        <div class="kp-row__check"><input class="kp-check" type="checkbox" data-kp="${k}"${off ? '' : ' checked'} /></div>
        <div class="kp-row__kp ${kpTone}">${k}</div>
        <div class="kp-row__xy ${xyTone}">${xy}</div>
        <div class="kp-row__conf ${confTone}">${confBar(p.conf)}${confTxt}</div>
      </div>`;
    }).join('');
  }
  renderRows();

  /* ---- core actions ---- */
  function setActive(k) {
    if (!KP[k]) return;
    state.active = k;
    const p = KP[k];

    document.querySelectorAll('.kp-row').forEach(r =>
      r.classList.toggle('is-active', r.dataset.kp === k));

    if (p.placed) {
      reticle.setAttribute('cx', p.x);
      reticle.setAttribute('cy', p.y);
      reticle.setAttribute('stroke', TONE_STROKE[p.tone] || TONE_STROKE.secondary);
      reticle.style.display = '';
      mag.style.backgroundPosition = (p.bg || (p.x + '% ' + p.y + '%'));
    } else {
      reticle.style.display = 'none';
    }

    $('#inspector-label').textContent = 'Inspector: ' + k;
    document.querySelectorAll('.kp-flabel').forEach(l =>
      l.classList.toggle('is-on', l.dataset.kp === k));

    const row = document.querySelector('.kp-row[data-kp="' + k + '"]');
    if (row) row.scrollIntoView({ block: 'nearest' });
  }

  function snapshot() {
    return JSON.stringify({ cls: state.cls, checked: [...state.checked], frame: state.frame });
  }
  function pushHist() {
    state.hist.push(snapshot());
    if (state.hist.length > 50) state.hist.shift();
    state.future.length = 0;
    updateUndo();
  }
  function applySnap(s) {
    const o = JSON.parse(s);
    state.cls = o.cls;
    state.checked = new Set(o.checked);
    state.frame = o.frame;
  }
  function updateUndo() {
    $('#btn-undo').disabled = state.hist.length === 0;
    $('#btn-redo').disabled = state.future.length === 0;
  }

  function setClass(c, record = true) {
    if (record) pushHist();
    state.cls = c;
    document.querySelectorAll('.class-btn').forEach(b =>
      b.classList.toggle('is-active', b.dataset.cls === c));
    $('#cls-readout').textContent = '[' + c + ': ' + CLS_NAME[c] + ']';
    markDirty(true);
  }

  function markDirty(d) {
    state.dirty = d;
    const f = $('#dirty-flag');
    f.textContent = d ? '[unsaved]' : '[saved]';
    f.classList.toggle('is-saved', !d);
  }

  function setFrame(n) {
    state.frame = Math.max(1, Math.min(state.total, n));
    $('#frame-counter').textContent = state.frame + ' / ' + state.total;
    $('#lat').textContent = (12 + Math.floor(Math.random() * 7));
  }

  function confirmFrame() {
    pushHist();
    const left = Math.max(0, (parseInt($('#unchecked-count').textContent, 10) || 0) - 1);
    $('#unchecked-count').textContent = left;
    const btn = $('#btn-confirm');
    btn.classList.remove('flash');
    void btn.offsetWidth;       /* restart the animation */
    btn.classList.add('flash');
    setFrame(state.frame + 1);
    flashStatus('FRAME_CONFIRMED');
  }

  function flashStatus(msg) {
    const s = $('#sys-status');
    if (!s) return;             /* footer status is optional */
    const html = s.innerHTML;
    s.innerHTML = '<span class="status-dot status-dot--sm"></span> ' + msg;
    setTimeout(() => { s.innerHTML = html; }, 1200);
  }

  /* ---- events (delegated) ---- */
  list.addEventListener('click', e => {
    const row = e.target.closest('.kp-row');
    if (!row) return;
    if (e.target.classList.contains('kp-check')) return; /* handled in change */
    setActive(row.dataset.kp);
  });
  list.addEventListener('change', e => {
    if (!e.target.classList.contains('kp-check')) return;
    const k = e.target.dataset.kp;
    if (e.target.checked) state.checked.add(k); else state.checked.delete(k);
    e.target.closest('.kp-row').classList.toggle('is-off', !e.target.checked);
    markDirty(true);
  });

  document.querySelectorAll('.kp-point, .kp-flabel').forEach(el =>
    el.addEventListener('click', () => setActive(el.dataset.kp)));

  document.querySelectorAll('.class-btn').forEach(b =>
    b.addEventListener('click', () => setClass(b.dataset.cls)));

  document.body.addEventListener('click', e => {
    const btn = e.target.closest('[data-act]');
    if (!btn) return;
    const a = btn.dataset.act;
    if (a === 'next' || a === 'next-unchecked') setFrame(state.frame + 1);
    else if (a === 'prev' || a === 'prev-unchecked') setFrame(state.frame - 1);
    else if (a === 'confirm') confirmFrame();
    else if (a === 'save') { markDirty(false); flashStatus('SAVED_OK'); }
    else if (a === 'auto') { setClass(['1', '2', '3'][Math.floor(Math.random() * 3)]); flashStatus('AUTO_CLASSIFIED'); }
    else if (a === 'undo') {
      if (state.hist.length) {
        state.future.push(snapshot());
        applySnap(state.hist.pop());
        setClass(state.cls, false); setFrame(state.frame);
        renderRows(); setActive(state.active); updateUndo();
      }
    }
    else if (a === 'redo') {
      if (state.future.length) {
        state.hist.push(snapshot());
        applySnap(state.future.pop());
        setClass(state.cls, false); setFrame(state.frame);
        renderRows(); setActive(state.active); updateUndo();
      }
    }
    else if (a === 'reset') {
      pushHist();
      state.checked = new Set(ORDER.filter(k => KP[k].placed));
      setClass('1', false); renderRows(); setActive('eye');
      flashStatus('RESET');
    }
  });

  /* ---- keyboard ---- */
  document.addEventListener('keydown', e => {
    if (e.target.tagName === 'INPUT') return;
    if (e.key === 'Tab') {
      e.preventDefault();
      const i = ORDER.indexOf(state.active);
      setActive(ORDER[(i + (e.shiftKey ? ORDER.length - 1 : 1)) % ORDER.length]);
    }
    else if (['0', '1', '2', '3'].includes(e.key)) setClass(e.key);
    else if (e.key === ' ') { e.preventDefault(); confirmFrame(); }
    else if (e.key === 'ArrowRight') setFrame(state.frame + 1);
    else if (e.key === 'ArrowLeft') setFrame(state.frame - 1);
  });

  /* ---- init ---- */
  setActive('eye');
  updateUndo();
})();
