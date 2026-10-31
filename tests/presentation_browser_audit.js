// Uses the existing dev Playwright installation; no website dependency added.
// NODE_PATH=/home/dev/raju-doner-kebab/node_modules node tests/presentation_browser_audit.js BASE OUTPUT
const { chromium } = require('@playwright/test');
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');

if (process.argv.includes('--help')) {
  console.log('Usage: presentation_browser_audit.js BASE_URL OUTPUT_DIR [BEFORE_BASE_URL]');
  process.exit(0);
}
const base = process.argv[2] || 'http://127.0.0.1:3038';
const output = process.argv[3] || '.presentation-audit/browser';
const beforeBase = process.argv[4];
const baseline = JSON.parse(fs.readFileSync(path.join(__dirname, 'fixtures/presentation-baseline.json')));
const route = file => '/' + file.replace(/index\.html$/, '');
const sha = text => crypto.createHash('sha256').update(text.replace(/\s/g, '')).digest('hex');
const representative = new Set(['biografia/index.html', 'literatura/index.html', 'fundacion/index.html', 'contacto/index.html', 'blog/espacio-del-lector/index.html', 'blog/eventos-2007/index.html', 'galerias/kuas-proteccion/index.html', 'criticas/ramon-casale/index.html']);

(async () => {
  fs.mkdirSync(output, { recursive: true });
  const browser = await chromium.launch({ headless: true });
  const results = [];
  try {
    for (const mode of [
      { name: 'desktop', width: 1440, height: 1000, javaScriptEnabled: true },
      { name: 'mobile', width: 390, height: 844, javaScriptEnabled: true },
      { name: 'narrow-no-js', width: 320, height: 844, javaScriptEnabled: false },
      { name: 'zoom-reflow', width: 720, height: 900, deviceScaleFactor: 2, javaScriptEnabled: false },
    ]) {
      const context = await browser.newContext({ viewport: { width: mode.width, height: mode.height }, javaScriptEnabled: mode.javaScriptEnabled, deviceScaleFactor: mode.deviceScaleFactor || 1, reducedMotion: 'reduce' });
      const page = await context.newPage();
      try {
        for (const [file, expected] of Object.entries(baseline.pages)) {
          const response = await page.goto(base + route(file), { waitUntil: 'domcontentloaded' });
          if (!response || response.status() !== 200) throw new Error(`${mode.name} ${file}: HTTP status ${response?.status()}`);
          await page.locator('main').waitFor();
          await page.waitForFunction(() => getComputedStyle(document.body).backgroundColor === 'rgb(41, 39, 39)');
          const state = await page.evaluate(() => {
            const main = document.querySelector('main');
            const article = main.querySelector('article.prose') || main;
            const width = document.documentElement.clientWidth;
            const outside = [...document.querySelectorAll('header *, main *, footer *')].filter(el => {
              if (el.closest('.skip-link')) return false;
              const box = el.getBoundingClientRect();
              return box.width > 0 && (box.left < -1 || box.right > width + 1);
            }).map(el => `${el.tagName}.${el.className}`).slice(0, 8);
            return { text: article.textContent, width, scrollWidth: document.documentElement.scrollWidth, outside,
              navigationTargets: [...main.querySelectorAll('.reading-index a')].every(a => document.getElementById(decodeURIComponent(a.hash.slice(1)))),
              proseFont: getComputedStyle(article).fontSize,
              images: [...main.querySelectorAll('img')].map(img => ({ src: img.getAttribute('src'), alt: img.getAttribute('alt'), width: img.getAttribute('width'), height: img.getAttribute('height') })) };
          });
          if (sha(state.text) !== expected.text_sha256) throw new Error(`${mode.name} ${file}: visible source content differs`);
          // Hugo minifies alt="" to bare alt: HTMLParser reports null, while
          // the browser correctly exposes the same empty attribute as ''.
          const expectedImages = expected.images.map(image => ({ ...image, alt: image.alt ?? '' }));
          if (JSON.stringify(state.images) !== JSON.stringify(expectedImages)) throw new Error(`${mode.name} ${file}: artwork attributes differ`);
          if (state.outside.length || state.scrollWidth > state.width + 1) throw new Error(`${mode.name} ${file}: horizontal overflow ${JSON.stringify({ width: state.width, scrollWidth: state.scrollWidth, outside: state.outside })}`);
          if (!state.navigationTargets) throw new Error(`${mode.name} ${file}: section index has a missing target`);
          const mobileIndex = page.locator('.reading-index--mobile');
          if (mode.width <= 980 && await mobileIndex.count()) {
            if (await mobileIndex.evaluate(node => node.open)) throw new Error(`${file}: mobile section index must start collapsed`);
            await mobileIndex.locator('summary').focus();
            await mobileIndex.locator('summary').press('Enter');
            if (!await mobileIndex.evaluate(node => node.open)) throw new Error(`${file}: native index did not open with keyboard`);
            await mobileIndex.locator('a').first().click();
            if (!new URL(page.url()).hash) throw new Error(`${file}: index did not navigate to a section`);
            await mobileIndex.evaluate(node => node.open = false);
          }
          if (representative.has(file) && ['desktop', 'mobile'].includes(mode.name)) {
            await page.goto(base + route(file), { waitUntil: 'domcontentloaded' });
            for (const image of await page.locator('main img').all()) {
              await image.scrollIntoViewIfNeeded();
              await image.evaluate(img => img.decode().catch(() => null));
            }
            await page.evaluate(() => window.scrollTo(0, 0));
            await page.screenshot({ path: path.join(output, `${mode.name}-${file.replace('/index.html', '').replaceAll('/', '-')}.png`), fullPage: true });
          }
          results.push({ mode: mode.name, file, contentPreserved: true, overflow: false, proseFont: state.proseFont });
        }
      } finally { await context.close(); }
    }
    if (beforeBase) {
      const page = await browser.newPage({ viewport: { width: 1440, height: 1000 }, reducedMotion: 'reduce' });
      for (const file of ['biografia/index.html', 'fundacion/index.html', 'galerias/kuas-proteccion/index.html']) {
        await page.goto(beforeBase + route(file), { waitUntil: 'domcontentloaded' });
        await page.screenshot({ path: path.join(output, `before-${file.replace('/index.html', '').replaceAll('/', '-')}.png`), fullPage: true });
      }
    }
    fs.writeFileSync(path.join(output, 'results.json'), JSON.stringify(results, null, 2) + '\n');
    console.log(JSON.stringify({ pages: Object.keys(baseline.pages).length, browserChecks: results.length, modes: ['desktop', 'mobile', 'narrow-no-js', 'zoom-reflow'], contentPreserved: true, horizontalOverflow: false, screenshots: output }));
  } finally { await browser.close(); }
})().catch(error => { console.error(error.message); process.exitCode = 1; });
