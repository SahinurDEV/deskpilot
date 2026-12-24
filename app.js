// Entrance: each part rises into place when it comes into view.
(() => {
  const parts = [...document.querySelectorAll('.rise')];
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (calm || !('IntersectionObserver' in window)) {
    parts.forEach(p => p.classList.add('in'));
  } else {
    const seen = new IntersectionObserver(entries => {
      entries.filter(e => e.isIntersecting).forEach((e, i) => {
        e.target.style.transitionDelay = `${Math.min(i, 5) * 70}ms`;
        e.target.classList.add('in');
        seen.unobserve(e.target);
      });
    }, { rootMargin: '0px 0px -8% 0px' });
    parts.forEach(p => seen.observe(p));
  }

  // Menu on small screens.
  const menu = document.getElementById('menu');
  document.querySelectorAll('[data-menu]').forEach(b =>
    b.addEventListener('click', () => menu.classList.toggle('open')));

  // Copy buttons.
  document.querySelectorAll('[data-copy]').forEach(b => b.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(b.dataset.copy);
      b.textContent = 'Copied';
    } catch {
      b.textContent = 'Select it';
    }
    setTimeout(() => (b.textContent = 'Copy'), 1600);
  }));

  // The demo: the AI writes the list from empty, while "You" works elsewhere.
  const demo = document.getElementById('demo');
  if (!demo) return;
  const ask = document.getElementById('ask');
  const lines = [...document.querySelectorAll('#paper div')];
  const ticks = [...demo.querySelectorAll('.tick')];
  const ai = document.getElementById('ai');
  const you = document.getElementById('you');
  const prompt = 'Open Notepad and write my list';
  const wait = ms => new Promise(done => setTimeout(done, ms));
  const wide = () => innerWidth > 920;
  const move = (who, left, top) => { who.style.left = left; who.style.top = top; };
  const place = (who, target, dx, dy) => {
    const box = demo.getBoundingClientRect();
    const at = target.getBoundingClientRect();
    move(who, `${at.left - box.left + dx}px`, `${at.top - box.top + dy}px`);
  };
  if (calm) {
    ask.textContent = prompt;
    lines.forEach(l => l.classList.add('show'));
    ticks.forEach(t => t.classList.add('show'));
    return;
  }
  (async function loop() {
    for (;;) {
      ask.textContent = '';
      lines.forEach(l => l.classList.remove('show'));
      ticks.forEach(t => t.classList.remove('show'));
      if (wide()) { move(ai, '30%', '62%'); move(you, '84%', '88%'); }
      else { place(ai, lines[0], 150, 6); place(you, demo.querySelector('.sheet .row'), 170, 26); }
      await wait(700);
      for (const letter of prompt) { ask.textContent += letter; await wait(34); }
      await wait(500);
      place(ai, lines[0], 110, 14);
      await wait(900);
      ticks[0].classList.add('show');
      for (const [i, line] of lines.entries()) {
        line.classList.add('show');
        place(ai, line, 130, 18);
        if (i === 1) you.style.top = wide() ? '78%' : you.style.top;
        await wait(650);
      }
      ticks[1].classList.add('show');
      if (wide()) move(you, '86%', '88%');
      await wait(900);
      ticks[2].classList.add('show');
      await wait(3200);
    }
  })();
})();
