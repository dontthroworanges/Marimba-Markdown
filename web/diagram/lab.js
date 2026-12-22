// Diagram Lab: the diagram form (form.js) in a page of its own, with files.
//
// In Diagram Lab (src/lab/main.rs) the window does the files, through messages:
//   page -> app   ready, state {name, dirty}, save {text, as}, open, new
//   app -> page   load {text, name}, saved {name}, failed {message}
// Opened in a browser on its own, it starts with a sample and has no files.
(() => {
  'use strict';

  const host = window.chrome && window.chrome.webview;
  const $ = (id) => document.getElementById(id);

  const state = {
    name: '',
    saved: '',
    // The text being saved, until the app says it is.
    saving: null,
  };

  function post(message) {
    if (host) host.postMessage(message);
  }

  // ---------------------------------------------------------------------------------------
  // The drawing, in Windows' colors

  let mermaidLoading = null;
  function loadMermaid() {
    if (!mermaidLoading) {
      mermaidLoading = new Promise((resolve, reject) => {
        const script = document.createElement('script');
        script.src = '../vendor/mermaid.js';
        script.charset = 'utf-8';
        script.onload = () => resolve(globalThis.mermaid);
        script.onerror = () => {
          mermaidLoading = null;
          reject(new Error('Mermaid could not be loaded.'));
        };
        document.head.append(script);
      });
    }
    return mermaidLoading;
  }

  const dark = window.matchMedia('(prefers-color-scheme: dark)');
  let drawCount = 0;
  let drawnTheme = null;

  async function draw(text) {
    const mermaid = await loadMermaid();
    const theme = dark.matches ? 'dark' : 'default';
    if (theme !== drawnTheme) {
      mermaid.initialize({ startOnLoad: false, securityLevel: 'strict', theme });
      drawnTheme = theme;
    }
    drawCount += 1;
    return mermaid.render(`lab-diagram-${drawCount}`, text);
  }

  const form = DiagramForm.create($('lab'), {
    draw,
    onEdit: showState,
    onHistory: showState,
  });
  form.setDark(dark.matches);
  dark.addEventListener('change', () => {
    form.setDark(dark.matches);
    drawnTheme = null;
    form.redraw();
  });

  // ---------------------------------------------------------------------------------------
  // The file

  function dirty() {
    return form.text !== state.saved;
  }

  let shown = null;
  function showState() {
    $('undo').disabled = !form.canUndo;
    $('redo').disabled = !form.canRedo;
    const name = state.name || 'Untitled';
    $('file-name').textContent = `${name}${dirty() ? ' (not saved)' : ''}`;
    const now = JSON.stringify({ name: state.name, dirty: dirty() });
    if (now !== shown) {
      shown = now;
      post({ type: 'state', name: state.name, dirty: dirty() });
    }
  }

  function load(text, name) {
    state.saved = text;
    state.name = name || '';
    form.load(text);
    showState();
  }

  function discardOk() {
    return !dirty() || window.confirm('Discard the changes that are not saved?');
  }

  function save(as) {
    if (!host) {
      form.announce('Saving needs Diagram Lab.');
      return;
    }
    state.saving = form.text;
    post({ type: 'save', text: form.text, as });
  }

  function openFile() {
    if (host && discardOk()) post({ type: 'open' });
  }

  function newDiagram() {
    if (!discardOk()) return;
    post({ type: 'new' });
    load(Flowchart.starter(), '');
    form.focusFirst();
  }

  $('new').addEventListener('click', newDiagram);
  $('open').addEventListener('click', openFile);
  $('save').addEventListener('click', () => save(false));
  $('save-as').addEventListener('click', () => save(true));
  $('undo').addEventListener('click', () => form.undo());
  $('redo').addEventListener('click', () => form.redo());

  // The file keys (the form has Ctrl+Z and Ctrl+Y).
  document.addEventListener('keydown', (event) => {
    if (!event.ctrlKey || event.altKey) return;
    const key = event.key.toLowerCase();
    let handled = true;
    if (key === 's') save(event.shiftKey);
    else if (key === 'o') openFile();
    else if (key === 'n') newDiagram();
    // From the toolbar: the form's own handler has the keys pressed in it.
    else if ((key === 'z' || key === 'y') && !form.root.contains(event.target)) {
      if (key === 'y' || event.shiftKey) form.redo();
      else form.undo();
    } else handled = false;
    if (handled) event.preventDefault();
  });

  if (host) {
    host.addEventListener('message', (event) => {
      const message = event.data;
      switch (message.type) {
        case 'load':
          load(message.text.replace(/^\uFEFF/, ''), message.name);
          break;
        case 'saved':
          if (state.saving !== null) state.saved = state.saving;
          state.saving = null;
          state.name = message.name || state.name;
          showState();
          form.announce(`Saved ${state.name}.`);
          break;
        case 'failed':
          state.saving = null;
          window.alert(message.message);
          break;
        default:
      }
    });
  }
  // A new diagram, until the app gives one to open.
  load(Flowchart.starter(), '');
  post({ type: 'ready' });

  // For tests: the text, and a way to make changes as the form does.
  globalThis.lab = {
    form,
    state: { get text() { return form.text; }, get model() { return form.model; } },
    change: (op) => form.change(op),
    undo: () => form.undo(),
    redo: () => form.redo(),
  };
})();
