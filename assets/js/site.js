(() => {
  const header = document.querySelector('[data-scroll-header]');

  if (header) {
    let height = header.getBoundingClientRect().height;
    let previousY = Math.max(0, window.scrollY);
    let distance = 0;
    let pending = false;

    const show = () => header.classList.remove('header-hidden');
    const menu = header.querySelector('.mobile-menu');
    const toggle = menu?.querySelector('.nav-toggle');
    const nav = menu?.querySelector('.main-nav');
    const compact = window.matchMedia('(max-width: 1200px)');
    const setMenu = open => {
      header.classList.toggle('menu-open', open);
      if (menu) menu.open = open;
      if (toggle) {
        toggle.textContent = open ? 'Cerrar' : 'Menú';
      }
      if (open) show();
    };
    const measure = () => {
      height = header.getBoundingClientRect().height;
      document.documentElement.style.setProperty('--header-height', `${height}px`);
    };

    // One passive, frame-batched document listener; no animation framework or
    // continuously running frame loop is needed for this direction change.
    const update = () => {
      pending = false;
      const maxY = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
      const y = Math.min(maxY, Math.max(0, window.scrollY));
      const delta = y - previousY;
      previousY = y;

      if (y <= height || menu?.open || header.contains(document.activeElement)) {
        distance = 0;
        show();
        return;
      }

      if (Math.sign(delta) !== Math.sign(distance)) distance = 0;
      distance += delta;
      if (distance > 16) {
        header.classList.add('header-hidden');
        distance = 0;
      } else if (distance < -8) {
        show();
        distance = 0;
      }
    };

    measure();
    header.classList.add('header-enhanced');
    if (menu && toggle && nav) {
      menu.addEventListener('toggle', () => {
        header.classList.toggle('menu-open', menu.open);
        toggle.textContent = menu.open ? 'Cerrar' : 'Menú';
        if (menu.open) show();
      });
      header.addEventListener('keydown', event => {
        if (event.key === 'Escape' && menu.open) {
          setMenu(false);
          toggle.focus();
        }
      });
      // Touch browsers can temporarily focus <body> between blur and click.
      // Only a known next focus target outside the header means keyboard exit.
      // Keep native links available until the browser has navigated away.
      header.addEventListener('focusout', event => {
        if (event.relatedTarget && !header.contains(event.relatedTarget)) setMenu(false);
      });
      document.addEventListener('pointerdown', event => {
        if (!header.contains(event.target)) setMenu(false);
      });
      compact.addEventListener('change', () => setMenu(false));
    }
    if ('ResizeObserver' in window) new ResizeObserver(measure).observe(header);
    else window.addEventListener('resize', measure, { passive: true });

    document.addEventListener('scroll', () => {
      if (!pending) {
        pending = true;
        requestAnimationFrame(update);
      }
    }, { passive: true });

    header.addEventListener('focusin', show);
    window.addEventListener('pageshow', () => {
      previousY = Math.max(0, window.scrollY);
      distance = 0;
      setMenu(false);
      show();
    });
  }

  document.querySelectorAll('.media-frame').forEach(frame => {
    const image = frame.querySelector('img');
    const error = frame.querySelector('.media-error');
    if (!image) return;

    const settle = () => {
      const failed = image.complete && image.naturalWidth === 0;
      frame.classList.remove('is-loading');
      frame.classList.toggle('is-error', failed);
      frame.classList.toggle('is-loaded', !failed);
      if (error) error.hidden = !failed;
    };

    // Register before checking complete, so cached and very fast responses
    // cannot leave an image stuck in its placeholder state.
    image.addEventListener('load', settle);
    image.addEventListener('error', settle);
    if (image.complete) settle();
    else frame.classList.add('is-loading');
  });

  document.documentElement.classList.add('ui-enhanced');
})();
