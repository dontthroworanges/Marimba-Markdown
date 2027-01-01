// The page: Tiptap (ProseMirror) for the visual view, a plain text box for the Markdown
// source, talking to the app through WebView2's message channel.
//
// The app owns files, Markdown, the ribbon and the panes. The page only ever sees ProseMirror
// JSON (src/bridge.rs has the node and mark names) or, in the source view, Markdown text.
//
// From the app
//   load {doc}                    a new document (undo starts empty)
//   source {markdown}             show the Markdown view with this text
//   visual                        show the visual view again, as it was
//   settings {zoom, fit, darkPage, theme, cursorSpace, windowDark, accent}
//   command {name, ...}           an editing command (see `commands`)
//   get {id, what}                reply {id, doc | markdown | blocks}; `spelling` is what there is
//                                 to check in the view that is showing: blocks or markdown
//   spelling {check, words: [[from, to, word]]}  underline the misspellings found in what get
//                                 `check` replied with, if it has not changed since
//   find {query, matchCase, wholeWords}   ("exact" and prefix* searches: `searchPattern`)
//   select {from, to, ratio}      select a range and scroll it `ratio` down the window
//   replace {changes: [[from, to, text, expected?]]}  (left alone unless `expected` is there)
//   replaceAll {text}             replace every match of the last `find`
//   setSource {markdown}          change the Markdown view's text, as one edit to undo
//   update {id, doc}              the document as changed by the app from what get `id` replied
//                                 with, as one edit to undo, if it has not changed since
//   saved · focus
//   clipboard {name}              take the cursor back from the ribbon, and reply clipboard {name}:
//                                 the app then runs the browser's cut, copy, paste or
//                                 pasteAndMatchStyle here (`Page::editing_command`)
//   watchUse {on}                 send `used` at the next click or key in the page
//   menu {id}                     reply menu {id, styles, kind, level, misspelled}: whether the
//                                 right-click menu can offer styles, and the style in use; and
//                                 the underlined word it is for, {from, to, word}
//   diagrams {id, sources, png}   reply {id, diagrams}: the Mermaid diagrams with these sources
//                                 drawn for an export (see `exportDiagrams`)
//   command {name: 'diagram', action: 'edit' | 'remove'}   the Diagram tab, for the selected
//                                 diagram (`state` has diagram: true while one is selected)
//   command {name: 'removeImage'}   the Image tab, for the selected picture (`state` has image:
//                                 {pos, attributes, standard} while one is selected)
// To the app
//   ready · changed · used · respell · idle {outline | source, words} · state {...} · reply {...} · matches {...} · menu {...} · clipboard {name}
//   shortcut {name} · wheel {delta} · openUrl {href} · editMedia {pos, attributes} · log {text}

import {
  Editor, Extension, Mark, Node, mergeAttributes,
  StarterKit, Code, CodeBlock, Highlight, TaskItem, TaskList,
  Table, TableCell, TableHeader, TableRow, Placeholder,
  Plugin, PluginKey, NodeSelection, TextSelection, Decoration, DecorationSet,
} from './vendor/tiptap.js';

const host = window.chrome?.webview;
const post = (message) => (host ? host.postMessage(message) : console.log('to app', message));
const log = (text) => post({ type: 'log', text: String(text) });

window.addEventListener('error', (event) => log(`error: ${event.message} at ${event.filename}:${event.lineno}`));
window.addEventListener('unhandledrejection', (event) => log(`unhandled: ${event.reason}`));

const page = document.getElementById('page');
const visual = document.getElementById('visual');
const source = document.getElementById('source');
const tableTools = document.getElementById('table-tools');

/** Grows a text box to fit its text, so the page scrolls rather than the box. */
function fit(textarea) {
  textarea.style.height = 'auto';
  const frame = textarea.offsetHeight - textarea.clientHeight;
  textarea.style.height = `${textarea.scrollHeight + frame}px`;
}

// ---------------------------------------------------------------- the dialect's extras

/** A `[[Page name]]` link to another Knowledge Base page. */
const PageLink = Mark.create({
  name: 'pageLink',
  inclusive: false,
  excludes: 'link',
  addAttributes() {
    return { page: { default: '' } };
  },
  parseHTML() {
    return [{ tag: 'a[data-page]', getAttrs: (dom) => ({ page: dom.getAttribute('data-page') }) }];
  },
  renderHTML({ mark }) {
    return ['a', { class: 'page-link', 'data-page': mark.attrs.page, title: `Page: ${mark.attrs.page}` }, 0];
  },
});

/** Runs `change(attrs)` on the node a node view shows, as one edit. */
function setAttrs(editor, getPos, attrs) {
  const pos = getPos();
  if (typeof pos !== 'number') return;
  editor.commands.command(({ tr }) => {
    const node = tr.doc.nodeAt(pos);
    if (!node) return false;
    tr.setNodeMarkup(pos, undefined, { ...node.attrs, ...attrs });
    return true;
  });
}

function removeNode(editor, getPos) {
  const pos = getPos();
  if (typeof pos !== 'number') return;
  editor.commands.command(({ tr }) => {
    const node = tr.doc.nodeAt(pos);
    if (!node) return false;
    tr.delete(pos, pos + node.nodeSize);
    return true;
  });
  editor.commands.focus();
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

const ALERT = /^[ \t]*>[ \t]*\[!(note|tip|important|warning|caution)\]/i;

/** What Markdown kept as written is, for its card: GitHub's alerts and footnotes by name. */
function rawKind(markdown) {
  const alert = ALERT.exec(markdown)?.[1].toLowerCase();
  if (alert) {
    const name = alert[0].toUpperCase() + alert.slice(1);
    return { title: `GitHub alert: ${name} (kept as written)`, alert };
  }
  if (/^ {0,3}\[\^[^\]\s]+\]:/.test(markdown)) return { title: 'GitHub footnotes (kept as written)' };
  return { title: 'Markdown the visual editor keeps as written' };
}

/** A card's header: a title, an optional note or control, and a remove button. */
function cardHeader(title, removeTip, onRemove, extra) {
  const header = element('div', 'card-header');
  header.contentEditable = 'false';
  header.append(element('span', 'title', title));
  if (extra) header.append(extra);
  const remove = element('button', 'remove', '✕');
  remove.title = removeTip;
  remove.addEventListener('mousedown', (event) => event.preventDefault());
  remove.addEventListener('click', onRemove);
  header.append(remove);
  return header;
}

/**
 * A block whose text is an attribute, edited in a text box on a card: display math and
 * Markdown the visual editor keeps as written. `describe` gives the card's title, and the kind of
 * alert it is, from the text.
 */
function sourceBlock({ name, attribute, describe, removeTip }) {
  return Node.create({
    name,
    group: 'block',
    atom: true,
    selectable: true,
    draggable: false,
    addAttributes() {
      return { [attribute]: { default: '' } };
    },
    parseHTML() {
      return [{ tag: `div[data-node="${name}"]` }];
    },
    renderHTML({ HTMLAttributes }) {
      return ['div', mergeAttributes(HTMLAttributes, { 'data-node': name })];
    },
    addNodeView() {
      return ({ node, getPos, editor }) => {
        const dom = element('div', 'card');
        dom.contentEditable = 'false';
        const text = element('textarea');
        text.spellcheck = false;
        text.value = node.attrs[attribute];
        text.addEventListener('input', () => {
          fit(text);
          setAttrs(editor, getPos, { [attribute]: text.value });
        });
        const header = cardHeader('', removeTip, () => removeNode(editor, getPos));
        const show = (value) => {
          const { title, alert } = describe(value);
          header.querySelector('.title').textContent = title;
          text.setAttribute('aria-label', title);
          if (alert) dom.dataset.alert = alert;
          else delete dom.dataset.alert;
        };
        show(text.value);
        dom.append(header, text);
        requestAnimationFrame(() => fit(text));
        return {
          dom,
          update(updated) {
            if (updated.type.name !== name) return false;
            show(updated.attrs[attribute]);
            if (text.value !== updated.attrs[attribute]) {
              text.value = updated.attrs[attribute];
              fit(text);
            }
            return true;
          },
          // The text box handles its own keys and clicks.
          stopEvent: (event) => event.target === text,
          ignoreMutation: () => true,
        };
      };
    },
  });
}

/** Inline math and inline Markdown kept as written: shown as text, edited by double-click. */
function sourceInline({ name, className, tip }) {
  return Node.create({
    name,
    group: 'inline',
    inline: true,
    atom: true,
    selectable: true,
    addAttributes() {
      return { [name === 'mathInline' ? 'latex' : 'markdown']: { default: '' } };
    },
    parseHTML() {
      return [{ tag: `span[data-node="${name}"]` }];
    },
    renderHTML({ HTMLAttributes }) {
      return ['span', mergeAttributes(HTMLAttributes, { 'data-node': name })];
    },
    addNodeView() {
      const attribute = name === 'mathInline' ? 'latex' : 'markdown';
      return ({ node, getPos, editor }) => {
        const dom = element('span', className, node.attrs[attribute] || ' ');
        dom.title = tip;
        dom.contentEditable = 'false';
        let input = null;
        const finish = (keep) => {
          if (!input) return;
          const value = input.value;
          input.remove();
          input = null;
          dom.hidden = false;
          if (keep && value !== node.attrs[attribute]) setAttrs(editor, getPos, { [attribute]: value });
          editor.commands.focus();
        };
        dom.addEventListener('dblclick', () => {
          if (input) return;
          input = element('input', 'inline-edit');
          input.value = node.attrs[attribute];
          input.size = Math.max(4, input.value.length + 1);
          input.addEventListener('input', () => { input.size = Math.max(4, input.value.length + 1); });
          input.addEventListener('keydown', (event) => {
            if (event.key === 'Enter') { event.preventDefault(); finish(true); }
            if (event.key === 'Escape') { event.preventDefault(); finish(false); }
          });
          input.addEventListener('blur', () => finish(true));
          dom.hidden = true;
          dom.after(input);
          input.focus();
          input.select();
        });
        return {
          dom,
          update(updated) {
            if (updated.type.name !== name) return false;
            node = updated;
            dom.textContent = updated.attrs[attribute] || ' ';
            return true;
          },
          stopEvent: (event) => input !== null && event.target === input,
          ignoreMutation: () => true,
          destroy: () => input?.remove(),
        };
      };
    },
  });
}

const VIDEO = /\.(mp4|webm|mov|m4v|avi|wmv)(\?|#|$)|youtube\.com\/|youtu\.be\/|vimeo\.com\/|microsoftstream\.com\//i;
const attributeOf = (attributes, key) => (attributes.find(([name]) => name === key) || [])[1] || '';

/** A picture or video on its own, with its address and alt text edited in the app. `standard`: it
 * is written `![alt text](address)` rather than `:::image …:::`. */
const Media = Node.create({
  name: 'media',
  group: 'block',
  atom: true,
  selectable: true,
  addAttributes() {
    return { attributes: { default: [] }, standard: { default: false } };
  },
  parseHTML() {
    return [{ tag: 'div[data-node="media"]' }];
  },
  renderHTML({ HTMLAttributes }) {
    return ['div', mergeAttributes(HTMLAttributes, { 'data-node': 'media' })];
  },
  addNodeView() {
    return ({ node, getPos, editor }) => {
      const dom = element('div', 'card');
      dom.contentEditable = 'false';
      const draw = ({ attributes, standard }) => {
        dom.replaceChildren();
        const address = attributeOf(attributes, 'source');
        const alt = attributeOf(attributes, 'alt-text');
        const video = VIDEO.test(address);
        const edit = element('button', 'edit', 'Edit…');
        edit.title = 'Change the address or alt text';
        edit.addEventListener('mousedown', (event) => event.preventDefault());
        edit.addEventListener('click', () => post({ type: 'editMedia', pos: getPos(), attributes }));
        dom.append(cardHeader(video ? 'Video' : 'Picture', 'Remove', () => removeNode(editor, getPos), edit));
        const preview = element('div', 'media-preview');
        if (video) {
          preview.append(element('span', 'caption', '▶ Video – plays in SharePoint'));
        } else if (/^https?:\/\//i.test(address)) {
          const image = element('img');
          image.src = address;
          image.alt = alt;
          image.addEventListener('error', () => {
            image.replaceWith(element('span', 'caption', 'The picture could not be shown from this address.'));
          });
          preview.append(image);
        } else {
          preview.append(element('span', 'caption', 'Use a web address readers can reach – SharePoint does not copy local pictures.'));
        }
        dom.append(preview, element('div', 'caption', address || '(no address)'));
        if (alt) dom.append(element('div', 'caption', `Alt text: ${alt}`));
        dom.append(element('div', 'caption', `Format: ${standard ? 'Standard Markdown' : 'SharePoint KB'}`));
      };
      draw(node.attrs);
      dom.addEventListener('dblclick', () => post({ type: 'editMedia', pos: getPos(), attributes: node.attrs.attributes }));
      return {
        dom,
        update(updated) {
          if (updated.type.name !== 'media') return false;
          node = updated;
          draw(updated.attrs);
          return true;
        },
        ignoreMutation: () => true,
      };
    };
  },
});

// ---------------------------------------------------------------- Mermaid diagrams

/** Mermaid (web/vendor/mermaid.js, from tools/mermaid.ps1) is big, so it is loaded the first time
 * the page has a diagram to draw. It sets `window.mermaid`. */
let mermaidLoading = null;
function loadMermaid() {
  mermaidLoading ??= new Promise((resolve, reject) => {
    const script = element('script');
    script.src = 'vendor/mermaid.js';
    script.charset = 'utf-8';
    script.onload = () => (window.mermaid ? resolve(window.mermaid) : reject(new Error('Mermaid did not start')));
    script.onerror = () => reject(new Error('Mermaid could not be loaded'));
    document.head.append(script);
  }).catch((error) => {
    mermaidLoading = null;
    throw error;
  });
  return mermaidLoading;
}

/** The previews on the page, redrawn when the page's background changes. */
const diagrams = new Set();
let diagramCount = 0;
/** The theme Mermaid was last set up with. */
let diagramTheme = null;
/** Diagrams are drawn one at a time, as Mermaid's settings are shared. */
let drawing = Promise.resolve();

/** Draws `text` with Mermaid, in the page's colors unless `theme` is given: Mermaid's drawing
 * ({svg, width, height, diagramType}), or a thrown error that says what is wrong with it. */
function drawDiagram(text, theme = settings.darkPage ? 'dark' : 'default') {
  const turn = drawing.then(async () => {
    const mermaid = await loadMermaid();
    if (theme !== diagramTheme) {
      // `stricter`: no links or scripts in a diagram; it is only a picture of the source.
      mermaid.initialize({ startOnLoad: false, securityLevel: 'stricter', theme });
      diagramTheme = theme;
    }
    return mermaid.render(`diagram-${++diagramCount}`, text);
  });
  drawing = turn.catch(() => {});
  return turn;
}

/** The page's diagrams for an export (`diagrams` from the app), in light colors as on paper,
 * whatever the page shows: for each source, {svg, width, height, alt, png?} or {problem}. The
 * SVG is as wide and high as the drawing, in pixels; the PNG (base64), for Word or a PDF, is
 * `png` times that (or twice, if `png` is only true). */
async function exportDiagrams(sources, png) {
  const drawn = [];
  for (const text of sources) {
    try {
      drawn.push(await diagramForExport(await drawDiagram(text, 'default'), png));
    } catch (error) {
      drawn.push({ problem: diagramProblem(error) });
    }
  }
  return drawn;
}

async function diagramForExport(drawing, png) {
  const svg = new DOMParser().parseFromString(drawing.svg, 'image/svg+xml').documentElement;
  if (svg.localName !== 'svg') throw new Error('Mermaid did not draw a picture');
  const box = svg.viewBox?.baseVal;
  const width = Math.ceil(drawing.width > 0 ? drawing.width : box?.width || 0);
  const height = Math.ceil(drawing.height > 0 ? drawing.height : box?.height || 0);
  if (!(width > 0 && height > 0)) throw new Error('the drawing has no size');
  // Its own size, not the page's width (Mermaid sizes it for a page that has CSS).
  svg.setAttribute('width', String(width));
  svg.setAttribute('height', String(height));
  svg.style.removeProperty('max-width');
  // Its accTitle and accDescr, or else what kind of diagram it is.
  const said = ['title', 'desc'].map((name) => svg.querySelector(`:scope > ${name}`)?.textContent.trim());
  const alt = said.filter(Boolean).join('. ') || diagramKind(drawing.diagramType);
  const text = new XMLSerializer().serializeToString(svg);
  const result = { svg: text, width, height, alt };
  if (png) result.png = await pngOf(text, width, height, typeof png === 'number' ? png : 2);
  return result;
}

/** What kind of diagram Mermaid says it drew (`flowchart-v2`, `stateDiagram`, `er`), in words:
 * "Flowchart", "State diagram", "Entity relationship diagram". */
function diagramKind(type) {
  const plain = String(type || '').replace(/-v\d+$/i, '').replace(/-?diagram$/i, '');
  if (!plain) return 'A diagram';
  const named = { er: 'entity relationship', c4: 'C4', xychart: 'XY chart', pie: 'pie chart', gantt: 'Gantt chart' };
  const words = named[plain.toLowerCase()]
    || plain.replace(/([a-z])([A-Z])/g, '$1 $2').replace(/[-_]+/g, ' ').toLowerCase();
  const name = words[0].toUpperCase() + words.slice(1);
  return /(chart|graph|map|line)$/i.test(name) ? name : `${name} diagram`;
}

/** The selected diagram (or the one in the panel), to export alone (`diagram` from the app): as
 * `diagramForExport` draws it, with `png` and `jpeg` pictures at those times its size, if asked
 * for, and its SVG for programs other than browsers if `portable` (see `withStylesWritten`); or
 * {problem}. */
async function exportSelectedDiagram(png, jpeg, portable) {
  const pos = selectedDiagram() ?? (diagramPanel.isOpen ? diagramPanel.pos : null);
  const node = pos === null ? null : editor?.state.doc.nodeAt(pos);
  if (!isDiagram(node)) return { problem: 'No diagram is selected.' };
  try {
    const drawn = await diagramForExport(await drawDiagram(node.textContent, 'default'), png);
    if (jpeg) drawn.jpeg = await pngOf(drawn.svg, drawn.width, drawn.height, jpeg, 'image/jpeg');
    if (portable) drawn.svg = withStylesWritten(drawn.svg);
    return drawn;
  } catch (error) {
    return { problem: diagramProblem(error) };
  }
}

/** An SVG drawing as programs other than browsers can show it, such as Word, with its look
 * written on its elements as plain attributes. Mermaid colors its shapes and lines with CSS: custom
 * properties (`fill="var(--_mb)"`, set in the drawing's `style`), colors worked out with
 * `color(from …)`, and any style sheet, none of which Word reads. It drew the shapes black and
 * the lines not at all. The drawing is put in the page for a moment, out of sight, so that the
 * browser works out each element's look; that is then written as attributes, the colors as
 * #rrggbb, and the CSS left out. Drop shadows (`filter`) are left out too. */
function withStylesWritten(svgText) {
  const inherited = ['fill', 'fill-opacity', 'stroke', 'stroke-width', 'stroke-opacity',
    'stroke-dasharray', 'stroke-linecap', 'stroke-linejoin', 'font-family', 'font-size',
    'font-weight', 'font-style', 'text-anchor', 'dominant-baseline'];
  const parsed = new DOMParser().parseFromString(svgText, 'image/svg+xml').documentElement;
  const holder = element('div');
  holder.style.cssText = 'position:fixed;left:-100000px;top:0;visibility:hidden;pointer-events:none';
  const svg = document.importNode(parsed, true);
  holder.append(svg);
  document.body.append(holder);
  try {
    const parts = [svg, ...svg.querySelectorAll('*')]
      .filter((part) => !['style', 'title', 'desc'].includes(part.localName));
    // Every look first: writing one changes those of the parts inside it.
    const looks = new Map();
    for (const part of parts) {
      const look = getComputedStyle(part);
      const values = {};
      for (const property of [...inherited, 'opacity', 'display']) {
        values[property] = look.getPropertyValue(property).trim();
      }
      looks.set(part, values);
    }
    for (const part of parts) {
      const look = looks.get(part);
      if (look.display === 'none' && !part.closest('defs')) {
        part.remove();
        continue;
      }
      const parent = looks.get(part.parentElement);
      for (const property of inherited) {
        // What a part has from the one it is in need not be written again.
        if (parent && parent[property] === look[property] && !part.hasAttribute(property)) continue;
        const value = plainValue(property, look[property]);
        if (value) part.setAttribute(property, value);
        else part.removeAttribute(property);
      }
      if (look.opacity && look.opacity !== '1') part.setAttribute('opacity', look.opacity);
      else part.removeAttribute('opacity');
      part.removeAttribute('style');
      part.removeAttribute('filter');
      for (const { name, value } of [...part.attributes]) {
        if (value.includes('var(')) part.removeAttribute(name);
      }
    }
    for (const sheet of svg.querySelectorAll('style')) sheet.remove();
    return new XMLSerializer().serializeToString(svg);
  } finally {
    holder.remove();
  }
}

/** A computed CSS value as an SVG attribute that any program reads: a color as #rrggbb (or
 * none), a reference as url(#id), a length without px. Empty if there is nothing to write. */
function plainValue(property, value) {
  if (!value) return '';
  if (property === 'fill' || property === 'stroke') {
    if (value === 'none' || value.startsWith('url(')) return value.replace(/["']/g, '');
    return plainColor(value);
  }
  return value.replace(/(\d)px\b/g, '$1').replace(/"/g, "'");
}

/** Any CSS color as #rrggbb, by painting it: `color(srgb …)` and the like included, which only
 * browsers read. A see-through color is none. */
const plainColor = (() => {
  const known = new Map();
  let context = null;
  return (value) => {
    if (known.has(value)) return known.get(value);
    context ??= Object.assign(element('canvas'), { width: 1, height: 1 }).getContext('2d', { willReadFrequently: true });
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = '#000000';
    context.fillStyle = value;
    context.fillRect(0, 0, 1, 1);
    const [r, g, b, a] = context.getImageData(0, 0, 1, 1).data;
    const hex = a === 0 ? 'none' : `#${[r, g, b].map((n) => n.toString(16).padStart(2, '0')).join('')}`;
    known.set(value, hex);
    return hex;
  };
})();

/** An SVG drawn on white at `wanted` times its size (less, if that would be more than 8192
 * pixels across), as a PNG (or the `type` given, such as a JPEG) in base64. */
async function pngOf(svg, width, height, wanted, type = 'image/png') {
  const scale = Math.max(1, Math.min(wanted, 8192 / Math.max(width, height)));
  const address = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
  try {
    const picture = new Image();
    picture.src = address;
    await picture.decode();
    const canvas = element('canvas');
    canvas.width = width * scale;
    canvas.height = height * scale;
    const context = canvas.getContext('2d');
    context.fillStyle = '#ffffff';
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(picture, 0, 0, canvas.width, canvas.height);
    const data = canvas.toDataURL(type, 0.92);
    return data.slice(data.indexOf(',') + 1);
  } finally {
    URL.revokeObjectURL(address);
  }
}

/** A diagram's problem, in a line: where it is and what it is. */
function diagramProblem(error) {
  const message = error?.shortMessage || error?.message || String(error);
  return error?.line ? `Line ${error.line}: ${message}` : message;
}

/** The live picture under a Mermaid code block. It is drawn a moment after typing stops; while
 * the source has a mistake the last good picture stays, faded, with the problem under it. It is
 * no part of the document: nothing in it is saved, undone or sent to the app. */
function diagramPreview(onKind = () => {}) {
  const dom = element('div', 'diagram');
  dom.contentEditable = 'false';
  const picture = element('div', 'diagram-picture');
  const problem = element('div', 'diagram-problem');
  problem.hidden = true;
  dom.append(picture, problem);
  let text = '';
  let drawn = null;
  let timer = 0;
  let latest = 0;
  async function draw() {
    clearTimeout(timer);
    const key = `${settings.darkPage}\n${text}`;
    if (key === drawn) return;
    const mine = ++latest;
    if (!text.trim()) {
      picture.replaceChildren();
      problem.textContent = 'This diagram is empty. Use Edit diagram to make it.';
      problem.classList.add('empty');
      problem.hidden = false;
      onKind('Diagram');
      drawn = key;
      return;
    }
    try {
      const { svg, diagramType } = await drawDiagram(text);
      if (mine !== latest) return;
      picture.innerHTML = svg;
      picture.classList.remove('stale');
      problem.hidden = true;
      onKind(diagramKind(diagramType));
      drawn = key;
    } catch (error) {
      if (mine !== latest) return;
      picture.classList.toggle('stale', picture.childElementCount > 0);
      problem.classList.remove('empty');
      problem.textContent = `The diagram has a mistake. ${diagramProblem(error)}`;
      problem.hidden = false;
      drawn = null;
    }
  }
  const preview = {
    dom,
    /** Shows `next`: at once when the page is first drawn, else once typing stops (sooner while
     * the diagram panel is open, so the drawing follows the form). */
    show(next, now) {
      if (next === text && drawn !== null) return;
      text = next;
      clearTimeout(timer);
      if (now) draw();
      else timer = setTimeout(draw, diagramPanel.isOpen ? 120 : 350);
    },
    redraw: draw,
    destroy() {
      clearTimeout(timer);
      latest++;
      diagrams.delete(preview);
    },
  };
  diagrams.add(preview);
  return preview;
}

/** Redraws the diagrams in the page's colors, after the background changes. (A preview already
 * drawn in them is left as it is.) */
let diagramsDark = false;
function redrawDiagrams() {
  if (diagramsDark === !!settings.darkPage) return;
  diagramsDark = !!settings.darkPage;
  for (const preview of diagrams) preview.redraw();
}

/** Code blocks on a card, with their language. A Mermaid diagram (language `mermaid`) is shown
 * drawn, without its source: it is selected as a whole, like a picture, and changed in the
 * diagram panel (`diagramPanel`), or in the Markdown view. */
const isMermaid = (language) => (language || '').trim().toLowerCase() === 'mermaid';
const isDiagram = (node) => node?.type.name === 'codeBlock' && isMermaid(node.attrs.language);

/** The diagram selected, or that the cursor is in: its position, or null. */
function selectedDiagram(state = editor?.state) {
  if (!state) return null;
  const { selection } = state;
  if (selection instanceof NodeSelection) return isDiagram(selection.node) ? selection.from : null;
  const { $from, $to } = selection;
  if ($from.depth > 0 && isDiagram($from.parent) && $from.sameParent($to)) return $from.before();
  return null;
}

function selectDiagram(view, pos) {
  if (typeof pos !== 'number') return;
  view.dispatch(view.state.tr.setSelection(NodeSelection.create(view.state.doc, pos)));
  view.focus();
}

/** A diagram's card: what kind it is, Edit diagram, and the drawing. Its source is in the
 * document, in a `pre` that is never shown. */
function diagramView({ node, getPos, editor }) {
  const dom = element('div', 'card code-card diagram-card');
  const edit = element('button', 'edit', 'Edit diagram');
  edit.title = 'Change the diagram in a form (or double-click it)';
  edit.addEventListener('mousedown', (event) => event.preventDefault());
  edit.addEventListener('click', () => diagramPanel.open(getPos()));
  const header = cardHeader('Diagram', 'Remove diagram', () => removeNode(editor, getPos), edit);
  const title = header.querySelector('.title');
  const pre = element('pre');
  const code = element('code');
  pre.append(code);
  const preview = diagramPreview((kind) => { title.textContent = kind; });
  dom.append(header, pre, preview.dom);
  preview.show(node.textContent, true);
  // A click anywhere on the card, its frame and header too, selects it (then Enter, or the
  // Diagram tab, edits it); a double-click edits it. Not on its buttons, which do their own.
  const onButton = (event) => !!event.target.closest?.('button');
  dom.addEventListener('mousedown', (event) => {
    if (event.button !== 0 || onButton(event)) return;
    event.preventDefault();
    selectDiagram(editor.view, getPos());
  });
  dom.addEventListener('dblclick', (event) => {
    if (!onButton(event)) diagramPanel.open(getPos());
  });
  return {
    dom,
    contentDOM: code,
    update(updated) {
      if (!isDiagram(updated)) return false;
      preview.show(updated.textContent, false);
      return true;
    },
    destroy() {
      preview.destroy();
    },
    // The card is the diagram's, not the editor's: only its hidden source is text.
    stopEvent: (event) => !code.contains(event.target),
    ignoreMutation: (mutation) => !code.contains(mutation.target),
  };
}

/** A diagram is selected whole: the cursor never stops in its hidden source. */
const diagramSelectionKey = new PluginKey('diagramSelection');
const diagramSelection = new Plugin({
  key: diagramSelectionKey,
  appendTransaction: (_transactions, _old, state) => {
    const { selection } = state;
    if (selection instanceof NodeSelection) return null;
    const pos = selectedDiagram(state);
    return pos === null ? null : state.tr.setSelection(NodeSelection.create(state.doc, pos));
  },
});

const KbCodeBlock = CodeBlock.extend({
  addProseMirrorPlugins() {
    return [...(this.parent?.() || []), diagramSelection];
  },
  addKeyboardShortcuts() {
    const parent = this.parent?.() || {};
    return {
      ...parent,
      // Enter on a selected diagram edits it.
      Enter: (props) => {
        const pos = selectedDiagram(this.editor.state);
        if (pos !== null) {
          diagramPanel.open(pos);
          return true;
        }
        return parent.Enter ? parent.Enter(props) : false;
      },
    };
  },
  addNodeView() {
    return (props) => {
      if (isDiagram(props.node)) return diagramView(props);
      const { node, getPos, editor } = props;
      const dom = element('div', 'card code-card');
      const language = element('input');
      language.placeholder = 'Language (optional)';
      language.spellcheck = false;
      language.value = node.attrs.language || '';
      const header = cardHeader('Code block', 'Remove code block', () => removeNode(editor, getPos), language);
      header.querySelector('.title').after(language);
      language.after(element('span', 'note'));
      language.addEventListener('input', () => {
        setAttrs(editor, getPos, { language: language.value.trim() || null });
      });
      const pre = element('pre');
      const code = element('code');
      pre.append(code);
      dom.append(header, pre);
      return {
        dom,
        contentDOM: code,
        update(updated) {
          // A diagram has a card of its own.
          if (updated.type.name !== 'codeBlock' || isDiagram(updated)) return false;
          const value = updated.attrs.language || '';
          if (document.activeElement !== language && language.value !== value) {
            language.value = value;
          }
          return true;
        },
        stopEvent: (event) => header.contains(event.target),
        ignoreMutation: (mutation) => header.contains(mutation.target),
      };
    };
  },
});

/** A cell's column alignment from Markdown (`:--`, `:-:`, `--:`), shown on the page. Every cell
 * of a column has it, so it moves with the column when columns are added or removed; the app
 * reads it from the header row (see `table` in src/bridge.rs). */
const cellAlign = {
  align: {
    default: null,
    parseHTML: (element) => element.style.textAlign || null,
    renderHTML: (attributes) => (attributes.align ? { style: `text-align: ${attributes.align}` } : {}),
  },
};
const KbTableCell = TableCell.extend({ addAttributes() { return { ...this.parent?.(), ...cellAlign }; } });
const KbTableHeader = TableHeader.extend({ addAttributes() { return { ...this.parent?.(), ...cellAlign }; } });

/** Keeps each table a Markdown table after any edit: its first row the header and the only one,
 * and every cell aligned as its column's header cell is. (A row added above the header becomes
 * the header; a row added below takes the column's alignment.) */
const tableShapeKey = new PluginKey('tableShape');
const KbTable = Table.extend({
  addProseMirrorPlugins() {
    return [
      ...(this.parent?.() || []),
      new Plugin({
        key: tableShapeKey,
        appendTransaction: (transactions, _old, state) => {
          if (!transactions.some((tr) => tr.docChanged)) return null;
          const { tableHeader, tableCell } = state.schema.nodes;
          const tr = state.tr;
          state.doc.descendants((node, pos) => {
            if (node.type.name !== 'table') return true;
            const header = node.firstChild;
            node.forEach((row, rowOffset, rowIndex) => {
              row.forEach((cell, cellOffset, column) => {
                const type = rowIndex === 0 ? tableHeader : tableCell;
                const align = rowIndex === 0 ? cell.attrs.align : (header.maybeChild(column)?.attrs.align ?? null);
                if (cell.type !== type || cell.attrs.align !== align) {
                  tr.setNodeMarkup(pos + 1 + rowOffset + 1 + cellOffset, type, { ...cell.attrs, align });
                }
              });
            });
            return false;
          });
          // Undone with the edit it follows (history joins appended transactions to it).
          return tr.docChanged ? tr : null;
        },
      }),
    ];
  },
});

/** Markdown allows code with other formatting (**`x`**); Tiptap's code mark excludes all. */
const KbCode = Code.extend({ excludes: '' });

/** The app's Word-style keys, where they differ from Tiptap's. */
const WordKeys = Extension.create({
  name: 'wordKeys',
  addKeyboardShortcuts() {
    return {
      'Mod-Shift-x': () => this.editor.commands.toggleStrike(),
      'Mod-Shift-s': () => true, // Save As, not strikethrough (handled before the editor).
      'Mod-Alt-c': () => this.editor.commands.toggleCode(),
      'Mod-e': () => true, // Tiptap's code key; the app's is Ctrl+Alt+C.
      'Mod-Shift-l': () => this.editor.commands.toggleBulletList(),
      'Mod-Shift-n': () => run({ name: 'kind', kind: 'normal' }),
      'Mod-Alt-0': () => run({ name: 'kind', kind: 'normal' }),
      ...Object.fromEntries([1, 2, 3, 4, 5, 6].map((level) =>
        [`Mod-Alt-${level}`, () => run({ name: 'kind', kind: 'heading', level })])),
    };
  },
});

// ---------------------------------------------------------------- search results

const findKey = new PluginKey('find');
const highlight = ({ from, to }, current) =>
  Decoration.inline(from, to, { class: current ? 'find-current' : 'find-match' });
const FindHighlights = Extension.create({
  name: 'findHighlights',
  addProseMirrorPlugins() {
    return [new Plugin({
      key: findKey,
      state: {
        init: () => DecorationSet.empty,
        apply(tr, set) {
          const meta = tr.getMeta(findKey);
          if (!meta) return tr.docChanged ? set.map(tr.mapping, tr.doc) : set;
          if (meta.all) {
            return DecorationSet.create(tr.doc, meta.all.map((match) =>
              highlight(match, match.from === meta.current?.from && match.to === meta.current?.to)));
          }
          // The current match moved from one to another.
          const changed = [[meta.from, false], [meta.to, true]].filter(([match]) => match);
          const old = changed.flatMap(([{ from, to }]) =>
            set.find(from, to).filter((shown) => shown.from === from && shown.to === to));
          return set.remove(old).add(tr.doc, changed.map(([match, current]) => highlight(match, current)));
        },
      },
      props: { decorations: (state) => findKey.getState(state) },
    })];
  },
});

// ---------------------------------------------------------------- misspellings

const spellingKey = new PluginKey('spelling');
/** Underlines the misspellings the app found. They move with the text until it is checked again.
 * The one at the end of which the user is typing waits until they have moved on: it may not be
 * the whole word yet. */
const SpellingUnderlines = Extension.create({
  name: 'spellingUnderlines',
  addProseMirrorPlugins() {
    return [new Plugin({
      key: spellingKey,
      state: {
        init: () => ({ all: DecorationSet.empty, shown: DecorationSet.empty, typing: null }),
        apply(tr, old) {
          const words = tr.getMeta(spellingKey);
          if (!words && !tr.docChanged && !tr.selectionSet) return old;
          let { all, typing } = old;
          if (words) {
            all = DecorationSet.create(tr.doc, words.map(({ from, to }) =>
              Decoration.inline(from, to, { class: 'misspelled' })));
          } else if (tr.docChanged) {
            all = all.map(tr.mapping, tr.doc);
          }
          // Undo is not typing.
          if (tr.docChanged) {
            const typed = tr.selection.empty && !tr.getMeta('history$');
            typing = typed ? tr.selection.head : null;
          } else if (tr.selectionSet && tr.selection.head !== typing) typing = null;
          const waiting = typing === null ? [] : all.find(typing, typing).filter((word) => word.to === typing);
          return { all, shown: waiting.length ? all.remove(waiting) : all, typing };
        },
      },
      props: { decorations: (state) => spellingKey.getState(state).shown },
    })];
  },
});

// ---------------------------------------------------------------- the editor

const extensions = [
  StarterKit.configure({
    code: false,
    codeBlock: false,
    underline: false,
    link: { openOnClick: false, autolink: true, linkOnPaste: true, HTMLAttributes: { rel: null, target: null } },
    heading: { levels: [1, 2, 3, 4, 5, 6] },
  }),
  KbCode,
  KbCodeBlock,
  Highlight,
  TaskList,
  TaskItem.configure({ nested: true }),
  KbTable.configure({ resizable: false }),
  TableRow,
  KbTableHeader,
  KbTableCell,
  PageLink,
  sourceInline({ name: 'mathInline', className: 'math-inline', tip: 'Equation (double-click to edit)' }),
  sourceInline({ name: 'rawInline', className: 'raw-inline', tip: 'Markdown kept as written (double-click to edit)' }),
  sourceBlock({ name: 'mathBlock', attribute: 'latex', describe: () => ({ title: 'Equation (LaTeX) – shown as $$ … $$' }), removeTip: 'Remove equation' }),
  sourceBlock({ name: 'rawBlock', attribute: 'markdown', describe: rawKind, removeTip: 'Remove' }),
  Media,
  WordKeys,
  FindHighlights,
  SpellingUnderlines,
  Placeholder.configure({ placeholder: 'Start writing your document...' }),
];

let editor = null;
let mode = 'visual';
let dirty = false;
let settings = { zoom: 1, fit: false, darkPage: false, theme: {}, cursorSpace: 33 };
/** Blank page added at the end after a heading jump, so the last heading can reach the top. */
let reachRoom = false;

// Unsaved changes: the page compares what it shows with what was last saved, so undoing back to
// it leaves no unsaved changes. `savedDoc` is the visual page as saved; `savedSource` the
// Markdown view's text as saved, or as it was shown while the page had no changes. Null: not
// known (changes made before the view was shown), so only a save clears them.
let savedDoc = null;
let savedSource = null;
/** The Markdown the app last gave the Markdown view (see `showSource`). */
let shownSource = null;
/** What each `get` for a save sent, by id, until the app says it is saved (see `saved`). */
const sent = new Map();

/** Tells the app whether the page differs from the saved file, when that changes. */
function markDirty() {
  const now = mode === 'source'
    ? savedSource === null || source.value !== savedSource
    : !editor || savedDoc === null || !editor.state.doc.eq(savedDoc);
  if (now !== dirty) {
    dirty = now;
    post({ type: now ? 'changed' : 'unchanged' });
  }
}

/** The app saved what `get` `id` sent: that is what the page compares with now. */
function saved(id) {
  const what = sent.get(id);
  sent.clear();
  // The app counts the page as saved; tell it if the page has changed since.
  dirty = false;
  if (what?.doc) savedDoc = what.doc;
  if (what?.markdown !== undefined) {
    // The visual page under the Markdown view matches the file too if the text is as shown.
    savedDoc = what.markdown === shownSource ? editor?.state.doc ?? null : null;
    savedSource = what.markdown;
  }
  markDirty();
}

/** A fresh editor for each document, so undo starts empty. `changed`: it differs from the saved
 * file already (the Markdown view's changes, shown in the visual view). */
function open(doc, changed = false) {
  diagramPanel.close({ restore: false });
  editor?.destroy();
  dirty = changed;
  reachRoom = false;
  // Tiptap keeps a paragraph at the end of the page, to type in after a table or a list, say. Left
  // to add it, it would do so as an edit, and a page just opened would have unsaved changes.
  // (An empty paragraph is not saved.)
  const content = doc.content || [];
  const ends = content[content.length - 1]?.type === 'paragraph';
  editor = new Editor({
    element: visual,
    extensions,
    content: ends ? doc : { ...doc, content: [...content, { type: 'paragraph' }] },
    enableContentCheck: true,
    onContentError: ({ error }) => log(`content error: ${error.message}`),
    editorProps: {
      attributes: { spellcheck: 'true', lang: navigator.language || 'en' },
      // While the pointer selects, the page stays still (see "selecting with the pointer").
      handleScrollToSelection: () => press !== null,
      handleClick(view, pos, event) {
        if (!event.ctrlKey) return false;
        const marks = view.state.doc.resolve(pos).marks();
        const link = marks.find((mark) => mark.type.name === 'link');
        if (link) {
          post({ type: 'openUrl', href: link.attrs.href });
          return true;
        }
        return false;
      },
    },
    onUpdate: () => {
      markDirty();
      scheduleIdle();
    },
    onSelectionUpdate: () => reportState(),
    onTransaction: ({ transaction }) => {
      if (transaction.docChanged) afterEdit();
      diagramPanel.follow(transaction);
      reportState();
      placeTableTools();
    },
  });
  savedDoc = changed ? null : editor.state.doc;
  savedSource = null;
  sent.clear();
  applySettings();
  findMatches();
  sendIdle();
}

// ---------------------------------------------------------------- the app's view settings

function applySettings() {
  const root = document.documentElement;
  const zoom = settings.fit ? 1 : settings.zoom;
  root.style.setProperty('--zoom', String(zoom));
  // The text theme (Settings › Theme Manager): CSS variables such as --h1-font and --p-size,
  // checked by the app (font names cannot end the value).
  for (const [name, value] of Object.entries(settings.theme || {})) {
    if (name.startsWith('--')) root.style.setProperty(name, value);
  }
  root.classList.toggle('dark-page', !!settings.darkPage);
  redrawDiagrams();
  diagramPanel.applyLook();
  // Scroll bars (and checkboxes) in the app's theme, not Windows'.
  root.style.colorScheme = settings.windowDark ? 'dark' : 'light';
  // Outlines on the page follow the Windows accent.
  if (settings.accent) root.style.setProperty('--accent', settings.accent);
  layoutPage();
  if (editor) {
    const below = Math.round(innerHeight * settings.cursorSpace / 100);
    editor.view.setProps({
      scrollThreshold: { top: 24, bottom: below, left: 0, right: 0 },
      scrollMargin: { top: 24, bottom: below, left: 0, right: 0 },
    });
  }
}

/** What scrolls the page: the window, or, while the diagram panel is open, the body, which is
 * the room left of the panel (so the page's scroll bar is beside the panel, not past it). */
function scroller() {
  return document.documentElement.classList.contains('diagram-editing')
    ? document.body
    : document.scrollingElement;
}

/** The page's width: as wide as the window (or the room beside the diagram panel) leaves room
 * for, between 320 and 900 pixels at 100% and that times the zoom (it keeps its line breaks),
 * or the whole room for Page Width. */
function layoutPage() {
  const room = scroller().clientWidth - 48;
  const zoom = settings.fit ? 1 : settings.zoom;
  const base = settings.fit ? Math.max(room, 320) : Math.min(Math.max(room, 320), 900);
  page.style.width = `${base * zoom}px`;
  page.style.minHeight = `${base * zoom * 11 / 8.5}px`;
  const cursorRoom = innerHeight * settings.cursorSpace / 100;
  const end = reachRoom ? Math.max(cursorRoom, innerHeight) : cursorRoom;
  page.style.paddingBottom = `calc(3rem + ${end}px)`;
  // The Markdown's lines wrap at the new width.
  if (!source.hidden) fit(source);
  placeTableTools();
}
window.addEventListener('resize', applySettings);

// ---------------------------------------------------------------- telling the app

let stateQueued = false;
let lastState = '';
function reportState() {
  // Once the button is up: the app redraws its ribbon for each report, on the thread that
  // passes the page the pointer.
  if (stateQueued || press) return;
  stateQueued = true;
  requestAnimationFrame(() => {
    stateQueued = false;
    const state = mode === 'source' ? sourceState() : visualState();
    const text = JSON.stringify(state);
    if (text !== lastState) {
      lastState = text;
      post({ type: 'state', ...state });
    }
  });
}

function visualState() {
  if (!editor) return {};
  const { state } = editor;
  const { from, to, empty } = state.selection;
  let kind = 'normal';
  let level = 0;
  for (let l = 1; l <= 6; l++) {
    if (editor.isActive('heading', { level: l })) { kind = 'heading'; level = l; }
  }
  if (kind === 'normal' && editor.isActive('blockquote')) kind = 'quote';
  let list = null;
  let checked = false;
  if (editor.isActive('taskItem')) {
    list = 'task';
    checked = !!editor.getAttributes('taskItem').checked;
  } else if (editor.isActive('orderedList')) list = 'numbered';
  else if (editor.isActive('bulletList')) list = 'bullet';
  const selected = state.doc.textBetween(from, to, '\n', ' ').slice(0, 500);
  return {
    bold: editor.isActive('bold') && kind !== 'heading',
    italic: editor.isActive('italic'),
    strike: editor.isActive('strike'),
    highlight: editor.isActive('highlight'),
    code: editor.isActive('code'),
    math: state.selection instanceof NodeSelection && state.selection.node.type.name === 'mathInline',
    kind,
    level,
    list,
    checked,
    hasSelection: !empty,
    selectedText: selected,
    caret: from,
    heading: headingAt(from),
    table: tableState(),
    link: linkState(),
    // A diagram is selected: the Diagram tab shows.
    diagram: selectedDiagram(state) !== null,
    image: selectedImage(),
  };
}

/** The selected picture or video, for the ribbon's Image tab. Null unless one is selected. */
function selectedImage() {
  const { selection } = editor.state;
  if (!(selection instanceof NodeSelection) || selection.node.type.name !== 'media') return null;
  const { attributes, standard } = selection.node.attrs;
  return { pos: selection.from, attributes, standard };
}

/** The link at the cursor, for the ribbon's Link tab: a web link's address or a page link's
 * page, and its text. Null when the cursor or selection is not in a single link. */
function linkState() {
  const at = linkAt();
  if (!at) return null;
  const text = editor.state.doc.textBetween(at.from, at.to, ' ', ' ');
  return at.mark.type.name === 'link'
    ? { kind: 'web', href: at.mark.attrs.href || '', text }
    : { kind: 'page', href: at.mark.attrs.page || '', text };
}

/** The link (web or page) the selection is in, and the range of text it covers: next to each
 * other, text with the same link is one link. A cursor at either edge of a link is in it, as in
 * Word. */
function linkAt(state = editor.state) {
  const { selection } = state;
  const { $from, from, to } = selection;
  if (!(selection instanceof TextSelection) || !$from.parent.inlineContent) return null;
  const parent = $from.parent;
  const isLink = (mark) => mark.type.name === 'link' || mark.type.name === 'pageLink';
  // The child after the cursor, else (at a link's end) the one before.
  let index = $from.index();
  let child = parent.maybeChild(index);
  let mark = child?.marks.find(isLink);
  if (!mark && $from.textOffset === 0 && index > 0) {
    index -= 1;
    child = parent.child(index);
    mark = child.marks.find(isLink);
  }
  if (!mark) return null;
  // Its range: the children around it with the same mark.
  let childStart = 0;
  for (let i = 0; i < index; i++) childStart += parent.child(i).nodeSize;
  let rangeFrom = childStart;
  for (let i = index - 1; i >= 0 && mark.isInSet(parent.child(i).marks); i--) {
    rangeFrom -= parent.child(i).nodeSize;
  }
  let rangeTo = childStart + child.nodeSize;
  for (let i = index + 1; i < parent.childCount && mark.isInSet(parent.child(i).marks); i++) {
    rangeTo += parent.child(i).nodeSize;
  }
  const start = $from.start();
  const range = { mark, from: start + rangeFrom, to: start + rangeTo };
  return from >= range.from && to <= range.to ? range : null;
}

/** The Link tab's commands (see `LinkCommand` in src/app/mod.rs). */
function linkCommand(command) {
  const at = linkAt();
  if (!at) return false;
  const chain = () => editor.chain().focus();
  switch (command.action) {
    // Before Edit Link: the whole link, which the dialog's text then replaces.
    case 'select': return chain().setTextSelection({ from: at.from, to: at.to }).run();
    case 'remove':
      return chain().command(({ tr }) => {
        tr.removeMark(at.from, at.to, at.mark.type);
        return true;
      }).run();
    default: return false;
  }
}

/** The Diagram tab's commands (see `DiagramCommand` in src/app/mod.rs), for the selected
 * diagram, or the one in the panel. */
function diagramCommand(command) {
  const pos = selectedDiagram() ?? (diagramPanel.isOpen ? diagramPanel.pos : null);
  if (pos === null) return false;
  switch (command.action) {
    case 'edit':
      diagramPanel.open(pos);
      return true;
    case 'remove':
      diagramPanel.close({ restore: false });
      return editor.chain().focus().command(({ tr }) => {
        const node = tr.doc.nodeAt(pos);
        if (!isDiagram(node)) return false;
        tr.delete(pos, pos + node.nodeSize);
        return true;
      }).run();
    default: return false;
  }
}

// ---------------------------------------------------------------- the diagram panel

/** The diagram form (web/diagram/form.js, as in Diagram Lab) in a panel at the right of the
 * window, for one diagram in the document. The page narrows to the room beside it, so nothing
 * is under it. Each change made in the form is an edit to that diagram's source in the
 * document, and the diagram on the page is redrawn from it, so the panel and the document
 * never differ. The page can still be used while it is open: selecting another diagram brings
 * that one into the panel. Done or Escape closes it. */
const diagramPanel = (() => {
  const panel = document.getElementById('diagram-panel');
  const body = document.getElementById('diagram-panel-body');
  const undoButton = document.getElementById('diagram-undo');
  const redoButton = document.getElementById('diagram-redo');
  /** The diagram's position in the document while the panel is open, else null. */
  let pos = null;
  let form = null;
  let writing = false;
  let loading = null;
  let hideTimer = 0;
  /** The diagram's card on the page, outlined while it is in the panel. */
  let marked = null;

  function script(src) {
    return new Promise((resolve, reject) => {
      const tag = element('script');
      tag.src = src;
      tag.charset = 'utf-8';
      tag.onload = resolve;
      tag.onerror = () => reject(new Error(`${src} could not be loaded`));
      document.head.append(tag);
    });
  }

  /** The form's scripts, the first time it is needed. */
  function loadForm() {
    loading ??= script('diagram/flowchart.js')
      .then(() => script('diagram/form.js'))
      .catch((error) => {
        loading = null;
        throw error;
      });
    return loading;
  }

  const diagramAt = (at) => (editor && typeof at === 'number' ? editor.state.doc.nodeAt(at) : null);
  const current = () => {
    const node = diagramAt(pos);
    return isDiagram(node) ? node : null;
  };
  const card = () => {
    const dom = pos === null ? null : editor?.view.nodeDOM(pos);
    return dom instanceof HTMLElement && dom.classList.contains('diagram-card') ? dom : null;
  };

  /** The panel in the app's colors. */
  function applyLook() {
    panel.classList.toggle('dark', !!settings.windowDark);
    form?.setDark(!!settings.windowDark);
  }

  function showHistory() {
    undoButton.disabled = !form?.canUndo;
    redoButton.disabled = !form?.canRedo;
  }

  /** The page in the room left of the panel (or the whole window again), scrolled where it was. */
  function makeRoom(open) {
    const root = document.documentElement;
    if (root.classList.contains('diagram-editing') === open) return;
    const top = scroller().scrollTop;
    root.classList.toggle('diagram-editing', open);
    layoutPage();
    scroller().scrollTop = top;
  }

  function mark() {
    const now = card();
    if (now === marked) return;
    marked?.classList.remove('editing');
    now?.classList.add('editing');
    marked = now;
  }

  /** Opens the panel for the diagram at `at`, or brings that diagram into it. */
  async function open(at, { focus = true } = {}) {
    if (!editor || mode !== 'visual' || !isDiagram(diagramAt(at))) return;
    clearTimeout(hideTimer);
    const same = pos === at && form !== null;
    pos = at;
    // The diagram is selected on the page while it is in the panel.
    const { selection } = editor.state;
    if (!(selection instanceof NodeSelection && selection.from === at)) {
      editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, at)));
    }
    try {
      await loadForm();
    } catch (error) {
      log(`the diagram form could not be loaded: ${error.message}`);
      pos = null;
      return;
    }
    const node = current();
    if (pos !== at || !node) return;
    form ??= DiagramForm.create(body, { onEdit: write, onHistory: showHistory });
    applyLook();
    if (!same) form.load(node.textContent);
    panel.hidden = false;
    // The page narrows beside the panel, and the diagram is brought into view.
    makeRoom(true);
    mark();
    card()?.scrollIntoView({ block: 'nearest' });
    // The next frame, so that it slides in from where it is hidden.
    requestAnimationFrame(() => panel.classList.add('open'));
    if (focus) form.focusFirst();
    reportState();
  }

  /** Closes the panel. When the panel had the focus, the diagram is selected again (unless
   * `restore` is false). */
  function close({ restore = true } = {}) {
    if (pos === null) return;
    const at = pos;
    const inside = panel.contains(document.activeElement);
    pos = null;
    mark();
    panel.classList.remove('open');
    makeRoom(false);
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      panel.hidden = true;
    }, 200);
    if (!restore || !inside || !editor) return;
    if (mode === 'visual' && isDiagram(diagramAt(at))) selectDiagram(editor.view, at);
    else editor.commands.focus();
  }

  /** A change made in the form: the diagram's source becomes `text`, as one edit. */
  function write(text) {
    const node = current();
    if (!node) {
      close({ restore: false });
      return;
    }
    if (node.textContent === text) return;
    const from = pos + 1;
    const to = from + node.content.size;
    const { tr } = editor.state;
    if (text) tr.replaceWith(from, to, editor.schema.text(text));
    else tr.delete(from, to);
    writing = true;
    try {
      editor.view.dispatch(tr);
    } finally {
      writing = false;
    }
  }

  /** After any change to the document or its selection: the diagram's new position, and its
   * source if it was changed from elsewhere. The panel closes if the diagram is gone, and
   * another diagram selected on the page is brought into it. */
  function follow(transaction) {
    if (pos === null) return;
    if (transaction.docChanged) {
      pos = transaction.mapping.map(pos);
      const node = current();
      if (!node) {
        // Not while the editor is still handling this edit.
        setTimeout(() => close({ restore: false }), 0);
        return;
      }
      if (!writing) form?.replace(node.textContent);
      mark();
    }
    if (transaction.selectionSet) {
      const other = selectedDiagram(editor.state);
      if (other !== null && other !== pos) setTimeout(() => open(other, { focus: false }), 0);
    }
  }

  document.getElementById('diagram-done').addEventListener('click', () => close());
  undoButton.addEventListener('click', () => form?.undo());
  redoButton.addEventListener('click', () => form?.redo());
  panel.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
      return;
    }
    // Ctrl+Z and Ctrl+Y from the panel's own buttons (the form has its own keys).
    if (event.ctrlKey && !event.altKey && !form?.root.contains(event.target)) {
      const key = event.key.toLowerCase();
      if (key === 'z' || key === 'y') {
        event.preventDefault();
        if (key === 'y' || event.shiftKey) form?.redo();
        else form?.undo();
      }
    }
  });

  return {
    get isOpen() { return pos !== null; },
    get pos() { return pos; },
    /** Whether the focus is in the panel, rather than on the page. */
    get hasFocus() { return pos !== null && panel.contains(document.activeElement); },
    open,
    close,
    follow,
    applyLook,
    undo: () => form?.undo(),
    redo: () => form?.redo(),
  };
})();

/** The table the cursor is in, for the ribbon's Table Layout tab: where in it, its size, and
 * the column's alignment. Null outside a table. */
function tableState() {
  const at = tableAt();
  if (!at) return null;
  return {
    row: at.row,
    column: at.column,
    rows: at.table.childCount,
    columns: at.table.firstChild.childCount,
    align: at.table.firstChild.maybeChild(at.column)?.attrs.align || 'none',
  };
}

/** The innermost table at the selection's start: the node, its position and depth, and the row
 * and column of the cell. A cell selection starts at the edge of its first cell. */
function tableAt(state = editor.state) {
  const { $from } = state.selection;
  for (let depth = $from.depth; depth > 0; depth--) {
    if ($from.node(depth).type.name !== 'table') continue;
    const row = $from.index(depth);
    const column = $from.depth > depth ? $from.index(depth + 1) : 0;
    return { table: $from.node(depth), pos: $from.before(depth), depth, row, column };
  }
  return null;
}

/** The position of each cell in the table at `tablePos`, by row then column. */
function cellPositions(table, tablePos) {
  const rows = [];
  table.forEach((row, rowOffset) => {
    const cells = [];
    row.forEach((_cell, cellOffset) => cells.push(tablePos + 1 + rowOffset + 1 + cellOffset));
    rows.push(cells);
  });
  return rows;
}

/** The columns the selection covers in the table at the cursor: every one a cell selection
 * spans, or the cursor's. */
function selectedColumns(at) {
  const columns = new Set([at.column]);
  // A cell selection's cells: each one's position is in its row, before the cell.
  editor.state.selection.forEachCell?.((_cell, pos) => {
    const $cell = editor.state.doc.resolve(pos);
    if ($cell.depth === at.depth + 1 && $cell.before(at.depth) === at.pos) columns.add($cell.index());
  });
  return [...columns];
}

/** Table Layout's commands (see `TableCommand` in src/app/mod.rs). */
function tableCommand(command) {
  const at = tableAt();
  if (!at) return false;
  const chain = () => editor.chain().focus();
  const cells = cellPositions(at.table, at.pos);
  const last = (list) => list[list.length - 1];
  switch (command.action) {
    case 'rowAbove': return chain().addRowBefore().run();
    case 'rowBelow': return chain().addRowAfter().run();
    case 'columnLeft': return chain().addColumnBefore().run();
    case 'columnRight': return chain().addColumnAfter().run();
    // The last row or column goes with its table, as in Word.
    case 'deleteRow': return chain().deleteRow().run() || chain().deleteTable().run();
    case 'deleteColumn': return chain().deleteColumn().run() || chain().deleteTable().run();
    case 'deleteTable': return chain().deleteTable().run();
    case 'selectCell': return chain().setCellSelection({ anchorCell: cells[at.row][at.column] }).run();
    case 'selectRow': return chain().setCellSelection({ anchorCell: cells[at.row][0], headCell: last(cells[at.row]) }).run();
    case 'selectColumn': return chain().setCellSelection({ anchorCell: cells[0][at.column], headCell: last(cells)[at.column] }).run();
    case 'selectTable': return chain().setCellSelection({ anchorCell: cells[0][0], headCell: last(last(cells)) }).run();
    case 'align': {
      const align = command.align === 'none' ? null : command.align;
      const columns = selectedColumns(at);
      return chain().command(({ tr }) => {
        for (const row of cells) {
          for (const column of columns) {
            const pos = row[column];
            const cell = pos !== undefined && tr.doc.nodeAt(pos);
            if (cell) tr.setNodeMarkup(pos, undefined, { ...cell.attrs, align });
          }
        }
        return true;
      }).run();
    }
    case 'split': return splitTable(at);
    case 'sort': return sortTable(at, command.descending);
    case 'toText': return tableToText(at, command.separator);
    default: return false;
  }
}

/** Word's Split Table: the cursor's row and those below it become a table of their own, its
 * first row the header, with an empty paragraph between the two for the cursor. */
function splitTable(at) {
  if (at.row === 0) return false;
  const { schema } = editor.state;
  const rows = [];
  at.table.forEach((row) => rows.push(row));
  const first = at.table.type.create(at.table.attrs, rows.slice(0, at.row));
  const second = at.table.type.create(at.table.attrs, rows.slice(at.row));
  const paragraph = schema.nodes.paragraph.create();
  return editor.chain().focus().command(({ tr }) => {
    tr.replaceWith(at.pos, at.pos + at.table.nodeSize, [first, paragraph, second]);
    tr.setSelection(TextSelection.create(tr.doc, at.pos + first.nodeSize + 1));
    return true;
  }).run();
}

/** Sorts the rows under the header by the cursor's column: text compared as people read it,
 * numbers by value. */
function sortTable(at, descending) {
  const rows = [];
  at.table.forEach((row) => rows.push(row));
  const [header, ...body] = rows;
  if (body.length < 2) return false;
  const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
  const key = (row) => row.maybeChild(at.column)?.textContent.trim() ?? '';
  const sorted = [...body].sort((a, b) => collator.compare(key(a), key(b)) * (descending ? -1 : 1));
  if (sorted.every((row, index) => row === body[index])) return true;
  const start = at.pos + 1 + header.nodeSize;
  return editor.chain().focus().command(({ tr }) => {
    tr.replaceWith(start, at.pos + at.table.nodeSize - 1, sorted);
    return true;
  }).run();
}

/** Word's Convert to Text: a paragraph for each row, its cells' text separated by tabs or
 * commas. Formatting in the cells stays. */
function tableToText(at, separator) {
  const { schema } = editor.state;
  const between = schema.text(separator === 'comma' ? ', ' : '\t');
  const paragraphs = [];
  at.table.forEach((row) => {
    const inline = [];
    row.forEach((cell, _offset, column) => {
      if (column > 0) inline.push(between);
      cell.forEach((block, _blockOffset, index) => {
        if (index > 0) inline.push(schema.text(' '));
        if (block.isTextblock) block.content.forEach((node) => inline.push(node));
        else if (block.textContent) inline.push(schema.text(block.textContent));
      });
    });
    paragraphs.push(schema.nodes.paragraph.create(null, inline));
  });
  return editor.chain().focus().command(({ tr }) => {
    tr.replaceWith(at.pos, at.pos + at.table.nodeSize, paragraphs);
    tr.setSelection(TextSelection.create(tr.doc, at.pos + 1));
    return true;
  }).run();
}

function sourceState() {
  const from = source.selectionStart;
  const to = source.selectionEnd;
  // The length lets the app tell how far the headings after the cursor have moved since it last
  // had them (they come when typing pauses; the cursor comes at once).
  return { kind: 'normal', level: 0, list: null, hasSelection: to > from, selectedText: source.value.slice(from, to).slice(0, 500), caret: from, length: source.value.length };
}

/**
 * Which of outline()'s headings the cursor at `pos` is under: the last one starting at or before
 * it, by index (-1 before the first). Sent with the cursor, so the Navigation pane does not
 * compare it with heading positions from before the latest typing.
 */
function headingAt(pos) {
  let index = -1;
  editor.state.doc.nodesBetween(0, pos, (node, start) => {
    if (node.type.name === 'heading') {
      if (start + 1 <= pos) index++;
      return false;
    }
    return node.type.name !== 'codeBlock';
  });
  return index;
}

/** The headings, with where each starts, and whether it is on the page itself (`top`), not in a
 * list or a quote. */
function outline() {
  const headings = [];
  editor.state.doc.descendants((node, pos, parent) => {
    if (node.type.name === 'heading') {
      headings.push({ level: node.attrs.level, text: node.textContent, pos, top: parent === editor.state.doc });
      return false;
    }
    return node.type.name !== 'codeBlock';
  });
  return headings;
}

// Work that reads the whole document runs once typing pauses.
let idleTimer = 0;
function scheduleIdle() {
  clearTimeout(idleTimer);
  idleTimer = setTimeout(sendIdle, 250);
}
function sendIdle() {
  clearTimeout(idleTimer);
  if (mode === 'source') post({ type: 'idle', source: source.value, words: sourceWords(source.value) });
  else if (editor) post({ type: 'idle', outline: outline(), words: visualWords() });
  refreshMatches();
}

/** The words in `text`: runs of characters between spaces, with a letter or digit in them. */
const countWords = (text) => text.match(/[\p{L}\p{N}]\S*/gu)?.length ?? 0;

/** The words in each block (which an edit replaces rather than changes). */
const blockWords = new WeakMap();

function visualWords() {
  let words = 0;
  editor.state.doc.descendants((node) => {
    if (!node.isTextblock) return true;
    let count = blockWords.get(node);
    if (count === undefined) {
      count = countWords(node.textBetween(0, node.content.size, undefined, ' '));
      blockWords.set(node, count);
    }
    words += count;
    return false;
  });
  return words;
}

/** The words in Markdown, leaving out what is not text on the page: properties, pictures, the
 * addresses of links, code block fences, list numbers and check boxes. */
function sourceWords(markdown) {
  return countWords(markdown
    .replace(/^---\n[\s\S]*?\n---[ \t]*(?:\n|$)/, '')
    .replace(/^:::.*$/gm, ' ')
    .replace(/^[ \t]*(?:```|~~~).*$/gm, ' ')
    .replace(/^[ \t>]*\d+[.)][ \t]/gm, ' ')
    .replace(/^[ \t>]*[-*+][ \t]+\[[ xX]\]/gm, ' ')
    .replace(/\]\([^)\n]*\)/g, ']')
    .replace(/\|/g, ' '));
}

// ---------------------------------------------------------------- commands

/** Moves a heading ({pos, text}) and everything under it before another, or to the end of the
 * page, as one edit, and goes to it. Headings that have moved or changed since the app read them
 * are left alone. */
function moveSection(heading, before) {
  let moved = null;
  editor.commands.command(({ tr }) => {
    const { doc } = tr;
    const at = ({ pos, text }) => {
      const node = pos >= 0 && pos < doc.content.size ? doc.nodeAt(pos) : null;
      const found = node?.type.name === 'heading' && node.textContent === text && doc.resolve(pos).depth === 0;
      return found ? node : null;
    };
    const first = at(heading);
    if (!first || (before && !at(before))) return false;
    // The empty paragraph that the editor keeps at the end stays there.
    const last = doc.lastChild;
    const bottom = doc.content.size - (last.type.name === 'paragraph' && !last.childCount ? last.nodeSize : 0);
    let end = bottom;
    doc.forEach((node, pos) => {
      if (pos > heading.pos && pos < end && node.type.name === 'heading' && node.attrs.level <= first.attrs.level) end = pos;
    });
    const target = before ? before.pos : bottom;
    if (target >= heading.pos && target <= end) return false;
    const section = doc.slice(heading.pos, end).content;
    tr.delete(heading.pos, end);
    const place = tr.mapping.map(target);
    tr.insert(place, section);
    moved = place + 1;
    return true;
  });
  if (moved === null) log('the section was not moved: the page has changed');
  else {
    select(moved, moved, 0);
    sendIdle();
  }
}

function liftQuote(chain) {
  return editor.isActive('blockquote') ? chain.lift('blockquote') : chain;
}

const LIST_TYPES = { bullet: 'bulletList', numbered: 'orderedList', task: 'taskList' };
const MARKS = { bold: 'Bold', italic: 'Italic', strike: 'Strike', highlight: 'Highlight', code: 'Code' };

function insertLinked(mark, attrs, text) {
  const { state } = editor;
  const { from, to, empty } = state.selection;
  const selected = state.doc.textBetween(from, to, ' ', ' ');
  const label = text || (empty ? (attrs.href || attrs.page) : '');
  const chain = editor.chain().focus();
  if (label && label !== selected) {
    chain.insertContent({ type: 'text', text: label, marks: [{ type: mark, attrs }] }).run();
  } else {
    chain.setMark(mark, attrs).run();
  }
}

function toggleMath() {
  const { state } = editor;
  const { selection } = state;
  if (selection instanceof NodeSelection && selection.node.type.name === 'mathInline') {
    const latex = selection.node.attrs.latex;
    editor.chain().focus().command(({ tr }) => {
      tr.replaceWith(selection.from, selection.to, latex ? state.schema.text(latex) : []);
      return true;
    }).run();
    return;
  }
  const latex = state.doc.textBetween(selection.from, selection.to, ' ', ' ') || 'x';
  editor.chain().focus().insertContent({ type: 'mathInline', attrs: { latex } }).run();
}

function sourceCommand(name) {
  source.focus();
  if (name === 'undo' || name === 'redo') document.execCommand(name);
}

function run(command) {
  if (mode === 'source') {
    sourceCommand(command.name);
    return true;
  }
  if (!editor) return false;
  // While the diagram panel has the focus, the ribbon's Undo and Redo are the panel's; anything
  // else is for the document, so the panel closes first. (When the page has it, the ribbon is
  // the page's, and the panel stays open beside it.)
  if (diagramPanel.hasFocus) {
    if (command.name === 'undo') return diagramPanel.undo(), true;
    if (command.name === 'redo') return diagramPanel.redo(), true;
    if (command.name !== 'diagram') diagramPanel.close();
  }
  const chain = () => editor.chain().focus();
  switch (command.name) {
    case 'undo': chain().undo().run(); break;
    case 'redo': chain().redo().run(); break;
    case 'inline':
      if (command.mark === 'math') toggleMath();
      else chain()[`toggle${MARKS[command.mark]}`]().run();
      break;
    case 'clearFormatting': clearFormatting(); break;
    case 'changeCase': changeCase(command.to); break;
    case 'kind':
      if (command.kind === 'quote') {
        if (editor.isActive('blockquote')) chain().lift('blockquote').run();
        else chain().setParagraph().wrapIn('blockquote').run();
      } else if (command.kind === 'heading') {
        liftQuote(chain()).setHeading({ level: command.level }).run();
      } else {
        liftQuote(chain()).setParagraph().run();
      }
      break;
    case 'list': {
      const type = LIST_TYPES[command.list];
      const toggle = { bulletList: 'toggleBulletList', orderedList: 'toggleOrderedList', taskList: 'toggleTaskList' }[type];
      chain()[toggle]().run();
      break;
    }
    case 'toggleDone':
      if (editor.isActive('taskItem')) {
        chain().updateAttributes('taskItem', { checked: !editor.getAttributes('taskItem').checked }).run();
      } else {
        chain().toggleTaskList().run();
      }
      break;
    case 'indent':
      if (!chain().sinkListItem('listItem').run()) chain().sinkListItem('taskItem').run();
      break;
    case 'outdent':
      if (!chain().liftListItem('listItem').run()) chain().liftListItem('taskItem').run();
      break;
    case 'link': insertLinked('link', { href: command.href }, command.text); break;
    case 'pageLink': insertLinked('pageLink', { page: command.page }, command.text); break;
    case 'insert':
      chain().insertContent(command.node).run();
      // A new diagram opens in the panel, to be made there.
      if (command.node?.type === 'codeBlock' && isMermaid(command.node.attrs?.language)) {
        const pos = selectedDiagram();
        if (pos !== null) diagramPanel.open(pos);
      }
      break;
    case 'diagram': diagramCommand(command); break;
    case 'setAttrs':
      editor.chain().focus().command(({ tr }) => {
        const node = tr.doc.nodeAt(command.pos);
        if (!node) return false;
        const { selection } = tr;
        const selected = selection instanceof NodeSelection && selection.from === command.pos;
        tr.setNodeMarkup(command.pos, undefined, { ...node.attrs, ...command.attrs });
        // It stays selected, and so the Image tab stays.
        if (selected) tr.setSelection(NodeSelection.create(tr.doc, command.pos));
        return true;
      }).run();
      break;
    case 'removeImage':
      if (!selectedImage()) return false;
      editor.chain().focus().deleteSelection().run();
      break;
    case 'headingLevel':
      // One edit, leaving the cursor and the scroll where they are. A heading that has moved
      // or changed since the app read it is left alone.
      editor.commands.command(({ tr }) => {
        for (const { pos, text } of command.headings) {
          const node = pos >= 0 && pos < tr.doc.content.size ? tr.doc.nodeAt(pos) : null;
          if (node?.type.name === 'heading' && node.textContent === text) {
            // Without a level, it becomes a paragraph.
            if (command.level) tr.setNodeMarkup(pos, undefined, { ...node.attrs, level: command.level });
            else tr.setNodeMarkup(pos, editor.schema.nodes.paragraph, {});
          }
        }
        return tr.docChanged;
      });
      editor.view.focus();
      sendIdle();
      break;
    case 'moveSection': moveSection(command.heading, command.before); break;
    case 'focus': editor.commands.focus(); break;
    case 'table': tableCommand(command); break;
    case 'linkAction': linkCommand(command); break;
    default: log(`unknown command ${command.name}`); return false;
  }
  return true;
}

// ---------------------------------------------------------------- Change Case

const LETTER = /[\p{L}\p{M}\p{N}_]/u;
/** A word: letters and digits, and apostrophes between them. */
const WHOLE_WORD = /[\p{L}\p{N}_](?:['’]?[\p{L}\p{M}\p{N}_])*/gu;
/** "I" is a word of its own only in English: Sentence case leaves it a capital there. */
const ENGLISH = /^en\b/i.test(navigator.language || 'en');

/** `text` from `start` to `end` in another case, as Word's Change Case has them: `sentence`,
 * `lower`, `upper`, `title` (Capitalize Each Word) or `toggle`. A list with what each character
 * becomes, at its offset from `start`, as a few change length (ß is SS in capitals). */
function inCase(text, how, start, end) {
  const upper = (char) => char.toLocaleUpperCase();
  // All of the text at once, for the letters that depend on those around them (a Greek word's
  // last sigma), unless that moves the others.
  const whole = text.toLocaleLowerCase();
  const lower = (char, at) => (whole.length === text.length
    ? whole.slice(at, at + char.length)
    : char.toLocaleLowerCase());
  const letterAt = (at) => at >= 0 && at < text.length && LETTER.test(String.fromCodePoint(text.codePointAt(at)));
  const out = new Array(end - start).fill('');
  // The selection's first letter starts a sentence, unless it is inside a word.
  let inWord = letterAt(start - 1);
  let starting = !inWord;
  let ended = false;
  for (let at = start; at < end;) {
    const char = String.fromCodePoint(text.codePointAt(at));
    const next = at + char.length;
    const letter = LETTER.test(char);
    let made = lower(char, at);
    if (how === 'upper') made = upper(char);
    else if (how === 'toggle') made = char === made ? upper(char) : made;
    else if (how === 'title') made = letter && !inWord ? upper(char) : made;
    else if (how === 'sentence' && letter) {
      const alone = ENGLISH && char === 'I' && !letterAt(at - 1) && !letterAt(next);
      if (starting || alone) made = upper(char);
    }
    // A sentence ends with a mark, then any closing quotes or brackets, then a space.
    if (letter) starting = ended = false;
    else if (/[.!?…]/.test(char)) ended = true;
    else if (/[\s￼]/.test(char)) {
      starting ||= ended;
      ended = false;
    } else if (!/["'”’»)\]]/.test(char)) ended = false;
    // An apostrophe between letters is part of the word: Don't, not Don'T.
    inWord = letter || (inWord && /['’]/.test(char) && letterAt(next));
    out[at - start] = made;
    at = next;
  }
  return out;
}

/** Home › Font › Change Case: the selected text in another case,
 * as one edit. Its formatting, links and selection stay. Equations, Markdown kept as written
 * and diagrams are not text on the page, and are left alone. */
function changeCase(how) {
  return editor.chain().focus().command(({ tr }) => {
    const { doc, selection } = tr;
    const changes = [];
    const change = (block, base, start, end) => {
      if (start >= end) return;
      // One character for each inline node, so offsets are the document's (as in searching).
      const made = inCase(block.textBetween(0, block.content.size, undefined, '￼'), how, start, end);
      block.forEach((child, offset) => {
        const from = Math.max(offset, start);
        const to = Math.min(offset + child.nodeSize, end);
        if (!child.isText || from >= to) return;
        const text = made.slice(from - start, to - start).join('');
        if (text === child.text.slice(from - offset, to - offset)) return;
        changes.push({ from: base + from, to: base + to, text, marks: child.marks });
      });
    };
    for (const { $from, $to } of selection.ranges) {
      doc.nodesBetween($from.pos, $to.pos, (node, pos) => {
        if (isDiagram(node)) return false;
        if (!node.isTextblock) return true;
        const base = pos + 1;
        change(node, base, Math.max($from.pos - base, 0), Math.min($to.pos - base, node.content.size));
        return false;
      });
    }
    if (!changes.length) return true;
    changes.sort((a, b) => a.from - b.from);
    const size = doc.content.size;
    replaceTogether(tr, changes);
    // The same selection, cells of a table included, unless the text changed length (then
    // `replaceTogether` has moved it).
    if (tr.doc.content.size === size) {
      tr.setSelection(selection.constructor.fromJSON(tr.doc, selection.toJSON()));
    }
    // Case is not typing: a web address in the text does not become a link.
    tr.setMeta('preventAutolink', true);
    // An undo step of its own, even right after a paste (see closeHistory in prosemirror-history).
    tr.setMeta('closeHistory$', true);
    return true;
  }).run();
}

// ---------------------------------------------------------------- Clear Formatting

/** The longest a line of a printed page gets, in characters: more than that is a paragraph. */
const LONGEST_LINE = 160;
/** The shortest that the lines of wrapped text are, at their widest. */
const SHORTEST_WRAP = 25;

/** Which of `lines` run on into the next one: text copied from a PDF has a return where each line
 * of the page ended, not only at the end of a paragraph. A line runs on if its sentence plainly
 * does (it has no end, and the next begins in lowercase). Where some do, so do the lines that
 * are full: the next one's first word would not have fitted. Separate paragraphs, short lines
 * (titles, addresses) and list items stay apart. */
function runningOn(lines) {
  const texts = lines.map((line) => line.trim());
  const width = Math.max(0, ...texts.map((text) => text.length).filter((length) => length <= LONGEST_LINE));
  const pairs = texts.slice(0, -1).map((text, index) => {
    const next = texts[index + 1];
    const item = /^(?:[•◦▪■●‣·*–—-]|\(?(?:\d{1,3}|\p{L})[.)])\s/u.test(next);
    if (!text || !next || item || text.length > LONGEST_LINE || width < SHORTEST_WRAP) return {};
    const ended = /[.!?:;…]["'”’»)\]]*$/.test(text);
    const room = text.length + 1 + next.split(/\s/, 1)[0].length;
    return {
      plainly: !ended && /^["'“‘«(\[]*\p{Ll}/u.test(next),
      full: room >= width * (ended ? 0.9 : 0.8),
    };
  });
  const wrapped = pairs.some(({ plainly }) => plainly);
  return pairs.map(({ plainly, full }) => !!(plainly || (wrapped && full)));
}

/** The paragraphs `nodes` (next to each other, the first at `pos`) with their lines that run on
 * joined, or null if none do. Only returns between `from` and `to` are taken out. */
function joinLines(nodes, pos, from, to) {
  const lines = [];
  for (const node of nodes) {
    const text = node.textBetween(0, node.content.size, undefined, (leaf) => (leaf.type.name === 'hardBreak' ? '\n' : '￼'));
    let start = 0;
    for (const line of text.split('\n')) {
      const end = start + line.length;
      lines.push({ node, start, end, text: line, base: pos + 1, last: end === text.length });
      start = end + 1;
    }
    pos += node.nodeSize;
  }
  const joined = runningOn(lines.map(({ text }) => text)).map((on, index) => {
    const [line, next] = [lines[index], lines[index + 1]];
    return on && from < line.base + line.end && to > next.base + next.start;
  });
  if (!joined.includes(true)) return null;
  const made = [];
  let content = [];
  lines.forEach((line, index) => {
    const { node, text } = line;
    // Spaces where lines meet become one; none after a hyphen, and a soft hyphen goes.
    const start = joined[index - 1] ? line.start + text.length - text.trimStart().length : line.start;
    let end = joined[index] ? line.start + text.trimEnd().length : line.end;
    const soft = joined[index] && text.trimEnd().endsWith('\u00ad');
    if (soft) end -= 1;
    node.content.cut(start, end).forEach((child) => content.push(child));
    if (joined[index]) {
      const next = lines[index + 1];
      if (!soft && !/[\p{L}\p{N}][-‐]$/u.test(text.trimEnd())) {
        // In a link only if both sides are in it.
        const after = next.node.nodeAt(next.start)?.marks || [];
        const marks = (content[content.length - 1]?.marks || []).filter((mark) => mark.isInSet(after));
        content.push(node.type.schema.text(' ', marks));
      }
    } else if (line.last) {
      made.push(node.type.create(node.attrs, content));
      content = [];
    } else {
      node.content.cut(line.end, line.end + 1).forEach((child) => content.push(child));
    }
  });
  return made;
}

/** Home › Font › Clear Formatting: the selected text as plain paragraph text, as one edit. Bold,
 * italic, strikethrough, highlight and inline code go; headings and quotes selected whole become
 * paragraphs; and lines split by returns, as text pasted from a PDF is, are joined. Links,
 * lists, tables, equations and code blocks stay. */
function clearFormatting() {
  if (editor.state.selection.empty) return false;
  return editor.chain().focus().command(({ tr, state }) => {
    const { doc, selection } = tr;
    const { nodes, marks } = state.schema;
    const runs = [];
    const quotes = [];
    for (const { $from, $to } of selection.ranges) {
      const [from, to] = [$from.pos, $to.pos];
      let run = null;
      doc.nodesBetween(from, to, (node, pos, parent) => {
        if (node.type === nodes.blockquote && from <= pos + 2 && to >= pos + node.nodeSize - 2) quotes.push(pos);
        if (!node.isTextblock) return true;
        if (node.type === nodes.heading && from <= pos + 1 && to >= pos + 1 + node.content.size) {
          tr.setNodeMarkup(pos, nodes.paragraph, {});
        }
        // Paragraphs next to each other; a heading is never part of the text around it.
        if (node.type === nodes.paragraph) {
          if (run?.parent === parent && run.end === pos) run.end += node.nodeSize;
          else runs.push(run = { parent, pos, end: pos + node.nodeSize, from, to });
        }
        return false;
      });
      for (const name of Object.keys(MARKS)) tr.removeMark(from, to, marks[name]);
    }
    // The last first, so that the positions of those before it stay as they are.
    const size = tr.doc.content.size;
    for (const { pos, end, from, to } of runs.sort((a, b) => b.pos - a.pos)) {
      const paragraphs = [];
      tr.doc.nodesBetween(pos, end, (node, at) => {
        if (at < pos) return true;
        paragraphs.push(node);
        return false;
      });
      const made = joinLines(paragraphs, pos, from, to);
      if (made) tr.replaceWith(pos, end, made);
    }
    // The same text selected: what is before and after it has not changed.
    if (selection instanceof TextSelection && tr.doc.content.size !== size) {
      const end = tr.doc.content.size - (size - selection.to);
      tr.setSelection(TextSelection.create(tr.doc, selection.from, end));
    }
    for (const quote of quotes.reverse()) {
      const pos = tr.mapping.map(quote);
      const node = tr.doc.nodeAt(pos);
      const range = tr.doc.resolve(pos + 1).blockRange(tr.doc.resolve(pos + node.nodeSize - 1));
      if (range) tr.lift(range, range.depth - 1);
    }
    tr.setMeta('preventAutolink', true);
    // An undo step of its own, even right after a paste (see closeHistory in prosemirror-history).
    tr.setMeta('closeHistory$', true);
    return true;
  }).run();
}

// The table's own commands, on a bar above it while the cursor is in it.
function placeTableTools() {
  if (!editor || mode !== 'visual') { tableTools.hidden = true; return; }
  const { $from } = editor.state.selection;
  let tablePos = null;
  for (let depth = $from.depth; depth > 0; depth--) {
    if ($from.node(depth).type.name === 'table') { tablePos = $from.before(depth); break; }
  }
  if (tablePos === null) { tableTools.hidden = true; return; }
  let dom = editor.view.nodeDOM(tablePos);
  if (dom && dom.nodeType !== 1) dom = dom.parentElement;
  if (!dom) { tableTools.hidden = true; return; }
  const pageBox = page.getBoundingClientRect();
  const box = dom.getBoundingClientRect();
  tableTools.hidden = false;
  tableTools.style.left = `${box.left - pageBox.left}px`;
  tableTools.style.top = `${box.top - pageBox.top - tableTools.offsetHeight - 4}px`;
}
tableTools.addEventListener('mousedown', (event) => event.preventDefault());
tableTools.addEventListener('click', (event) => {
  const name = event.target.closest('button')?.dataset.table;
  if (name && editor) editor.chain().focus()[name]().run();
});

// ---------------------------------------------------------------- selecting with the pointer

// ProseMirror scrolls the selection into view on every press and pointer move. With the room
// the app keeps below the cursor, that scrolls the page under the pointer anywhere in the
// lower part of the window, and the selection runs away with it. So while the button is down
// the page stays still, and scrolls only when the pointer is dragged to the window's edge.

/** The button is down: where it was pressed and is now, and whether it has been dragged. */
let press = null;
/** The last press, for telling a double-click from two clicks. */
let lastPress = null;
/** Pointer movement (in pixels) that is still a click: a finger on a trackpad wobbles. */
const CLICK_SLOP = 4;
/** How near the window's edge a drag scrolls the page. */
const SCROLL_EDGE = 16;

const beyondSlop = (a, b) => Math.abs(a.x - b.x) >= CLICK_SLOP || Math.abs(a.y - b.y) >= CLICK_SLOP;

function endPress() {
  if (!press) return;
  cancelAnimationFrame(press.frame);
  press = null;
  reportState();
}

/** Moves the selection's end to the text nearest (x, y): past the text's edge too, where
 * ProseMirror would leave it as it was. */
function selectTo(x, y) {
  const box = editor.view.dom.getBoundingClientRect();
  const within = (value, low, high) => Math.max(low, Math.min(value, high));
  document.dispatchEvent(new MouseEvent('mousemove', {
    bubbles: true,
    cancelable: true,
    buttons: 1,
    clientX: within(x, box.left + 1, box.right - 1),
    clientY: within(y, Math.max(box.top, 0) + 1, Math.min(box.bottom, innerHeight) - 1),
  }));
}

/** How far to scroll in each frame: faster the further past the edge. An edge the drag began
 * in does not scroll until the pointer leaves the window, so its lines can be selected. */
function edgeScroll() {
  const top = press.startY < SCROLL_EDGE ? 0 : SCROLL_EDGE;
  const bottom = innerHeight - (press.startY > innerHeight - SCROLL_EDGE ? 0 : SCROLL_EDGE);
  const past = press.y < top ? press.y - top : press.y > bottom ? press.y - bottom : 0;
  return past && Math.sign(past) * Math.min(Math.abs(past) / 2 + 2, 30);
}

function scrollWhileDragging() {
  if (press.frame) return;
  const step = () => {
    if (!press) return;
    press.frame = 0;
    const distance = edgeScroll();
    const before = scroller().scrollTop;
    if (distance) scroller().scrollBy(0, distance);
    if (scroller().scrollTop === before) return;
    selectTo(press.x, press.y);
    press.frame = requestAnimationFrame(step);
  };
  press.frame = requestAnimationFrame(step);
}

window.addEventListener('mousedown', (event) => {
  if (event.button !== 0) return;
  const at = { x: event.clientX, y: event.clientY };
  // ProseMirror takes presses up to 10 pixels apart as a double-click (selecting the word) or
  // triple-click (the paragraph), even after a drag. Closer, as Windows does.
  const clicks = editor?.view.input?.lastClick;
  if (clicks && lastPress
    && (lastPress.dragged || beyondSlop(at, { x: lastPress.startX, y: lastPress.startY }))) {
    clicks.time = 0;
  }
  press = {
    ...at,
    startX: at.x,
    startY: at.y,
    dragged: false,
    frame: 0,
    // Text boxes (on cards, and the Markdown view) select for themselves.
    inText: mode === 'visual' && visual.contains(event.target)
      && !event.target.closest('textarea, input, button'),
  };
  lastPress = press;
}, true);

window.addEventListener('mousemove', (event) => {
  // Not the moves made by `selectTo`.
  if (!press || !event.isTrusted) return;
  if (!(event.buttons & 1)) {
    endPress();
    return;
  }
  press.x = event.clientX;
  press.y = event.clientY;
  if (!press.inText) return;
  if (!press.dragged && !beyondSlop(press, { x: press.startX, y: press.startY })) {
    event.stopPropagation();
    return;
  }
  press.dragged = true;
  const box = editor.view.dom.getBoundingClientRect();
  if (press.x <= box.left || press.x >= box.right
    || press.y <= Math.max(box.top, 0) || press.y >= Math.min(box.bottom, innerHeight)) {
    event.stopPropagation();
    selectTo(press.x, press.y);
  }
  scrollWhileDragging();
}, true);

window.addEventListener('mouseup', (event) => {
  if (event.button !== 0 || !press) return;
  cancelAnimationFrame(press.frame);
  // After ProseMirror has handled it.
  const ended = press;
  setTimeout(() => {
    if (press === ended) endPress();
  }, 0);
}, true);
// Dragging the selected text, or losing the pointer, ends it without a release.
window.addEventListener('dragstart', endPress, true);
window.addEventListener('blur', endPress);

// ---------------------------------------------------------------- find and replace

let search = { query: '', matchCase: false, wholeWords: false };
let matches = [];
let currentMatch = null;
const WORD = /[\p{L}\p{N}_]/u;
const escape = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** What to look for, from what was typed in the search box. Plain text is found anywhere;
 * "text" in quotes as typed, in the same case and not inside a longer word; and text* is found
 * at the start of words, and takes in the rest of the word. A * anywhere else is only a *. */
function searchPattern({ query, matchCase, wholeWords }) {
  if (!query) return null;
  const flags = matchCase ? 'gu' : 'giu';
  const exact = /^"(.+)"$/s.exec(query);
  if (exact) return { regex: new RegExp(escape(exact[1]), 'gu'), start: true, end: true };
  const prefix = /^([^*]*[\p{L}\p{N}_])\*$/su.exec(query);
  if (prefix) {
    // The rest of the word: letters and digits, and apostrophes between them.
    return { regex: new RegExp(`${escape(prefix[1])}(?:['’]?[\\p{L}\\p{M}\\p{N}_])*`, flags), start: true };
  }
  return { regex: new RegExp(escape(query), flags), whole: wholeWords };
}

let pattern = null;
/** The matches in each block's text. Blocks do not change (an edit makes new ones), so only
 * those edited since are searched again. */
let blockMatches = new WeakMap();

function setSearch(message) {
  search = { query: message.query || '', matchCase: !!message.matchCase, wholeWords: !!message.wholeWords };
  pattern = searchPattern(search);
  blockMatches = new WeakMap();
}

/** Every match in `text`, as [start, end] offsets. */
function findIn(text) {
  const found = [];
  const word = (at) => WORD.test(text[at] || '');
  for (const match of text.matchAll(pattern.regex)) {
    const start = match.index;
    const end = start + match[0].length;
    if (end === start) continue;
    if (pattern.whole && (word(start - 1) || word(end))) continue;
    if (pattern.start && word(start - 1) && word(start)) continue;
    if (pattern.end && word(end - 1) && word(end)) continue;
    found.push([start, end]);
  }
  return found;
}

/** Every match in `text`, with the text around it for the pane. */
const matchesIn = (text) => findIn(text).map(([start, end]) => ({
  start,
  end,
  before: text.slice(Math.max(0, start - 30), start).replace(/￼/g, ' ').trimStart(),
  text: text.slice(start, end),
  after: text.slice(end, end + 40).replace(/￼/g, ' ').trimEnd(),
}));

/** Every match in the page as it is now. */
function collectMatches() {
  const all = [];
  if (!pattern) return all;
  const add = (pos, found) => {
    for (const { start, end, before, text, after } of found) {
      all.push({ from: pos + start, to: pos + end, before, text, after });
    }
  };
  if (mode === 'source') {
    add(0, matchesIn(source.value));
  } else if (editor) {
    // Within a textblock, each character and each inline node is one position, so the
    // text with a placeholder for inline nodes lines up with the document.
    editor.state.doc.descendants((node, pos) => {
      if (!node.isTextblock) return true;
      let found = blockMatches.get(node);
      if (!found) {
        found = matchesIn(node.textBetween(0, node.content.size, undefined, '￼'));
        blockMatches.set(node, found);
      }
      add(pos + 1, found);
      return false;
    });
  }
  return all;
}

/** What was last searched, and for what. */
let searched = { content: null, search: null };
const searchable = () => (mode === 'source' ? source.value : editor?.state.doc);

let findTimer = 0;
/** Searches once typing in the search box pauses: each letter typed would otherwise search
 * for, and highlight, what is about to change. */
function scheduleFind() {
  clearTimeout(findTimer);
  findTimer = setTimeout(findMatches, 120);
}

function findMatches() {
  clearTimeout(findTimer);
  const had = matches.length > 0;
  matches = collectMatches();
  searched = { content: searchable(), search };
  if (currentMatch) {
    const { from, to } = currentMatch;
    currentMatch = matches.find((m) => m.from === from && m.to === to) || null;
  }
  if (had || matches.length) highlightMatches();
  post({ type: 'matches', query: search.query, matches });
}

/** Searches again if the page has changed since it was last searched. */
function refreshMatches() {
  if (searched.search !== search || (search.query && searched.content !== searchable())) findMatches();
}

function highlightMatches() {
  if (!editor || mode !== 'visual') return;
  const meta = { all: matches, current: currentMatch };
  editor.view.dispatch(editor.state.tr.setMeta(findKey, meta).setMeta('addToHistory', false));
}

/** Makes `match` the current one: only it and the one before it are drawn again. */
function setCurrentMatch(match) {
  if (match === currentMatch) return;
  const meta = { from: currentMatch, to: match };
  currentMatch = match;
  editor.view.dispatch(editor.state.tr.setMeta(findKey, meta).setMeta('addToHistory', false));
}

/** `node` (whose content starts at `base`) with the changes that fall in it made, taking them
 * off `changes`, which is in order with the first one last. A node without any is returned as
 * it is, so the view leaves it alone. */
function changedNode(node, base, changes) {
  const end = base + node.content.size;
  const next = () => {
    const change = changes[changes.length - 1];
    return change && change.from < end ? change : null;
  };
  if (!next()) return node;
  const content = [];
  if (node.isTextblock) {
    let at = 0;
    let changed = false;
    for (let change = next(); change; change = next()) {
      changes.pop();
      const start = change.from - base;
      const stop = change.to - base;
      if (start < at || stop > node.content.size) continue;
      if (change.expected !== undefined
        && node.textBetween(start, stop, '\n', '￼') !== change.expected) continue;
      node.content.cut(at, start).forEach((child) => content.push(child));
      if (change.text) {
        // As typing over it would, unless the change says: in the formatting of what it replaces.
        const marks = change.marks || node.resolve(start).marksAcross(node.resolve(stop)) || [];
        content.push(node.type.schema.text(change.text, marks));
      }
      at = stop;
      changed = true;
    }
    if (!changed) return node;
    node.content.cut(at).forEach((child) => content.push(child));
  } else {
    let same = true;
    node.forEach((child, offset) => {
      const made = child.isLeaf ? child : changedNode(child, base + offset + 1, changes);
      if (made !== child) same = false;
      content.push(made);
    });
    if (same) return node;
  }
  return node.type.create(node.attrs, content, node.marks);
}

/** Makes every change (in order, each within a textblock) in one step. With a step for each,
 * thousands of changes took seconds, and as long again to undo. */
function replaceTogether(tr, changes) {
  const before = tr.doc;
  const after = changedNode(before, 0, [...changes].reverse());
  if (after === before) return;
  let first = 0;
  let start = 0;
  while (before.child(first) === after.child(first)) start += before.child(first++).nodeSize;
  let last = before.childCount;
  let end = before.content.size;
  while (before.child(last - 1) === after.child(last - 1)) end -= before.child(--last).nodeSize;
  const { selection } = tr;
  const nodes = [];
  for (let index = first; index < last; index++) nodes.push(after.child(index));
  tr.replaceWith(start, end, nodes);
  // The cursor stays in its text, though all the text around it was replaced.
  const moved = (pos) => {
    let by = 0;
    for (const { from, to, text } of changes) {
      if (from >= pos) break;
      by += text.length - (Math.min(to, pos) - from);
    }
    return Math.max(0, Math.min(pos + by, tr.doc.content.size));
  };
  if (selection instanceof TextSelection) {
    const [anchor, head] = [selection.anchor, selection.head].map((pos) => tr.doc.resolve(moved(pos)));
    tr.setSelection(TextSelection.between(anchor, head));
  } else if (selection instanceof NodeSelection && tr.doc.nodeAt(moved(selection.from))) {
    tr.setSelection(NodeSelection.create(tr.doc, moved(selection.from)));
  }
}

/** The most lines of the Markdown view a replacement changes as an edit that can be undone. */
const UNDOABLE_LINES = 200;

/** Makes `changes` ({from, to, text, expected?}) as one edit to undo. */
function replaceRanges(changes) {
  const sorted = [...changes].sort((a, b) => a.from - b.from);
  if (mode === 'source') {
    const before = source.value;
    let text = '';
    let at = 0;
    for (const change of sorted) {
      if (change.from < at || change.to > before.length) continue;
      if (change.expected !== undefined && before.slice(change.from, change.to) !== change.expected) continue;
      text += before.slice(at, change.from) + change.text;
      at = change.to;
    }
    text += before.slice(at);
    if (text !== before) {
      // As an edit, a long stretch of lines takes the text box seconds (the time grows with the
      // square of its length); as new text it is instant, but cannot be undone.
      const span = before.slice(sorted[0].from, sorted[sorted.length - 1].to);
      if (span.split('\n').length <= UNDOABLE_LINES) {
        setSource(text);
      } else {
        const top = scroller().scrollTop;
        source.value = text;
        copySource();
        fit(source);
        source.setSelectionRange(0, 0);
        scroller().scrollTo(0, top);
        markDirty();
        sendIdle();
      }
    }
  } else if (editor && sorted.length) {
    editor.commands.command(({ tr }) => {
      if (sorted.length === 1) {
        const [{ from, to, text, expected }] = sorted;
        if (expected !== undefined
          && (to > tr.doc.content.size || tr.doc.textBetween(from, to, '\n', '￼') !== expected)) return false;
        if (text) tr.insertText(text, from, to);
        else tr.delete(from, to);
      } else {
        replaceTogether(tr, sorted);
        // The highlights are made again below, rather than each moved through the change.
        tr.setMeta(findKey, { all: [], current: null });
        tr.setMeta('preventAutolink', true);
      }
      return true;
    });
  }
  // The app waits for these, changed or not.
  findMatches();
  if (mode === 'visual') sendIdle();
}

// ---------------------------------------------------------------- selecting and scrolling

/** Selects from–to and scrolls it `ratio` of the way down the window (0: the top, with a
 * little room above, as Word jumps to a heading). */
function select(from, to, ratio) {
  let top;
  if (mode === 'source') {
    source.focus({ preventScroll: true });
    source.setSelectionRange(from, to);
    top = source.getBoundingClientRect().top + offsetInSource(from);
  } else {
    if (!editor) return;
    const size = editor.state.doc.content.size;
    from = Math.max(0, Math.min(from, size));
    to = Math.max(from, Math.min(to, size));
    // A whole picture or table is selected as one, as a click on it would.
    const node = editor.state.doc.nodeAt(from);
    if (node && !node.isText && !node.isTextblock && from + node.nodeSize === to) {
      editor.chain().setNodeSelection(from).run();
    } else {
      editor.chain().setTextSelection({ from, to }).run();
    }
    editor.view.focus();
    setCurrentMatch(matches.find((m) => m.from === from && m.to === to) || null);
    top = editor.view.coordsAtPos(from).top;
  }
  if (ratio === 0 && !reachRoom) {
    reachRoom = true;
    layoutPage();
  }
  const margin = ratio === 0 ? 16 : 0;
  scroller().scrollTo({ top: Math.max(0, scroller().scrollTop + top - ratio * innerHeight - margin) });
}

// ---------------------------------------------------------------- the Markdown view

/** How far below the top of the Markdown text box the text at `offset` starts. Lines wrap,
 * so this lays the text out in a hidden copy of the box, with the same width and type, and
 * measures where a marker at the offset lands. */
function offsetInSource(offset) {
  const style = getComputedStyle(source);
  const mirror = document.createElement('div');
  for (const name of ['boxSizing', 'width', 'paddingTop', 'paddingRight', 'paddingBottom',
    'paddingLeft', 'borderTopWidth', 'borderRightWidth', 'borderBottomWidth', 'borderLeftWidth',
    'fontFamily', 'fontSize', 'fontWeight', 'lineHeight', 'letterSpacing', 'tabSize',
    'whiteSpace', 'overflowWrap', 'wordBreak']) {
    mirror.style[name] = style[name];
  }
  Object.assign(mirror.style, { position: 'absolute', visibility: 'hidden', top: '0', left: '-9999px', borderStyle: 'solid' });
  mirror.textContent = source.value.slice(0, offset);
  const marker = document.createElement('span');
  marker.textContent = '​';
  mirror.append(marker);
  document.body.append(mirror);
  const top = marker.offsetTop;
  mirror.remove();
  return top;
}

function showSource(markdown) {
  diagramPanel.close({ restore: false });
  mode = 'source';
  visual.hidden = true;
  tableTools.hidden = true;
  source.hidden = false;
  source.value = markdown;
  shownSource = markdown;
  // Without changes, this text is the file as saved; with them, only a save says what is.
  savedSource = dirty ? null : markdown;
  sourceWordsTo([]);
  spellingCopy.hidden = false;
  fit(source);
  source.focus({ preventScroll: true });
  source.setSelectionRange(0, 0);
  scroller().scrollTo(0, 0);
  reportState();
  sendIdle();
}

/** Changes the visual page to `doc`, which the app made from what it was sent for `id`, as one
 * edit that can be undone. Only the part that differs is replaced. A page edited since is left as
 * it is. */
function updateDocument(id, doc) {
  if (!editor || mode !== 'visual' || sent.get(id)?.doc !== editor.state.doc) {
    log('an update came too late: the page has changed');
    return;
  }
  const before = editor.state.doc;
  const after = editor.schema.nodeFromJSON(doc);
  const start = before.content.findDiffStart(after.content);
  if (start === null) return;
  let { a, b } = before.content.findDiffEnd(after.content);
  // The same content on both sides of a change can be counted from either end.
  const overlap = start - Math.min(a, b);
  if (overlap > 0) { a += overlap; b += overlap; }
  const tr = editor.state.tr.replace(start, a, after.slice(start, b));
  // Where the pictures were only rewritten, nothing has moved: the cursor stays.
  if (tr.doc.content.size === before.content.size) {
    tr.setSelection(editor.state.selection.getBookmark().resolve(tr.doc));
  }
  editor.view.dispatch(tr);
}

/** Changes the Markdown text to `markdown`, as one edit that can be undone, keeping the cursor
 * and the scroll where they are. Only the part that differs is replaced. */
function setSource(markdown) {
  if (mode !== 'source') return;
  const before = source.value;
  const shorter = Math.min(before.length, markdown.length);
  let from = 0;
  while (from < shorter && before[from] === markdown[from]) from += 1;
  let tail = 0;
  while (tail < shorter - from
    && before[before.length - 1 - tail] === markdown[markdown.length - 1 - tail]) tail += 1;
  const to = before.length - tail;
  const text = markdown.slice(from, markdown.length - tail);
  const top = scroller().scrollTop;
  const moved = (at) => {
    if (at <= from) return at;
    return at >= to ? at + markdown.length - before.length : Math.min(at, from + text.length);
  };
  const start = moved(source.selectionStart);
  const end = moved(source.selectionEnd);
  source.focus({ preventScroll: true });
  source.setSelectionRange(from, to);
  if (text) document.execCommand('insertText', false, text);
  else document.execCommand('delete');
  if (source.value !== markdown) {
    source.value = markdown;
    copySource();
    fit(source);
    markDirty();
  }
  source.setSelectionRange(start, end);
  scroller().scrollTo(0, top);
  sendIdle();
}

function showVisual() {
  mode = 'visual';
  source.hidden = true;
  spellingCopy.hidden = true;
  visual.hidden = false;
  editor?.commands.focus();
  // The visual page as it was: changed or not as it was then.
  markDirty();
  reportState();
  sendIdle();
}

source.addEventListener('input', (event) => {
  fit(source);
  copySource();
  typedAt = event.inputType === 'insertText' && source.selectionStart === source.selectionEnd && event.isTrusted
    ? source.selectionEnd : null;
  drawSourceSpelling();
  markDirty();
  scheduleIdle();
});
source.addEventListener('select', reportState);
source.addEventListener('keyup', reportState);
source.addEventListener('mouseup', reportState);
source.addEventListener('keydown', (event) => {
  // Tab indents in the Markdown, as in a code editor.
  if (event.key === 'Tab' && !event.ctrlKey && !event.altKey) {
    event.preventDefault();
    document.execCommand('insertText', false, '    ');
  }
});

// ---------------------------------------------------------------- spelling

/** The prose in the page, block by block, as runs of text at their positions. Code is left
 * out: it is not prose. */
function textBlocks() {
  const blocks = [];
  editor.state.doc.descendants((node, pos) => {
    if (node.type.name === 'codeBlock') return false;
    if (!node.isTextblock) return true;
    const runs = [];
    node.forEach((child, offset) => {
      if (child.isText && !child.marks.some((mark) => mark.type.name === 'code')) {
        runs.push({ pos: pos + 1 + offset, text: child.text });
      }
    });
    if (runs.length) blocks.push(runs);
    return false;
  });
  return blocks;
}

// ---------------------------------------------------------------- accessibility

/** What Review › Check Accessibility looks at (see `page_parts` in src/accessibility.rs):
 * headings, pictures, links and tables, at their positions, and Markdown kept as written, for
 * the pictures and links in it. A heading's range is its text; the others' their node. */
function accessibilityParts() {
  const parts = [];
  editor.state.doc.descendants((node, pos) => {
    const whole = { from: pos, to: pos + node.nodeSize };
    switch (node.type.name) {
      case 'heading':
        parts.push({ kind: 'heading', level: node.attrs.level, text: node.textContent, from: pos + 1, to: pos + node.nodeSize - 1 });
        break;
      case 'media':
        parts.push({ kind: 'picture', attributes: node.attrs.attributes || [], ...whole });
        return false;
      case 'table': {
        const header = [];
        node.firstChild?.forEach((cell) => header.push(cell.textContent));
        parts.push({ kind: 'table', header, ...whole });
        return true;
      }
      case 'rawBlock':
      case 'rawInline':
        parts.push({ kind: 'raw', markdown: node.attrs.markdown || '', ...whole });
        return false;
      default:
        break;
    }
    if (!node.isTextblock) return true;
    // Next to each other, text with the same link is one link.
    let link = null;
    node.forEach((child, offset) => {
      const at = pos + 1 + offset;
      const mark = child.isText && child.marks.find((m) => m.type.name === 'link' || m.type.name === 'pageLink');
      const href = mark ? (mark.type.name === 'link' ? mark.attrs.href : mark.attrs.page) || '' : null;
      if (link && href !== null && href === link.href && link.to === at) {
        link.text += child.text;
        link.to = at + child.nodeSize;
        return;
      }
      if (link) parts.push(link);
      link = href === null ? null : { kind: 'link', text: child.text, href, from: at, to: at + child.nodeSize };
    });
    if (link) parts.push(link);
    return true;
  });
  return parts;
}

/** What was last sent to be checked, and by which request. */
let checked = { id: null, content: null };

/** Underlines `words` ([from, to, word]), found by the check `id`. */
function setSpelling(id, words) {
  // Changed since: it will be checked again, and until then the underlines move with the text.
  if (id !== checked.id || checked.content !== searchable()) return;
  if (mode === 'source') {
    sourceWordsTo(words);
  } else if (editor && !editor.view.composing) {
    const { doc } = editor.state;
    const meta = words
      .map(([from, to]) => ({ from, to }))
      .filter(({ from, to }) => from < to && to <= doc.content.size);
    // The first check of a page without misspellings has nothing to change.
    if (!meta.length && !spellingKey.getState(editor.state).all.find().length) return;
    editor.view.dispatch(editor.state.tr.setMeta(spellingKey, meta).setMeta('addToHistory', false));
  }
}

// In the Markdown view, a copy of the text over the text box has the underlines (see editor.css):
// one text node, with ranges in it that move as the text is changed.
const spellingCopy = document.getElementById('source-spelling');
const copied = document.createTextNode('');
spellingCopy.append(copied);
const underlined = new window.Highlight();
CSS.highlights.set('misspelled', underlined);
let sourceRanges = [];
/** Where the user is typing, until they move on. */
let typedAt = null;

/** Makes the same change to the copy as was made to the text. */
function copySource() {
  const before = copied.data;
  const after = source.value;
  if (before === after) return;
  // What was typed ends at the cursor, so "lll" grows where the user typed, not at its end.
  const tailMost = after.length - (document.activeElement === source ? source.selectionEnd : 0);
  let tail = 0;
  const shorter = Math.min(before.length, after.length);
  while (tail < Math.min(shorter, tailMost) && before[before.length - 1 - tail] === after[after.length - 1 - tail]) tail += 1;
  let from = 0;
  while (from < shorter - tail && before[from] === after[from]) from += 1;
  copied.replaceData(from, before.length - tail - from, after.slice(from, after.length - tail));
}

function sourceWordsTo(words) {
  copySource();
  sourceRanges = words.filter(([from, to]) => from < to && to <= copied.length).map(([from, to]) => {
    const range = new Range();
    range.setStart(copied, from);
    range.setEnd(copied, to);
    return range;
  });
  drawSourceSpelling();
}

function drawSourceSpelling() {
  underlined.clear();
  for (const range of sourceRanges) {
    if (!range.collapsed && range.endOffset !== typedAt) underlined.add(range);
  }
}

document.addEventListener('selectionchange', () => {
  if (mode !== 'source' || typedAt === null) return;
  if (source.selectionStart === typedAt && source.selectionEnd === typedAt) return;
  typedAt = null;
  drawSourceSpelling();
});

// The browser's menu can add a word to the Windows dictionary: once it has closed, the page is
// checked again.
let menuOpened = false;
let menuTarget = null;
/** The underlined word the menu was asked for on: {from, to, word}. */
let menuWord = null;
window.addEventListener('contextmenu', (event) => {
  menuOpened = true;
  menuTarget = event.target;
  menuWord = misspelledAt(event);
}, true);

/** The misspelling (found by the app) under the pointer, or for the keyboard's menu key at the
 * cursor. */
function misspelledAt({ target, clientX, clientY, button }) {
  const byMouse = button === 2;
  if (mode === 'source') {
    if (target !== source) return null;
    const point = byMouse ? document.caretPositionFromPoint?.(clientX, clientY) : null;
    const at = point?.offsetNode === source ? point.offset : source.selectionStart;
    const range = sourceRanges.find((word) => !word.collapsed && word.startOffset <= at && at <= word.endOffset);
    return range ? { from: range.startOffset, to: range.endOffset, word: range.toString() } : null;
  }
  if (!editor?.view.dom.contains(target) || target.closest('textarea, input')) return null;
  const at = byMouse ? editor.view.posAtCoords({ left: clientX, top: clientY })?.pos : editor.state.selection.from;
  if (at === undefined) return null;
  const [found] = spellingKey.getState(editor.state).all.find(at, at);
  if (!found || found.from === found.to) return null;
  return { from: found.from, to: found.to, word: editor.state.doc.textBetween(found.from, found.to, '\n', '￼') };
}
function menuClosed() {
  if (!menuOpened) return;
  menuOpened = false;
  post({ type: 'respell' });
}
window.addEventListener('mousemove', menuClosed, true);
window.addEventListener('keydown', menuClosed, true);

/** Whether the app can add the paragraph styles to the menu, and the style of the text there (none
 * if they differ). Not in code, a text box on a card, or a table, whose cells are plain in Markdown. */
function menuState() {
  const unavailable = { styles: false };
  if (mode !== 'visual' || !editor?.view.dom.contains(menuTarget)
    || menuTarget.closest('textarea, input')) return unavailable;
  const { doc, selection } = editor.state;
  const used = new Map();
  let barred = false;
  for (const { $from, $to } of selection.ranges) {
    for (let depth = $from.depth; depth > 0; depth--) {
      if ($from.node(depth).type.name === 'table') barred = true;
    }
    doc.nodesBetween($from.pos, $to.pos, (node, pos) => {
      if (node.type.name === 'table' || node.type.name === 'codeBlock') barred = true;
      if (!node.isTextblock) return true;
      let kind = 'normal';
      if (node.type.name === 'heading') kind = 'heading';
      else {
        const at = doc.resolve(pos);
        for (let depth = at.depth; depth > 0; depth--) {
          if (at.node(depth).type.name === 'blockquote') kind = 'quote';
        }
      }
      const level = node.attrs.level || 0;
      used.set(`${kind}${level}`, { kind, level });
      return false;
    });
  }
  if (barred || used.size === 0) return unavailable;
  return { styles: true, ...(used.size === 1 ? [...used.values()][0] : { kind: null }) };
}

// ---------------------------------------------------------------- keys the app handles

/** Keys for the app (files, search, zoom, the link dialog): WebView2 keeps keys to itself,
 * so the page passes them on. */
function appShortcut(event) {
  const key = event.key.toLowerCase();
  const ctrl = event.ctrlKey;
  const shift = event.shiftKey;
  if (event.altKey) return null;
  if (event.key === 'F3') return shift ? 'findPrevious' : 'findNext';
  if (event.key === 'F12') return ctrl && !shift ? 'open' : shift && !ctrl ? 'save' : !ctrl ? 'saveAs' : null;
  if (!ctrl) return null;
  if (key === 's') return shift ? 'saveAs' : 'save';
  if (shift) return null;
  return {
    o: 'open', n: 'new', f: 'find', h: 'replace', k: 'link',
    '=': 'zoomIn', '+': 'zoomIn', '-': 'zoomOut', '0': 'zoomReset',
  }[key] || (event.code === 'NumpadAdd' ? 'zoomIn' : event.code === 'NumpadSubtract' ? 'zoomOut' : null);
}

window.addEventListener('keydown', (event) => {
  const name = appShortcut(event);
  if (name) {
    event.preventDefault();
    event.stopPropagation();
    post({ type: 'shortcut', name });
  }
}, true);

// While headings are selected in the Navigation pane, the app asks to know when the page is
// used, which ends the selection. Undo, redo and save leave it.
let watchUse = false;
function used() {
  if (!watchUse) return;
  watchUse = false;
  post({ type: 'used' });
}
window.addEventListener('mousedown', used, true);
window.addEventListener('keydown', (event) => {
  if (['Control', 'Shift', 'Alt', 'Meta'].includes(event.key)) return;
  if (event.ctrlKey && ['z', 'y', 's'].includes(event.key.toLowerCase())) return;
  used();
}, true);

// Ctrl+wheel zooms the page, in the app's steps.
window.addEventListener('wheel', (event) => {
  if (!event.ctrlKey) return;
  event.preventDefault();
  // A trackpad can read a second finger as a pinch; zooming now would move the text being
  // selected.
  if (press) return;
  post({ type: 'wheel', delta: event.wheelDelta || -event.deltaY });
}, { passive: false });

// Dropping a file would open it in the page; the app opens files.
window.addEventListener('dragover', (event) => {
  if (event.dataTransfer?.types.includes('Files')) event.preventDefault();
});
window.addEventListener('drop', (event) => {
  if (event.dataTransfer?.types.includes('Files')) event.preventDefault();
});

// ---------------------------------------------------------------- measuring typing

const afterPaint = () => new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve, 0)));
let keyAt = null;
const typing = [];
window.addEventListener('keydown', () => { if (keyAt === null) keyAt = performance.now(); }, true);
window.addEventListener('keyup', () => setTimeout(() => { keyAt = null; }, 50), true);
function afterEdit() {
  if (keyAt === null) return;
  const started = keyAt;
  keyAt = null;
  afterPaint().then(() => {
    typing.push(performance.now() - started);
    if (typing.length >= 200) {
      const sorted = typing.splice(0).sort((a, b) => a - b);
      log(`typing: median ${sorted[100].toFixed(1)} ms, 95th ${sorted[190].toFixed(1)} ms, max ${sorted[199].toFixed(1)} ms`);
    }
  });
}

// ---------------------------------------------------------------- the app's messages

host?.addEventListener('message', (event) => {
  const message = event.data;
  switch (message.type) {
    case 'load':
      if (mode === 'source') showVisual();
      open(message.doc, !!message.changed);
      if (message.focus !== false) editor.commands.focus('start');
      scroller().scrollTo(0, 0);
      break;
    case 'source': showSource(message.markdown); break;
    case 'visual': showVisual(); break;
    case 'settings':
      settings = { ...settings, ...message };
      applySettings();
      break;
    case 'command': run(message); break;
    case 'get': {
      const reply = { type: 'reply', id: message.id };
      if (message.what === 'markdown') reply.markdown = source.value;
      else if (message.what === 'spelling') {
        checked = { id: message.id, content: searchable() };
        if (mode === 'source') reply.markdown = source.value;
        else reply.blocks = editor ? textBlocks() : [];
      }
      else if (message.what === 'accessibility') {
        if (mode === 'source') reply.markdown = source.value;
        else reply.parts = editor ? accessibilityParts() : [];
      }
      else reply.doc = editor ? editor.getJSON() : null;
      // What a save would write, to compare with once it is saved. (Gets for other uses, such
      // as export, are never saved: keep only the latest few.)
      if (sent.size >= 8) sent.delete(sent.keys().next().value);
      if (message.what === 'markdown') sent.set(message.id, { markdown: source.value });
      else if (message.what === 'doc' && editor) sent.set(message.id, { doc: editor.state.doc });
      post(reply);
      break;
    }
    case 'diagrams':
      exportDiagrams(message.sources || [], message.png || false)
        .then((diagrams) => post({ type: 'reply', id: message.id, diagrams }));
      break;
    case 'diagram':
      exportSelectedDiagram(message.png || false, message.jpeg || false, !!message.portable)
        .then((diagram) => post({ type: 'reply', id: message.id, diagram }));
      break;
    case 'find': {
      const typing = message.query && message.query !== search.query;
      setSearch(message);
      if (typing) scheduleFind();
      else findMatches();
      break;
    }
    case 'select': select(message.from, message.to, message.ratio ?? 0.33); break;
    case 'spelling': setSpelling(message.check, message.words || []); break;
    case 'setSource': setSource(message.markdown); break;
    case 'update': updateDocument(message.id, message.doc); break;
    case 'replace':
      replaceRanges((message.changes || []).map(([from, to, text, expected]) => ({ from, to, text, expected })));
      break;
    case 'replaceAll':
      replaceRanges(collectMatches().map(({ from, to }) => ({ from, to, text: message.text })));
      break;
    case 'saved': saved(message.id); break;
    case 'watchUse': watchUse = message.on; break;
    case 'menu': post({ type: 'menu', id: message.id, misspelled: menuWord, ...menuState() }); break;
    case 'focus':
      if (mode === 'source') source.focus();
      else editor?.commands.focus();
      break;
    case 'clipboard':
      // The cursor back from the ribbon first; then the app runs the command here.
      if (mode === 'source') source.focus();
      else editor?.commands.focus();
      post({ type: 'clipboard', name: message.name });
      break;
    default: log(`unknown message ${message.type}`);
  }
});

open({ type: 'doc', content: [{ type: 'paragraph' }] });
post({ type: 'ready' });
