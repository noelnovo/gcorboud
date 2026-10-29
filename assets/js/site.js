(() => {
  const header = document.querySelector('[data-scroll-header]');

  if (header) {
    let height = header.getBoundingClientRect().height;
    let previousY = Math.max(0, window.scrollY);
    let distance = 0;
    let pending = false;

    const show = () => header.classList.remove('header-hidden');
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

      if (y <= height || header.contains(document.activeElement)) {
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
