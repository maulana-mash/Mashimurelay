/**
 * scripts/build-secure.js
 * Comprehensive AST Minifier & Controlled Obfuscator for Mashimurelay
 *
 * Pipeline:
 * Reads from clean development source: src_dev/
 * Compiles, minifies, and obfuscates into:
 *   1. mashimurelay-web/public/          -> deployed to Vercel & local serve.py
 *   2. mashimurelay-windows/dist/        -> synced only when ../mashimurelay-windows exists
 */

const fs = require('fs');
const path = require('path');
const { minify: terserMinify } = require('terser');

const ROOT_DIR = path.resolve(__dirname, '..');
const SRC_DEV_DIR = path.join(ROOT_DIR, 'src_dev');
const PUBLIC_DIR = path.join(ROOT_DIR, 'public');
const WIN_ROOT_DIR = process.env.MASHIMURELAY_WIN_DIR
  ? path.resolve(process.env.MASHIMURELAY_WIN_DIR)
  : path.resolve(ROOT_DIR, '..', 'mashimurelay-windows');
const HAS_WIN_TARGET = fs.existsSync(WIN_ROOT_DIR);
const WIN_DIST_DIR = path.join(WIN_ROOT_DIR, 'dist');

const RESERVED_GLOBALS = [
  'COMPONENTS_DATA',
  'MashimurelayCanvas',
  'soundManager',
  'ROUTER',
  'MashimurelayEngine',
  'parseLegacyCircuitTxt',
  'exportCircuitToLegacyTxt',
  'escapeHtml',
  'showToast',
  'TauriBridge',
  'CIRCUIT_EXAMPLES',
  'LAMP_COLORS',
  'MashimurelayProjectManager',
  'Potential',
  'isPushButton',
  'isChangeoverSwitch',
  'isPlainFuse',
  'isOverloadRelay',
  'getTerminalWorldPos',
  'snapToGrid',
  'routeWirePoints',
  'pointsToSvgPath',
  'normalizeRotation',
  'window',
  'document',
  'navigator',
  'localStorage',
  'sessionStorage',
  '__TAURI__',
  '__TAURI_INTERNALS__',
  'qrcode',
  'MashimurelayLoader',
  'openProjectDashboard',
  'mashimurelayNeedsInitialDashboard',
  'mashimuPanelControl',
  'togglePalette',
  'toggleInspector',
  'jspdf',
  'jsPDF',
  'generateCircuitPdfReport',
  'MashimurelayPdfReport',
  'ReviewTabManager',
  'reviewTabManager',
  'MashimurelayTheme',
  'PRACTICAL_MODULES_DATA',
  'MashimurelayModules'
];

// 1. Minify CSS
function minifyCss(css) {
  return css
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/\s*([{}:;,>~])\s*/g, '$1')
    .replace(/;}/g, '}')
    .replace(/[\r\n]+/g, '')
    .replace(/\s{2,}/g, ' ')
    .trim();
}

// Strip mobile-only controls and modalQr (between explicit markers) for Windows Desktop
function stripWindowsHtml(rawHtml) {
  return rawHtml
    .replace(/<button id="btnMobileOrientation"[\s\S]*?<\/button>\s*/gi, '')
    .replace(/<button id="btnQr"[\s\S]*?<\/button>\s*/gi, '')
    .replace(/<!-- START:modalQr -->[\s\S]*?<!-- END:modalQr -->\s*/gi, '');
}

// 2. Minify HTML
async function minifyHtml(html) {
  let processed = html;

  const inlineScriptRegex = /<script(?![^>]*\bsrc\b)([^>]*)>([\s\S]*?)<\/script>/gi;
  const matches = [...html.matchAll(inlineScriptRegex)];
  for (const match of matches) {
    const fullTag = match[0];
    const attrs = match[1];
    const code = match[2].trim();
    if (code) {
      try {
        const minified = await terserMinify(code, {
          compress: { drop_console: false, passes: 2 },
          mangle: { reserved: RESERVED_GLOBALS },
          format: { comments: false }
        });
        if (minified.code) {
          processed = processed.replace(fullTag, `<script${attrs}>${minified.code}</script>`);
        }
      } catch (err) {
        console.warn('  ! Inline script minification fallback:', err.message);
      }
    }
  }

  processed = processed.replace(
    /<style([^>]*)>([\s\S]*?)<\/style>/gi,
    (_, attrs, css) => `<style${attrs}>${minifyCss(css)}</style>`
  );

  processed = processed.replace(/<!--(?!\[if)[\s\S]*?-->/g, '');

  processed = processed
    .replace(/>\s+</g, '><')
    .replace(/\s{2,}/g, ' ')
    .replace(/[\r\n]+/g, '')
    .trim();

  return processed;
}

function getBuildTargets(relPath) {
  const targets = [path.join(PUBLIC_DIR, relPath)];
  if (HAS_WIN_TARGET) {
    targets.push(path.join(WIN_DIST_DIR, relPath));
  }
  return targets;
}

function writeToTargets(relPath, content) {
  getBuildTargets(relPath).forEach(tgt => {
    const dir = path.dirname(tgt);
    if (!fs.existsSync(dir)) fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(tgt, content, 'utf8');
  });
}

function copyDir(src, dst, { skipDirs = [], skipFiles = [] } = {}) {
  if (!fs.existsSync(dst)) fs.mkdirSync(dst, { recursive: true });
  const items = fs.readdirSync(src, { withFileTypes: true });
  for (const item of items) {
    if (item.isDirectory()) {
      if (skipDirs.includes(item.name)) continue;
      copyDir(path.join(src, item.name), path.join(dst, item.name), { skipDirs, skipFiles });
    } else {
      if (skipFiles.includes(item.name)) continue;
      fs.copyFileSync(path.join(src, item.name), path.join(dst, item.name));
    }
  }
}

async function runBuild() {
  console.log('=================================================================');
  console.log('   MASHIMURELAY CONTROLLED MINIFICATION & OBFUSCATION ENGINE     ');
  console.log('=================================================================\n');

  if (!fs.existsSync(SRC_DEV_DIR)) {
    console.error('[ERROR] src_dev directory not found! Aborting to prevent source loss.');
    process.exit(1);
  }

  // Clean public/ before fresh build so removed files never linger
  fs.rmSync(PUBLIC_DIR, { recursive: true, force: true });
  fs.mkdirSync(PUBLIC_DIR, { recursive: true });

  console.log('[1/3] Processing HTML and CSS...');

  // HTML (Web & PWA -> public/)
  const rawHtml = fs.readFileSync(path.join(SRC_DEV_DIR, 'index.html'), 'utf8');
  const minifiedHtml = await minifyHtml(rawHtml);
  fs.writeFileSync(path.join(PUBLIC_DIR, 'index.html'), minifiedHtml, 'utf8');

  // HTML for Windows Native Desktop (only written if ../mashimurelay-windows exists)
  const winRawHtml = stripWindowsHtml(rawHtml);
  const winMinifiedHtml = await minifyHtml(winRawHtml);
  if (HAS_WIN_TARGET) {
    if (!fs.existsSync(WIN_DIST_DIR)) fs.mkdirSync(WIN_DIST_DIR, { recursive: true });
    fs.writeFileSync(path.join(WIN_DIST_DIR, 'index.html'), winMinifiedHtml, 'utf8');
    console.log(`  ✓ index.html (Web: ${minifiedHtml.length.toLocaleString()} B, Windows: ${winMinifiedHtml.length.toLocaleString()} B, comments stripped)`);
  } else {
    console.log(`  ✓ index.html (Web: ${minifiedHtml.length.toLocaleString()} B; Windows target skipped — folder not present)`);
  }

  // CSS
  const rawCss = fs.readFileSync(path.join(SRC_DEV_DIR, 'css', 'style.css'), 'utf8');
  const minifiedCss = minifyCss(rawCss);
  writeToTargets('css/style.css', minifiedCss);
  console.log(`  ✓ css/style.css (${rawCss.length.toLocaleString()} B -> ${minifiedCss.length.toLocaleString()} B, comments stripped, 1-line)`);

  // Static files for Web (public/)
  const webStaticFiles = ['components.json', 'manifest.json', 'sw.js', 'google9f7cff5f7221bf1c.html'];
  webStaticFiles.forEach(file => {
    const srcFile = path.join(SRC_DEV_DIR, file);
    if (fs.existsSync(srcFile)) {
      fs.copyFileSync(srcFile, path.join(PUBLIC_DIR, file));
      console.log(`  ✓ web-static: ${file}`);
    }
  });

  // Static files for Windows Desktop (if target exists)
  if (HAS_WIN_TARGET) {
    ['components.json', 'manifest.json'].forEach(file => {
      const srcFile = path.join(SRC_DEV_DIR, file);
      if (fs.existsSync(srcFile)) {
        fs.copyFileSync(srcFile, path.join(WIN_DIST_DIR, file));
      }
    });
    // Self-destructing sw.js for WebView2
    const winSwPath = path.join(WIN_DIST_DIR, 'sw.js');
    const winSwCode = "self.addEventListener('install',()=>self.skipWaiting());self.addEventListener('activate',e=>{e.waitUntil(caches.keys().then(k=>Promise.all(k.map(n=>caches.delete(n)))).then(()=>self.registration.unregister()));});self.addEventListener('fetch',e=>{e.respondWith(fetch(e.request));});";
    fs.writeFileSync(winSwPath, winSwCode, 'utf8');
    console.log('  ✓ win-static: components.json, manifest.json & self-destructing sw.js installed');
  }

  // JS files
  console.log('\n[2/3] Minifying & Obfuscating JavaScript files...');
  const jsDir = path.join(SRC_DEV_DIR, 'js');
  const jsFiles = fs.readdirSync(jsDir).filter(f => f.endsWith('.js'));

  for (const file of jsFiles) {
    const srcPath = path.join(jsDir, file);
    const rawJs = fs.readFileSync(srcPath, 'utf8');

    try {
      const result = await terserMinify(rawJs, {
        compress: {
          dead_code: true,
          drop_debugger: true,
          conditionals: true,
          evaluate: true,
          booleans: true,
          loops: true,
          unused: false,
          passes: 2
        },
        mangle: {
          toplevel: false,
          reserved: RESERVED_GLOBALS
        },
        format: {
          comments: false,
          ascii_only: true
        }
      });

      if (result.error) throw result.error;

      writeToTargets(`js/${file}`, result.code);
      const ratio = Math.round((1 - (result.code.length / rawJs.length)) * 100);
      console.log(`  ✓ js/${file.padEnd(24)} ${rawJs.length.toLocaleString()} B -> ${result.code.length.toLocaleString()} B (${ratio}% smaller, mangled)`);
    } catch (err) {
      console.error(`  ! Error obfuscating ${file}:`, err.message);
      process.exit(1);
    }
  }

  // Assets
  console.log('\n[3/3] Syncing Assets...');
  const assetsSrc = path.join(SRC_DEV_DIR, 'assets');
  if (fs.existsSync(assetsSrc)) {
    // Web build skips Easter Egg .m4a audio (sounds/) and obsolete static QR/APK
    copyDir(assetsSrc, path.join(PUBLIC_DIR, 'assets'), {
      skipDirs: ['sounds'],
      skipFiles: ['Mashimurelay.apk', 'qr_android.png']
    });
    console.log('  ✓ Web assets synced to public/assets (sounds/*.m4a excluded)');

    if (HAS_WIN_TARGET) {
      copyDir(assetsSrc, path.join(WIN_DIST_DIR, 'assets'), {
        skipFiles: ['Mashimurelay.apk', 'qr_android.png']
      });
      console.log('  ✓ Windows assets synced to ../mashimurelay-windows/dist/assets (sounds/*.m4a included)');
    }
  }

  console.log('\n=================================================================');
  console.log('✓ SUCCESS: Production build completed!');
  console.log('  - Web / Vercel output: mashimurelay-web/public/');
  if (HAS_WIN_TARGET) {
    console.log('  - Windows Desktop output: ../mashimurelay-windows/dist/');
  } else {
    console.log('  - Windows Desktop output: skipped (no ../mashimurelay-windows)');
  }
  console.log('  - Clean original source preserved in: mashimurelay-web/src_dev/');
  console.log('=================================================================\n');
}

if (require.main === module) {
  runBuild().catch(err => {
    console.error('[FATAL ERROR]', err);
    process.exit(1);
  });
}

module.exports = { stripWindowsHtml, minifyHtml, minifyCss, runBuild };
