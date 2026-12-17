{
  const ua = navigator.userAgent, main = document.querySelector('#main');
  const os = /Android|iPhone|iPad/.test(ua) ? '' : /Mac/.test(ua) && navigator.maxTouchPoints < 2 ? 'mac' : /Windows/.test(ua) ? 'win' : '';
  const link = os && document.querySelector('#' + os);
  if (link) { main.href = link.href; main.textContent = link.dataset.main; }
  for (const b of document.querySelectorAll('button[data-copy]')) {
    const text = b.textContent;
    b.onclick = async () => {
      await navigator.clipboard.writeText(document.getElementById(b.dataset.copy).textContent);
      b.textContent = b.dataset.done;
      setTimeout(() => { b.textContent = text; }, 1600);
    };
  }
  const video = document.querySelector('.video');
  video.onclick = e => {
    if (e.metaKey || e.ctrlKey || e.shiftKey) return;
    e.preventDefault();
    const player = document.createElement('iframe'), box = document.createElement('div');
    player.src = 'https://www.youtube-nocookie.com/embed/' + new URL(video.href).searchParams.get('v') + '?autoplay=1';
    player.title = video.getAttribute('aria-label');
    player.allow = 'autoplay; encrypted-media; fullscreen; picture-in-picture';
    player.allowFullscreen = true;
    player.referrerPolicy = 'strict-origin-when-cross-origin';
    box.className = 'video';
    box.append(player);
    video.replaceWith(box);
    player.focus();
  };
}
