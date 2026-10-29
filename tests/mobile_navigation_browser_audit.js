// Open the site under test, then execute this file with browser_run_code_unsafe.
// Test actual URL changes: an expanding/collapsing menu alone is not success.
async (page) => {
  const base = new URL(page.url()).origin;
  const context = await page.context().browser().newContext({
    viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true
  });
  const p = await context.newPage();
  const results = [];
  try {
    await p.goto(`${base}/`, { waitUntil: 'domcontentloaded' });
    const links = await p.locator('.mobile-menu nav a').evaluateAll(links =>
      links.map(link => ({ name: link.textContent.trim(), href: link.getAttribute('href') })));
    if (!links.length) throw new Error('No mobile menu links');

    for (const width of [320, 390]) {
      await p.setViewportSize({ width, height: 844 });
      for (const mode of ['tap', 'click', 'keyboard']) {
        for (let i = 0; i < links.length; i++) {
          const link = links[i];
          // Home must also navigate from a different URL, not pass as a no-op.
          const start = link.href === '/' ? '/galerias/' : '/';
          await p.goto(new URL(start, base).href, { waitUntil: 'domcontentloaded' });
          await p.waitForFunction(() => document.querySelector('.header-enhanced'));
          const summary = p.locator('.mobile-menu summary');
          if (mode === 'tap') await summary.tap();
          else if (mode === 'click') await summary.click();
          else {
            await summary.focus();
            await summary.press('Enter');
          }
          const destination = new URL(link.href, base).href;
          const anchor = p.locator('.mobile-menu nav a').nth(i);
          const activate = async () => {
            if (mode === 'tap') await anchor.tap();
            else if (mode === 'click') await anchor.click();
            else {
              await anchor.focus();
              await anchor.press('Enter');
            }
          };
          await Promise.all([
            p.waitForURL(destination, { waitUntil: 'domcontentloaded', timeout: 10000 }),
            activate()
          ]);
          if (await p.locator('.mobile-menu').evaluate(menu => menu.open)) {
            throw new Error(`Menu remained open after ${mode}: ${link.name}`);
          }
          if (!await p.locator('main h1').count()) throw new Error(`Missing destination page: ${link.name}`);
          results.push({ width, mode, name: link.name, path: new URL(p.url()).pathname });
        }
      }
    }

    for (const width of [320, 390]) {
      await p.setViewportSize({ width, height: 844 });
      await p.goto(`${base}/fundacion/`, { waitUntil: 'domcontentloaded' });
      await p.evaluate(() => scrollTo({ top: 2000, behavior: 'instant' }));
      await p.waitForFunction(() => document.querySelector('.site-header').getBoundingClientRect().bottom <= 1);
      await p.evaluate(() => scrollBy({ top: -100, behavior: 'instant' }));
      await p.waitForFunction(() => !document.querySelector('.header-hidden') &&
        Math.abs(document.querySelector('.site-header').getBoundingClientRect().top) < 1);
      await p.locator('.mobile-menu summary').tap();
      await Promise.all([
        p.waitForURL(`${base}/galerias/`, { waitUntil: 'domcontentloaded', timeout: 10000 }),
        p.locator('.mobile-menu nav a[href="/galerias/"]').tap()
      ]);
      results.push({ width, mode: 'tap-after-scroll', name: 'Galerías', path: new URL(p.url()).pathname });
    }

    // Retain keyboard exit, Escape and outside-tap behavior on the current page.
    await p.goto(`${base}/`, { waitUntil: 'domcontentloaded' });
    await p.locator('.mobile-menu summary').tap();
    await p.locator('main a').first().focus();
    if (await p.locator('.mobile-menu').evaluate(menu => menu.open)) throw new Error('Keyboard exit did not close menu');
    await p.locator('.mobile-menu summary').tap();
    await p.keyboard.press('Escape');
    if (await p.locator('.mobile-menu').evaluate(menu => menu.open)) throw new Error('Escape did not close menu');
    await p.locator('.mobile-menu summary').tap();
    await p.mouse.click(5, 400);
    if (await p.locator('.mobile-menu').evaluate(menu => menu.open)) throw new Error('Outside pointer did not close menu');

    return { navigations: results.length, results, keyboardExit: true, escape: true, outsidePointer: true };
  } finally {
    await context.close();
  }
}
