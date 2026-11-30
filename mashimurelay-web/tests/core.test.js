const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const ROOT_DIR = path.resolve(__dirname, '..');
const SRC_DEV_DIR = path.join(ROOT_DIR, 'src_dev');
const { stripWindowsHtml, minifyHtml } = require('../scripts/build-secure.js');

function createMockLocalStorage(initial = {}) {
  const store = new Map(Object.entries(initial));
  let quotaExceeded = false;
  return {
    get length() { return store.size; },
    setQuotaExceeded(flag) { quotaExceeded = flag; },
    getItem(k) { return store.has(k) ? store.get(k) : null; },
    setItem(k, v) {
      if (quotaExceeded) {
        const err = new Error('QuotaExceededError');
        err.name = 'QuotaExceededError';
        err.code = 22;
        throw err;
      }
      store.set(k, String(v));
    },
    removeItem(k) { store.delete(k); },
    clear() { store.clear(); }
  };
}

function createSandbox(localStorageMock, toastSink = []) {
  const sandbox = {
    console,
    Buffer,
    TextEncoder,
    TextDecoder,
    Map,
    Set,
    Date,
    Math,
    JSON,
    Array,
    Object,
    String,
    Number,
    Boolean,
    RegExp,
    Error,
    parseInt,
    parseFloat,
    isNaN,
    setTimeout,
    clearTimeout,
    localStorage: localStorageMock,
    showToast: (msg, ok) => toastSink.push({ msg, ok })
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  vm.createContext(sandbox);
  return sandbox;
}

function loadScriptInto(sandbox, relPath) {
  const fullPath = path.join(SRC_DEV_DIR, relPath);
  const code = fs.readFileSync(fullPath, 'utf8');
  vm.runInContext(code, sandbox, { filename: fullPath });
}

function toEngineInput(items) {
  return {
    elements: items.filter(d => d.type === 'ElectricalElement'),
    connectors: items.filter(d => d.type === 'Connector')
  };
}

test('1. Built-in practice module projects persist across reload & quota failure returns false (#1, #9)', () => {
  const ls = createMockLocalStorage();
  const toasts = [];
  const sandbox = createSandbox(ls, toasts);

  loadScriptInto(sandbox, 'js/examples_data.js');
  loadScriptInto(sandbox, 'js/projects.js');

  const dummyCircuit = {
    header: { generator: 'Mashimurelay', '3.0.0.30': '1.0' },
    data: [{ id: 1, type: 'ElectricalElement', svgData: 'lamp', position: { x: 100, y: 100 }, rotation: 0 }]
  };
  const mockCanvas = {
    isReviewMode: false,
    getCircuitJson: () => JSON.parse(JSON.stringify(dummyCircuit)),
    loadCircuit: () => {}
  };

  const pm1 = vm.runInContext(
    'new MashimurelayProjectManager(mockCanvas, () => {})',
    Object.assign(sandbox, { mockCanvas })
  );

  const moduleNames = [
    'Latihan: DOL Starter & Pengunci Mandiri (-KM1)',
    'Latihan: Sistem Lampu Sein & Hazard (Flasher)',
    'Latihan: Sistem Motor Starter (Solenoid) & Motor Wiper DC',
    'Latihan: Lampu Sign Otomotif'
  ];
  for (const name of moduleNames) {
    pm1.createNewProject(name, 'Praktikum modul', false, dummyCircuit);
  }

  // Simulate browser refresh by creating a fresh MashimurelayProjectManager reading the same localStorage
  const pm2 = vm.runInContext('new MashimurelayProjectManager(mockCanvas, () => {})', sandbox);
  const loadedNames = pm2.projects.map(p => p.name);

  for (const name of moduleNames) {
    assert.ok(loadedNames.includes(name), `Expected project "${name}" to survive reload`);
  }

  // Simulate QuotaExceededError during autoSaveCurrent()
  ls.setQuotaExceeded(true);
  const saved = pm2.autoSaveCurrent(true);
  assert.equal(saved, false, 'autoSaveCurrent() must return false when localStorage quota is exceeded');
  assert.ok(toasts.length >= 1, 'Quota failure should trigger showToast warning');
});

test('2. Timer coil and cartridge fuse work downstream of wired Power Supply & 3-Phase Generator (#2)', () => {
  const sandbox = createSandbox(createMockLocalStorage());
  loadScriptInto(sandbox, 'js/components_data.js');
  loadScriptInto(sandbox, 'js/engine.js');

  const Engine = vm.runInContext('MashimurelayEngine', sandbox);

  // 2A: sourceL1 (1) + sourceN (2) -> powerSupply2 (3: AC in 0,2; DC out +:1, -:3) -> coilDelayOn (4, 1.0s) -> contactNO (5) -> lamp (6)
  const timerCircuit = [
    { id: 1, type: 'ElectricalElement', svgData: 'sourceL1' },
    { id: 2, type: 'ElectricalElement', svgData: 'sourceN' },
    { id: 3, type: 'ElectricalElement', svgData: 'powerSupply2' },
    { id: 4, type: 'ElectricalElement', svgData: 'coilDelayOn', tag: '-KT1', valueTimeOn: 1.0 },
    { id: 5, type: 'ElectricalElement', svgData: 'contactNO', tag: '-KT1' },
    { id: 6, type: 'ElectricalElement', svgData: 'lamp' },
    { id: 10, type: 'Connector', idElementNode1: 1, idNode1: 0, idElementNode2: 3, idNode2: 0 },
    { id: 11, type: 'Connector', idElementNode1: 2, idNode1: 0, idElementNode2: 3, idNode2: 2 },
    { id: 12, type: 'Connector', idElementNode1: 3, idNode1: 1, idElementNode2: 4, idNode2: 0 },
    { id: 13, type: 'Connector', idElementNode1: 3, idNode1: 3, idElementNode2: 4, idNode2: 1 },
    { id: 14, type: 'Connector', idElementNode1: 3, idNode1: 1, idElementNode2: 5, idNode2: 0 },
    { id: 15, type: 'Connector', idElementNode1: 5, idNode1: 1, idElementNode2: 6, idNode2: 0 },
    { id: 16, type: 'Connector', idElementNode1: 3, idNode1: 3, idElementNode2: 6, idNode2: 1 }
  ];

  const engineA = new Engine();
  const timerInput = toEngineInput(timerCircuit);
  let resA = engineA.step(timerInput, 100);
  assert.equal(resA.elementFrames.get(6), 0, 'Lamp should still be OFF before 1.0s on-delay');

  for (let i = 0; i < 10; i++) {
    resA = engineA.step(timerInput, 100);
  }
  assert.equal(engineA.timerStates.get(4).outputState, true, 'coilDelayOn outputState must turn true after 1.1s');
  assert.equal(resA.elementFrames.get(6), 1, 'Lamp controlled by -KT1 contactNO must turn ON immediately when timer finishes');

  // 2B: DC short circuit through fuse1p downstream of powerSupply2 melts within ~1.3s
  const fuseCircuit = [
    { id: 1, type: 'ElectricalElement', svgData: 'sourceL1' },
    { id: 2, type: 'ElectricalElement', svgData: 'sourceN' },
    { id: 3, type: 'ElectricalElement', svgData: 'powerSupply2' },
    { id: 4, type: 'ElectricalElement', svgData: 'fuse1p', tag: '-F1' },
    { id: 10, type: 'Connector', idElementNode1: 1, idNode1: 0, idElementNode2: 3, idNode2: 0 },
    { id: 11, type: 'Connector', idElementNode1: 2, idNode1: 0, idElementNode2: 3, idNode2: 2 },
    { id: 12, type: 'Connector', idElementNode1: 3, idNode1: 1, idElementNode2: 4, idNode2: 0 },
    { id: 13, type: 'Connector', idElementNode1: 4, idNode1: 1, idElementNode2: 3, idNode2: 3 }
  ];

  const engineB = new Engine();
  const fuseInput = toEngineInput(fuseCircuit);
  let blown = false;
  for (let i = 0; i < 15; i++) {
    const resB = engineB.step(fuseInput, 100);
    if (resB.isFuseBlown || engineB.fuseBlownElements.has(4)) {
      blown = true;
      break;
    }
  }
  assert.equal(blown, true, 'fuse1p must melt under DC short downstream of powerSupply2');

  // 2C: coilDelayOn downstream of wired generator3ph
  const genCircuit = [
    { id: 1, type: 'ElectricalElement', svgData: 'sourceL1' },
    { id: 2, type: 'ElectricalElement', svgData: 'sourceN' },
    { id: 3, type: 'ElectricalElement', svgData: 'generator3ph' },
    { id: 4, type: 'ElectricalElement', svgData: 'coilDelayOn', tag: '-KT2', valueTimeOn: 0.5 },
    { id: 10, type: 'Connector', idElementNode1: 2, idNode1: 0, idElementNode2: 3, idNode2: 4 },
    { id: 11, type: 'Connector', idElementNode1: 1, idNode1: 0, idElementNode2: 3, idNode2: 5 },
    { id: 12, type: 'Connector', idElementNode1: 3, idNode1: 0, idElementNode2: 4, idNode2: 0 },
    { id: 13, type: 'Connector', idElementNode1: 3, idNode1: 3, idElementNode2: 4, idNode2: 1 }
  ];

  const engineC = new Engine();
  const genInput = toEngineInput(genCircuit);
  for (let i = 0; i < 6; i++) {
    engineC.step(genInput, 100);
  }
  assert.equal(engineC.timerStates.get(4).outputState, true, 'coilDelayOn must finish timing downstream of wired generator3ph');
});

test('3. 3-phase motor, phaseFailure, and 2-terminal lamp reject short-circuited potentials (#3)', () => {
  const sandbox = createSandbox(createMockLocalStorage());
  loadScriptInto(sandbox, 'js/components_data.js');
  loadScriptInto(sandbox, 'js/engine.js');

  const Engine = vm.runInContext('MashimurelayEngine', sandbox);
  const engine = new Engine();

  // Clean 3-phase supply -> motor3ph & phaseFailure both active (frame = 1)
  const clean3Ph = [
    { id: 1, type: 'ElectricalElement', svgData: 'sourceL1' },
    { id: 2, type: 'ElectricalElement', svgData: 'sourceL2' },
    { id: 3, type: 'ElectricalElement', svgData: 'sourceL3' },
    { id: 4, type: 'ElectricalElement', svgData: 'motor3ph' },
    { id: 5, type: 'ElectricalElement', svgData: 'phaseFailure', tag: '-KF1' },
    { id: 10, type: 'Connector', idElementNode1: 1, idNode1: 0, idElementNode2: 4, idNode2: 0 },
    { id: 11, type: 'Connector', idElementNode1: 2, idNode1: 0, idElementNode2: 4, idNode2: 1 },
    { id: 12, type: 'Connector', idElementNode1: 3, idNode1: 0, idElementNode2: 4, idNode2: 2 },
    { id: 13, type: 'Connector', idElementNode1: 1, idNode1: 0, idElementNode2: 5, idNode2: 0 },
    { id: 14, type: 'Connector', idElementNode1: 2, idNode1: 0, idElementNode2: 5, idNode2: 1 },
    { id: 15, type: 'Connector', idElementNode1: 3, idNode1: 0, idElementNode2: 5, idNode2: 2 }
  ];
  const okRes = engine.step(toEngineInput(clean3Ph), 50);
  assert.equal(okRes.elementFrames.get(4), 1, 'motor3ph should spin forward on clean L1/L2/L3');
  assert.equal(okRes.elementFrames.get(5), 1, 'phaseFailure should energize on clean L1/L2/L3');

  // Shorted L1+L2 on U, L3 on both V and W -> must NOT spin or energize
  const shorted3Ph = [
    { id: 1, type: 'ElectricalElement', svgData: 'sourceL1' },
    { id: 2, type: 'ElectricalElement', svgData: 'sourceL2' },
    { id: 3, type: 'ElectricalElement', svgData: 'sourceL3' },
    { id: 4, type: 'ElectricalElement', svgData: 'motor3ph' },
    { id: 5, type: 'ElectricalElement', svgData: 'phaseFailure', tag: '-KF1' },
    { id: 10, type: 'Connector', idElementNode1: 1, idNode1: 0, idElementNode2: 4, idNode2: 0 },
    { id: 11, type: 'Connector', idElementNode1: 2, idNode1: 0, idElementNode2: 4, idNode2: 0 }, // L1+L2 short on U
    { id: 12, type: 'Connector', idElementNode1: 3, idNode1: 0, idElementNode2: 4, idNode2: 1 },
    { id: 13, type: 'Connector', idElementNode1: 3, idNode1: 0, idElementNode2: 4, idNode2: 2 },
    { id: 14, type: 'Connector', idElementNode1: 4, idNode1: 0, idElementNode2: 5, idNode2: 0 },
    { id: 15, type: 'Connector', idElementNode1: 3, idNode1: 0, idElementNode2: 5, idNode2: 1 },
    { id: 16, type: 'Connector', idElementNode1: 3, idNode1: 0, idElementNode2: 5, idNode2: 2 }
  ];
  engine.reset(false);
  const bad3PhRes = engine.step(toEngineInput(shorted3Ph), 50);
  assert.equal(bad3PhRes.shortCircuit, true, 'L1+L2 must be detected as short circuit');
  assert.equal(bad3PhRes.elementFrames.get(4), 0, 'motor3ph must NOT spin when phases are shorted');
  assert.equal(bad3PhRes.elementFrames.get(5), 0, 'phaseFailure must NOT energize when phases are shorted');

  // Lamp connected across shorted L1+N net must NOT light up
  const shortedLamp = [
    { id: 1, type: 'ElectricalElement', svgData: 'sourceL1' },
    { id: 2, type: 'ElectricalElement', svgData: 'sourceN' },
    { id: 3, type: 'ElectricalElement', svgData: 'lamp' },
    { id: 10, type: 'Connector', idElementNode1: 1, idNode1: 0, idElementNode2: 3, idNode2: 0 },
    { id: 11, type: 'Connector', idElementNode1: 2, idNode1: 0, idElementNode2: 3, idNode2: 1 },
    { id: 12, type: 'Connector', idElementNode1: 3, idNode1: 0, idElementNode2: 3, idNode2: 1 } // Direct L1-N jumper across lamp
  ];
  engine.reset(false);
  const badLampRes = engine.step(toEngineInput(shortedLamp), 50);
  assert.equal(badLampRes.shortCircuit, true, 'Direct L1-N jumper must be detected as short circuit');
  assert.equal(badLampRes.elementFrames.get(3), 0, 'Lamp shorted directly across L1+N must stay OFF');
});

test('4. Legacy .txt export/import sanitizes @ and newlines & prevents Connector ID collision (#12)', () => {
  const sandbox = createSandbox(createMockLocalStorage());
  loadScriptInto(sandbox, 'js/components_data.js');
  loadScriptInto(sandbox, 'js/router.js');
  loadScriptInto(sandbox, 'js/canvas.js');

  const exportTxt = vm.runInContext('exportCircuitToLegacyTxt', sandbox);
  const parseTxt = vm.runInContext('parseLegacyCircuitTxt', sandbox);

  const original = {
    header: { generator: 'Mashimurelay', '3.0.0.30': '1.0' },
    data: [
      {
        id: 5,
        type: 'ElectricalElement',
        svgData: 'coilDelayOn',
        position: { x: 240, y: 360 },
        rotation: 2,
        tag: '-KT@1\nX',
        comment: 'Motor @ 380V\nLine 2',
        valueTimeOn: 4.5,
        valueTimeOff: 1.5
      },
      {
        id: 20,
        type: 'ElectricalElement',
        svgData: 'lamp',
        position: { x: 400, y: 360 },
        rotation: 1,
        tag: '-HL1',
        comment: 'Indikator @ Panel'
      },
      {
        id: 21,
        type: 'Connector',
        idElementNode1: 5,
        idNode1: 0,
        idElementNode2: 20,
        idNode2: 1,
        margins: { start: 0, center: 10, end: 0 }
      }
    ]
  };

  const plainTxt = exportTxt(original, false);
  const parsed = parseTxt(plainTxt);

  const parsedTimer = parsed.data.find(d => d.type === 'ElectricalElement' && d.id === 5);
  assert.ok(parsedTimer, 'Timer element id=5 should exist after round-trip');
  assert.equal(parsedTimer.position.x, 240);
  assert.equal(parsedTimer.position.y, 360);
  assert.equal(parsedTimer.rotation, 2, 'Rotation must not shift when @/newlines were in tag/comment');
  assert.equal(parsedTimer.valueTimeOn, 4.5, 'valueTimeOn must not shift when @/newlines were in tag/comment');
  assert.equal(parsedTimer.valueTimeOff, 1.5, 'valueTimeOff must not shift when @/newlines were in tag/comment');
  assert.ok(!parsedTimer.comment.includes('@'), 'Sanitized comment must not contain @');

  // Out-of-order Connector appearing BEFORE an ElectricalElement with id=50
  const outOfOrderRaw = [
    '-1@3@51@0.5@0.0@200.0@0.0@0.5@200.0@0.0@0.0@1.0',
    'Lamp@2@-HL@1@100@100@@0@2@2@0@0@0@1@0',
    'Connector@1@2@2@50@0@0@0@0@0@0@0@0@0@0@0',
    'SourceL1@50@-L@1@100@40@@0@2@2@0@0@0@1@0'
  ].join('\n');

  const outOfOrderParsed = parseTxt(outOfOrderRaw);
  const ids = outOfOrderParsed.data.map(d => d.id);
  const uniqueIds = new Set(ids);
  assert.equal(uniqueIds.size, ids.length, 'Every element and connector must have a unique ID');
  const conn = outOfOrderParsed.data.find(d => d.type === 'Connector');
  assert.ok(conn.id > 50, `Connector ID (${conn.id}) must be greater than max element ID (50)`);
});

test('5. Windows build HTML strips modalQr cleanly with balanced <div> tags (#10)', async () => {
  const srcHtml = fs.readFileSync(path.join(SRC_DEV_DIR, 'index.html'), 'utf8');

  assert.match(srcHtml, /<!-- START:modalQr -->/, 'src_dev/index.html must contain START:modalQr marker');
  assert.match(srcHtml, /<!-- END:modalQr -->/, 'src_dev/index.html must contain END:modalQr marker');

  const countTag = (html, regex) => (html.match(regex) || []).length;
  const srcOpenDivs = countTag(srcHtml, /<div\b/gi);
  const srcCloseDivs = countTag(srcHtml, /<\/div>/gi);
  assert.equal(srcOpenDivs, srcCloseDivs, 'Source index.html must have balanced <div> and </div> tags');

  const stripped = stripWindowsHtml(srcHtml);
  const winMinified = await minifyHtml(stripped);

  assert.ok(!winMinified.includes('id="modalQr"'), 'Windows HTML must not contain modalQr');
  assert.ok(!winMinified.includes('id="btnQr"'), 'Windows HTML must not contain btnQr');
  assert.ok(!winMinified.includes('START:modalQr'), 'Windows HTML must strip HTML comments');

  const winOpenDivs = countTag(winMinified, /<div\b/gi);
  const winCloseDivs = countTag(winMinified, /<\/div>/gi);
  assert.equal(
    winOpenDivs,
    winCloseDivs,
    `Windows HTML must have balanced <div> (${winOpenDivs}) and </div> (${winCloseDivs}) tags without orphan closing tags`
  );
});
