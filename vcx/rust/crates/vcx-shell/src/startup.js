// Installed before the template's scripts, so even a missing or broken app.js can report why.
(() => {
  if (window !== top) return;
  window.ipc.postMessage(JSON.stringify({ type: 'documentStarted' }));
  const report = text => window.ipc.postMessage(JSON.stringify({ type: 'startupError', text }));
  const file = url => url.replace(/^vcx:\/\/template\//, '');
  addEventListener('error', event => {
    if (window.vcx) return;
    if (event.target instanceof HTMLScriptElement || event.target instanceof HTMLLinkElement) {
      report(`Could not load ${file(event.target.src || event.target.href)}`);
    } else if (event.message) {
      const at = event.filename ? `${file(event.filename)}:${event.lineno}:${event.colno} · ` : '';
      report(at + event.message);
    }
  }, true);
  addEventListener('unhandledrejection', event => {
    if (!window.vcx) report(`Unhandled rejection: ${event.reason}`);
  });
})();
