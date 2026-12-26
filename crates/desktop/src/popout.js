// Runs inside the pop-out window: it has no frame, so closing and resizing go through the desktop shell.
(() => {
  const send = m => window.ipc.postMessage(m);
  window.close = () => send('close');
  window.resizeTo = (w, h) => send(`size ${w} ${h}`);
  const strip = (dir, cursor, css) => {
    const d = document.createElement('div');
    d.style.cssText = `position:fixed;z-index:2147483647;cursor:${cursor}-resize;-webkit-app-region:no-drag;app-region:no-drag;${css}`;
    d.addEventListener('mousedown', e => { if (e.button === 0) { e.preventDefault(); send('edge ' + dir); } });
    document.body.append(d);
  };
  addEventListener('DOMContentLoaded', () => {
    strip('n', 'ns', 'top:0;left:0;right:0;height:4px');
    strip('s', 'ns', 'bottom:0;left:0;right:0;height:4px');
    strip('w', 'ew', 'left:0;top:0;bottom:0;width:4px');
    strip('e', 'ew', 'right:0;top:0;bottom:0;width:4px');
    strip('nw', 'nwse', 'left:0;top:0;width:8px;height:8px');
    strip('ne', 'nesw', 'right:0;top:0;width:8px;height:8px');
    strip('sw', 'nesw', 'left:0;bottom:0;width:8px;height:8px');
    strip('se', 'nwse', 'right:0;bottom:0;width:8px;height:8px');
  });
})();
