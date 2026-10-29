// Run with Playwright's browser_run_code_unsafe filename option after opening
// the site under test. Uses native image requests, not HTTP-only asset checks.
async (page) => {
  const base = new URL(page.url()).origin;
  const pattern = '**/publicidad/**';
  const failures = [];
  const galleries = [];
  let blocked = 0;
  let covers = 0;

  // Reproduce EasyList's /publicidad/*$~xmlhttprequest network rule.
  await page.route(pattern, route => {
    if (route.request().resourceType() === 'image') {
      blocked++;
      return route.abort('blockedbyclient');
    }
    return route.continue();
  });

  const checkImage = async (image, location) => {
    try {
      await image.scrollIntoViewIfNeeded();
      const state = await image.evaluate(async image => {
        await image.decode();
        const bounds = image.getBoundingClientRect();
        const artwork = Boolean(image.closest('.image-grid'));
        return {
          source: image.getAttribute('src'),
          width: image.naturalWidth,
          height: image.naturalHeight,
          visible: bounds.width > 0 && bounds.height > 0,
          uniformArtwork: !artwork || (Math.abs(bounds.width / bounds.height - 4 / 3) < 0.01 &&
            getComputedStyle(image).objectFit === 'contain')
        };
      });
      if (state.width <= 32 || state.height <= 32 || !state.visible || !state.uniformArtwork) {
        failures.push({ location, ...state });
      }
    } catch (error) {
      failures.push({ location, error: error.message });
    }
  };

  try {
    await page.goto(`${base}/galerias/`, { waitUntil: 'domcontentloaded' });
    const cards = page.locator('.gallery-index .art-card');
    const links = await cards.evaluateAll(cards => cards.map(card => ({
      title: card.querySelector('.art-card-title').textContent,
      href: card.getAttribute('href')
    })));
    if (!links.length) throw new Error('No published galleries');
    for (let i = 0; i < links.length; i++) {
      const image = cards.nth(i).locator('img');
      if (await image.count() !== 1) failures.push({ location: links[i].title, error: 'Missing cover' });
      else {
        await checkImage(image, `${links[i].title}: cover`);
        covers++;
      }
    }

    for (const gallery of links) {
      await page.goto(new URL(gallery.href, base).href, { waitUntil: 'domcontentloaded' });
      const images = page.locator('main .image-grid img');
      const count = await images.count();
      if (!count) failures.push({ location: gallery.title, error: 'Empty gallery' });
      for (let i = 0; i < count; i++) await checkImage(images.nth(i), gallery.title);
      galleries.push({ title: gallery.title, images: count });
      await page.waitForFunction(() => !document.querySelector('main .is-loading'));
      if (await page.locator('main .is-error').count()) {
        failures.push({ location: gallery.title, error: 'Visible image error state' });
      }
    }

    await page.goto(`${base}/fundacion/`, { waitUntil: 'domcontentloaded' });
    const phone = page.locator('.prose p a[href="tel:+34981221525"]');
    const alignedPhone = await phone.count() === 1 && await phone.evaluate(link => {
      const paragraph = link.closest('p');
      const prose = link.closest('.prose');
      return paragraph.textContent.includes('Teléfono:') &&
        Math.abs(paragraph.getBoundingClientRect().left - prose.getBoundingClientRect().left) < 1;
    });
    if (!alignedPhone || await page.locator('ol[start="981221525"]').count()) {
      failures.push({ location: 'Fundación', error: 'Phone paragraph misaligned' });
    }
    const mobileNav = [];
    for (const width of [390, 320]) {
      await page.setViewportSize({ width, height: 844 });
      await page.goto(`${base}/fundacion/`, { waitUntil: 'domcontentloaded' });
      await page.waitForFunction(() => document.querySelector('.header-enhanced'));
      const toggle = page.locator('.nav-toggle');
      const menu = page.locator('.mobile-menu');
      const navigation = menu.locator('.main-nav');
      const closed = !await navigation.isVisible();
      const height = await page.locator('.site-header').evaluate(e => e.getBoundingClientRect().height);
      await toggle.click();
      const expanded = await menu.evaluate(e => e.open) &&
        await navigation.locator('a:visible').count() === 8;
      await page.keyboard.press('Escape');
      const keyboard = !await navigation.isVisible() &&
        await toggle.evaluate(e => document.activeElement === e);
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth > innerWidth);
      if (!closed || height > 72 || !expanded || !keyboard || overflow) {
        failures.push({ location: 'Mobile navigation', width, height, closed, expanded, keyboard, overflow });
      }
      mobileNav.push({ width, height, closed, expanded, keyboard, overflow });
    }
    const nativeContext = await page.context().browser().newContext({
      javaScriptEnabled: false, viewport: { width: 390, height: 844 }
    });
    let noJavaScript;
    try {
      const nativePage = await nativeContext.newPage();
      await nativePage.goto(`${base}/galerias/`, { waitUntil: 'load' });
      const menu = nativePage.locator('.mobile-menu');
      const toggle = menu.locator('summary');
      const closed = !await menu.locator('nav').isVisible();
      const height = await nativePage.locator('.site-header').evaluate(e => e.getBoundingClientRect().height);
      await toggle.click();
      const links = await menu.locator('nav a:visible').count();
      await toggle.click();
      const closes = !await menu.locator('nav').isVisible();
      noJavaScript = { height, closed, links, closes };
      if (height > 72 || !closed || links !== 8 || !closes) {
        failures.push({ location: 'Native mobile menu without JavaScript', ...noJavaScript });
      }
    } finally {
      await nativeContext.close();
    }
    if (blocked) failures.push({ error: `${blocked} artwork requests hit the ad filter` });
    if (failures.length) throw new Error(JSON.stringify(failures));
    return { covers, galleries, images: galleries.reduce((n, g) => n + g.images, 0), blocked, alignedPhone, mobileNav, noJavaScript, failures };
  } finally {
    await page.unroute(pattern);
  }
}
