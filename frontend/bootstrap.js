/* Minimal Elm ports: durable intent IDs and accessible dialog focus. */
(() => {
  const key = 'ark-control-pending-request';
  const read = () => { try { return localStorage.getItem(key); } catch { return null; } };
  const save = value => { try { value ? localStorage.setItem(key, value) : localStorage.removeItem(key); } catch { /* Accepted jobs remain on the server. */ } };
  const app = Elm.Main.init({ flags: { pendingRequestId: read() } });
  app.ports.newIntent.subscribe(() => {
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    const id = Array.from(bytes, b => b.toString(16).padStart(2, '0')).join('');
    save(id);
    app.ports.intentReady.send(id);
  });
  app.ports.rememberIntent.subscribe(save);
  let previousFocus = null;
  app.ports.focusDialog.subscribe(open => {
    if (open) {
      if (!previousFocus) previousFocus = document.activeElement;
      requestAnimationFrame(() => requestAnimationFrame(() => {
        (document.getElementById('cancel-action') || document.getElementById('confirmation'))?.focus();
      }));
    } else {
      requestAnimationFrame(() => { previousFocus?.focus(); previousFocus = null; });
    }
  });
  document.addEventListener('keydown', event => {
    const dialog = document.getElementById('confirmation');
    if (!dialog || event.key !== 'Tab') return;
    const elements = [...dialog.querySelectorAll('button:not(:disabled), input:not(:disabled), [tabindex="0"]')];
    const first = elements[0], last = elements[elements.length - 1];
    if (!first) { event.preventDefault(); dialog.focus(); return; }
    if (event.shiftKey && (document.activeElement === first || !dialog.contains(document.activeElement))) {
      event.preventDefault(); last.focus();
    } else if (!event.shiftKey && (document.activeElement === last || !dialog.contains(document.activeElement))) {
      event.preventDefault(); first.focus();
    }
  });
})();
