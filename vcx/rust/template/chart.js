'use strict';
// The transcript page's side of chart frames. Each ```chart block is a sandboxed frame served from vcx://chart/<id>
// under its own CSP; this file hears the frames by postMessage, sizes them, relays vcx.live to the core (which fetches
// for them).
(() => {
  const INLINE_MIN_PX = 40;
  const INLINE_MAX_PX = 900;
  const READ_WAIT_MS = 2000;
  const FRAME = 'iframe[src^="vcx://chart/"]';

  const post = message => window.ipc.postMessage(JSON.stringify(message));
  const reads = new Map();
  let frames = 0, reading = 0;

  const frameOf = source => [...document.querySelectorAll(FRAME)].find(frame => frame.contentWindow === source);
  const key = frame => Number(frame.dataset.frame ||= String(++frames));

  function size(element, height) {
    const shown = Math.min(Math.max(height, INLINE_MIN_PX), INLINE_MAX_PX);
    element.style.height = shown + 'px';
  }

  function heard(event) {
    const element = frameOf(event.source);
    const message = event.data;
    if (!element || typeof message !== 'object' || !message || typeof message.vcx !== 'string') return;
    switch (message.vcx) {
      // A frame that loads again starts its feeds again: the ones of its earlier page stop.
      case 'hello': post({ type: 'chartStop', frame: key(element) }); element.dataset.heard = 'yes'; break;
      case 'size': if (Number.isFinite(message.height)) size(element, message.height); break;
      case 'live': post({ type: 'chartLive', frame: key(element), id: Number(message.id), url: String(message.url), seconds: Number(message.seconds) }); break;
      case 'open': post({ type: 'chartOpen', session: String(message.session), cwd: String(message.cwd) }); break;
      case 'read': {
        const done = reads.get(message.id);
        if (!done) break;
        reads.delete(message.id);
        const at = element.getBoundingClientRect();
        done({ items: (message.items || []).map(item => ({ ...item, box: [item.box[0] + at.x, item.box[1] + at.y, item.box[2], item.box[3]].map(Math.round) })), data: message.data || {} });
        break;
      }
    }
  }

  // The core's answer to vcx.live: handed to the frame that asked, or the feed stops when that frame is gone.
  function push(number, id, body) {
    const element = document.querySelector(`${FRAME}[data-frame="${number}"]`);
    if (!element?.isConnected) return post({ type: 'chartStop', frame: number });
    element.contentWindow.postMessage({ vcx: 'push', id, body }, '*');
  }

  // What a frame drew, its text and boxes in page coordinates, for checks: the frame answers its parent only.
  function read(element, selector) {
    const id = ++reading;
    return new Promise((done, fail) => {
      reads.set(id, done);
      element.contentWindow.postMessage({ vcx: 'read', id, selector }, '*');
      setTimeout(() => reads.delete(id) && fail(new Error('the frame did not answer')), READ_WAIT_MS);
    });
  }

  addEventListener('message', heard);
  window.vcxCharts = { push, read };
})();
