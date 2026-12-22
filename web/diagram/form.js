// The diagram form: a Mermaid flowchart's steps, each with the steps it connects to, and the
// Mermaid source. Diagram Lab (lab.js) shows it in a page of its own, beside a drawing of the
// diagram; the editor (web/editor.js) shows it in a panel beside the document, without one, as
// the diagram in the document is redrawn as it changes.
//
// The text is what matters: every change in the form is an edit to it (flowchart.js), and the
// form and the drawing are made again from it. The source can be changed too; the form follows.
//
//   const form = DiagramForm.create(root, {
//     draw(text),        // optional: Mermaid's drawing of `text`, a promise of {svg} or a
//                        // thrown error; without it the form has no drawing
//     onEdit(text),      // after each change made here (typing, the form, undo and redo)
//     onHistory(),       // after canUndo or canRedo may have changed
//   });
//   form.load(text)      // a diagram to edit, with no undo yet
//   form.replace(text)   // the diagram changed elsewhere: shown, with undo kept
//   form.text · form.model · form.change(op) · form.undo() · form.redo() · form.canUndo ·
//   form.canRedo · form.focusFirst() · form.setDark(dark) · form.redraw() · form.destroy()
//
// Ids in the form start with `df-`, so only one form can be on a page at a time.
(() => {
  'use strict';

  function element(tag, attributes = {}, ...children) {
    const node = document.createElement(tag);
    for (const [name, value] of Object.entries(attributes)) {
      if (value === null || value === undefined || value === false) continue;
      if (name === 'text') node.textContent = value;
      else if (name in node && typeof value !== 'string') node[name] = value;
      else node.setAttribute(name, value === true ? '' : value);
    }
    for (const child of children.flat()) {
      if (child === null || child === undefined || child === false) continue;
      node.append(child);
    }
    return node;
  }

  const hidden = (text) => element('span', { class: 'df-hidden', text });

  function field(id, label, control, { help, grow, area } = {}) {
    control.id = id;
    if (help) control.setAttribute('aria-describedby', `${id}-help`);
    return element('div', { class: `df-field${grow ? ' df-grow' : ''}`, 'data-area': area },
      element('label', { for: id }, label),
      control,
      help && element('span', { class: 'df-help', id: `${id}-help`, text: help }));
  }

  function select(choices, value, extra) {
    const control = element('select');
    for (const choice of choices) {
      control.append(element('option', { value: choice.key, text: choice.name }));
    }
    if (extra && !choices.some((choice) => choice.key === value)) {
      control.append(element('option', { value, text: extra }));
    }
    control.value = value;
    return control;
  }

  function create(root, options) {
    const draw = options.draw;
    const onEdit = options.onEdit || (() => {});
    const onHistory = options.onHistory || (() => {});

    root.classList.add('diagram-form');
    const form = element('section', { class: 'df-form', 'aria-label': 'Diagram form' });
    const picture = element('div', { class: 'df-drawing', role: 'img', 'aria-label': 'The drawing' });
    const problem = element('p', { class: 'df-problem', role: 'status' });
    const source = element('textarea', { spellcheck: 'false', id: 'df-source', class: 'df-source-text' });
    const sourceBox = element('details', { class: 'df-source' },
      element('summary', { text: 'Mermaid source' }),
      element('label', { for: 'df-source', class: 'df-hidden', text: 'Mermaid source' }),
      source);
    const drawing = typeof draw === 'function';
    // Without a drawing, the source is under the form, in one column that scrolls as one.
    const preview = drawing
      ? element('section', { class: 'df-preview', 'aria-label': 'Drawing' },
        element('h3', { class: 'df-heading', text: 'Drawing' }),
        picture, problem, sourceBox)
      : element('section', { class: 'df-preview', 'aria-label': 'Mermaid source' }, sourceBox);
    const announcer = element('div', { class: 'df-hidden', 'aria-live': 'polite' });
    root.replaceChildren(element('div', { class: `df-layout${drawing ? '' : ' df-single'}` }, form, preview), announcer);

    const state = {
      text: '',
      model: Flowchart.read(''),
      // Undo: earlier texts; a run of typing in one box is one step.
      undo: [],
      redo: [],
      lastKey: null,
      lastTime: 0,
    };

    // -------------------------------------------------------------------------------------
    // The text

    /**
     * Makes `text` the diagram. `key` groups typing into one undo step; `from` is where the
     * change came from ('form', 'source', 'history', 'load', 'outside'); `rebuild` makes the
     * form again (it is kept, with its focus, when only a box's text changed).
     */
    function setText(text, { key = null, from = 'form', rebuild = true } = {}) {
      const before = state.text;
      if (from === 'form' || from === 'source') {
        const now = Date.now();
        const joined = key && key === state.lastKey && now - state.lastTime < 1500;
        if (!joined && text !== before) state.undo.push(before);
        if (state.undo.length > 200) state.undo.shift();
        state.redo = [];
        state.lastKey = key;
        state.lastTime = now;
      } else {
        state.lastKey = null;
      }
      state.text = text;
      state.model = Flowchart.read(text);
      if (from !== 'source' && source.value !== text) source.value = text;
      if (rebuild) renderForm();
      else refreshNames();
      drawSoon();
      onHistory();
      if (from === 'form' || from === 'source' || from === 'history') {
        if (text !== before) onEdit(text);
      }
    }

    /** Applies an edit from the form, or says why it could not. */
    function change(op, extra = {}) {
      try {
        const result = Flowchart.edit(state.text, op);
        setText(result.text, { from: 'form', ...extra });
        return result;
      } catch (error) {
        announce(`That change could not be made: ${error.message}`);
        console.error(error);
        return null;
      }
    }

    function undo() {
      if (!state.undo.length) return;
      state.redo.push(state.text);
      setText(state.undo.pop(), { from: 'history' });
      announce('Undone');
    }

    function redo() {
      if (!state.redo.length) return;
      state.undo.push(state.text);
      setText(state.redo.pop(), { from: 'history' });
      announce('Redone');
    }

    // -------------------------------------------------------------------------------------
    // The form

    /** What a step is called in lists: its text, and its id too when two have the same text. */
    function stepNames() {
      const names = new Map();
      const counts = new Map();
      for (const step of state.model.steps) counts.set(step.label, (counts.get(step.label) || 0) + 1);
      for (const step of state.model.steps) {
        const label = step.label.trim() || '(no text)';
        names.set(step.id, counts.get(step.label) > 1 ? `${label} (${step.id})` : label);
      }
      for (const group of state.model.groups) {
        if (group.id) names.set(group.id, `Group: ${group.title || group.id}`);
      }
      return names;
    }

    function stepChoices(value) {
      const names = stepNames();
      const choices = [...names].map(([key, name]) => ({ key, name }));
      return select(choices, value, value);
    }

    function renderForm() {
      const focus = rememberFocus();
      const model = state.model;
      form.replaceChildren();
      if (model.problem === 'empty') {
        form.append(element('div', { class: 'df-notice' },
          element('p', { text: 'There is no diagram yet.' }),
          element('button', { type: 'button', class: 'df-primary', 'data-action': 'start', id: 'df-start', text: 'Start a flowchart' })));
        restoreFocus(focus);
        return;
      }
      if (model.problem === 'other') {
        form.append(element('div', { class: 'df-notice' },
          element('p', { text: `This is a ${model.kind} diagram. The form edits flowcharts only, so this one can be changed in the Mermaid source.` })));
        sourceBox.open = true;
        restoreFocus(focus);
        return;
      }
      if (model.unknown.length) {
        form.append(element('div', { class: 'df-notice' },
          element('p', { text: model.unknown.length === 1
            ? 'The form does not understand one line of this diagram. It is kept as written, and can be changed in the Mermaid source:'
            : `The form does not understand ${model.unknown.length} lines of this diagram. They are kept as written, and can be changed in the Mermaid source:` }),
          element('ul', {}, model.unknown.map((each) => element('li', {},
            `Line ${each.line}: `, element('code', { text: each.text }))))));
      }
      form.append(diagramFields(model), stepFields(model));
      const others = otherConnections(model);
      if (others) form.append(others);
      restoreFocus(focus);
    }

    function diagramFields(model) {
      const title = element('input', { type: 'text', value: model.title, 'data-edit': 'title' });
      const description = element('textarea', { rows: 2, 'data-edit': 'description' });
      description.value = model.description;
      const direction = select(Flowchart.DIRECTIONS, model.direction);
      direction.dataset.edit = 'direction';
      return element('fieldset', {},
        element('legend', { text: 'Diagram' }),
        field('df-title', 'Title', title, { help: 'Read by screen readers, and the alt text of the drawing in exports.' }),
        field('df-description', 'Description', description, { help: 'What the diagram shows, for someone who cannot see it.' }),
        field('df-direction', 'Direction', direction));
    }

    /** The steps, each with the connections that start from it. */
    function stepFields(model) {
      const list = element('ol', { class: 'df-steps', id: 'df-steps' });
      model.steps.forEach((step, index) => {
        const number = index + 1;
        const text = element('input', { type: 'text', value: step.label, 'data-edit': 'label' });
        const shape = select(Flowchart.SHAPES, step.shape, `Other (${step.shape})`);
        shape.dataset.edit = 'shape';
        const links = [];
        model.connections.forEach((connection, at) => {
          if (connection.from === step.id) links.push(connectionRow(connection, at, `step ${number}`));
        });
        list.append(element('li', { class: 'df-step', 'data-id': step.id },
          element('div', { class: 'df-step-head' },
            element('span', { class: 'df-number', 'aria-hidden': 'true', text: `${number}` }),
            field(`df-step-${step.id}-text`, ['Text', hidden(` of step ${number}`)], text, { grow: true }),
            field(`df-step-${step.id}-shape`, ['Shape', hidden(` of step ${number}`)], shape),
            element('button', { type: 'button', class: 'df-quiet', 'data-action': 'remove-step', id: `df-step-${step.id}-remove` },
              'Remove', hidden(` step ${number}`))),
          step.group && element('p', { class: 'df-group-note', text: `In group: ${step.group}` }),
          links.length
            ? element('ul', { class: 'df-links', 'aria-label': `Connections from step ${number}` }, links)
            : null,
          element('div', { class: 'df-step-actions' },
            element('button', { type: 'button', 'data-action': 'connect', id: `df-step-${step.id}-connect` },
              'Connect to…', hidden(` from step ${number}`)),
            element('button', { type: 'button', 'data-action': 'next', id: `df-step-${step.id}-next` },
              'Add next step', hidden(` after step ${number}`)))));
      });
      return element('fieldset', {},
        element('legend', { text: 'Steps' }),
        model.steps.length ? list : element('p', { class: 'df-empty', text: 'No steps yet.' }),
        element('button', { type: 'button', 'data-action': 'add-step', id: 'df-add-step' }, 'Add step'));
    }

    /** A connection under the step it starts from: where it goes, and how it looks. With
     * `from`, it also says where it starts (for a connection from a group). */
    function connectionRow(connection, index, owner, from = false) {
      const id = `df-link-${index}`;
      const to = stepChoices(connection.to);
      to.dataset.edit = 'to';
      const label = element('input', { type: 'text', value: connection.label, 'data-edit': 'connection-label', placeholder: 'None' });
      const line = select(Flowchart.LINES, connection.line);
      line.dataset.edit = 'line';
      const ends = select(Flowchart.ENDS, connection.ends, 'Other');
      ends.dataset.edit = 'ends';
      let start = null;
      if (from) {
        const choices = stepChoices(connection.from);
        choices.dataset.edit = 'from';
        start = field(`${id}-from`, ['From', hidden(` in connection ${index + 1}`)], choices, { area: 'from' });
      }
      const target = ` of the connection to ${stepNames().get(connection.to) || connection.to}`;
      return element('li', { class: `df-link${from ? ' df-from' : ''}`, 'data-index': index },
        element('span', { class: 'df-arrow', 'aria-hidden': 'true', text: '→' }),
        start,
        field(`${id}-to`, ['Goes to', hidden(` from ${owner}`)], to, { area: 'to' }),
        field(`${id}-label`, ['Label', hidden(target)], label, { area: 'label' }),
        field(`${id}-line`, ['Line', hidden(target)], line, { area: 'line' }),
        field(`${id}-ends`, ['Ends', hidden(target)], ends, { area: 'ends' }),
        element('button', { type: 'button', class: 'df-quiet', 'data-action': 'remove-connection', 'data-area': 'remove', id: `${id}-remove` },
          'Remove', hidden(` the connection to ${stepNames().get(connection.to) || connection.to}`)));
    }

    function otherConnections(model) {
      const ids = new Set(model.steps.map((step) => step.id));
      const rows = [];
      model.connections.forEach((connection, index) => {
        if (!ids.has(connection.from)) rows.push(connectionRow(connection, index, 'the group', true));
      });
      if (!rows.length) return null;
      return element('fieldset', {},
        element('legend', { text: 'Connections from groups' }),
        element('ul', { class: 'df-links df-other' }, rows));
    }

    /** The step names in the connections' lists, after a step's text changed. */
    function refreshNames() {
      const names = stepNames();
      for (const list of form.querySelectorAll('select[data-edit="from"], select[data-edit="to"]')) {
        for (const option of list.options) {
          if (names.has(option.value)) option.textContent = names.get(option.value);
        }
      }
    }

    function rememberFocus() {
      const active = document.activeElement;
      if (!active || !form.contains(active) || !active.id) return null;
      return {
        id: active.id,
        start: active.selectionStart ?? null,
        end: active.selectionEnd ?? null,
      };
    }

    function restoreFocus(focus) {
      if (!focus) return;
      focusId(focus.id, focus);
    }

    function focusId(id, selection) {
      const target = document.getElementById(id);
      if (!target || !root.contains(target)) return false;
      target.focus();
      if (selection && selection.start !== null && 'setSelectionRange' in target) {
        try {
          target.setSelectionRange(selection.start, selection.end);
        } catch {
          // Not a text box.
        }
      }
      return true;
    }

    function announce(text) {
      announcer.textContent = '';
      // A new node, so the same words are read again.
      setTimeout(() => {
        announcer.textContent = text;
      }, 30);
    }

    // What the form's boxes and lists change.
    form.addEventListener('input', (event) => {
      const target = event.target;
      const kind = target.dataset.edit;
      if (!kind || target.tagName === 'SELECT') return;
      switch (kind) {
        case 'title':
        case 'description':
          change({ type: kind, value: target.value }, { key: kind, rebuild: false });
          break;
        case 'label': {
          const id = target.closest('.df-step').dataset.id;
          change({ type: 'label', id, value: target.value }, { key: `label:${id}`, rebuild: false });
          break;
        }
        case 'connection-label': {
          const index = Number(target.closest('.df-link').dataset.index);
          change({ type: 'connection', index, label: target.value },
            { key: `connection-label:${index}`, rebuild: false });
          break;
        }
        default:
      }
    });

    form.addEventListener('change', (event) => {
      const target = event.target;
      if (target.tagName !== 'SELECT') return;
      switch (target.dataset.edit) {
        case 'direction':
          change({ type: 'direction', value: target.value });
          break;
        case 'shape':
          change({ type: 'shape', id: target.closest('.df-step').dataset.id, value: target.value });
          break;
        case 'from':
        case 'to':
        case 'line':
        case 'ends':
          change({ type: 'connection', index: Number(target.closest('.df-link').dataset.index), [target.dataset.edit]: target.value });
          break;
        default:
      }
    });

    form.addEventListener('click', (event) => {
      const button = event.target.closest('button[data-action]');
      if (!button) return;
      const step = button.closest('.df-step');
      switch (button.dataset.action) {
        case 'start':
          setText(Flowchart.starter());
          focusId('df-title');
          break;
        case 'add-step': {
          const result = change({ type: 'addStep', label: 'New step' });
          if (result) focusNewStep(result.id, 'Step added.');
          break;
        }
        case 'next': {
          const result = change({ type: 'addStep', label: 'New step', from: step.dataset.id });
          if (result) focusNewStep(result.id, 'Step added, with a connection to it.');
          break;
        }
        case 'connect':
          connect(step.dataset.id);
          break;
        case 'remove-step': {
          const index = state.model.steps.findIndex((each) => each.id === step.dataset.id);
          const label = state.model.steps[index].label;
          if (!change({ type: 'removeStep', id: step.dataset.id })) break;
          const next = state.model.steps[Math.min(index, state.model.steps.length - 1)];
          if (!(next && focusId(`df-step-${next.id}-text`))) focusId('df-add-step');
          announce(`Step “${label}” removed.`);
          break;
        }
        case 'remove-connection': {
          const index = Number(button.closest('.df-link').dataset.index);
          const from = state.model.connections[index].from;
          if (!change({ type: 'removeConnection', index })) break;
          if (!focusId(`df-step-${from}-connect`)) focusId('df-add-step');
          announce('Connection removed.');
          break;
        }
        default:
      }
    });

    /** A new connection from step `from`, to the first step after it that it does not go to
     * yet (or else before it), with its "Goes to" list focused to choose another. */
    function connect(from) {
      const steps = state.model.steps;
      const taken = new Set(state.model.connections
        .filter((connection) => connection.from === from)
        .map((connection) => connection.to));
      const at = steps.findIndex((step) => step.id === from);
      const order = [...steps.slice(at + 1), ...steps.slice(0, at)];
      const target = order.find((step) => !taken.has(step.id)) || order[0] || steps[at];
      if (!change({ type: 'addConnection', from, to: target.id })) return;
      const index = state.model.connections.length - 1;
      focusId(`df-link-${index}-to`);
      announce(`Connection added, to “${target.label}”. Choose the step it goes to.`);
    }

    function focusNewStep(id, message) {
      const box = document.getElementById(`df-step-${id}-text`);
      if (box && root.contains(box)) {
        box.focus();
        box.select();
      }
      announce(message);
    }

    // The source: the form follows it, after a pause in typing.
    let sourceTimer = null;
    source.addEventListener('input', () => {
      clearTimeout(sourceTimer);
      sourceTimer = setTimeout(() => setText(source.value, { from: 'source', key: 'source' }), 400);
    });

    // Ctrl+Z and Ctrl+Y, outside the text boxes (which have their own).
    root.addEventListener('keydown', (event) => {
      if (!event.ctrlKey || event.altKey) return;
      const key = event.key.toLowerCase();
      if (event.target.matches('input, textarea')) return;
      if (key === 'z') (event.shiftKey ? redo : undo)();
      else if (key === 'y') redo();
      else return;
      event.preventDefault();
    });

    // -------------------------------------------------------------------------------------
    // The drawing

    let drawTimer = null;
    let latest = 0;

    function drawSoon() {
      if (!drawing) return;
      clearTimeout(drawTimer);
      drawTimer = setTimeout(redraw, 250);
    }

    async function redraw() {
      if (!drawing) return;
      clearTimeout(drawTimer);
      const ticket = ++latest;
      const text = state.text;
      if (!text.trim()) {
        picture.replaceChildren();
        problem.textContent = '';
        return;
      }
      try {
        const { svg } = await draw(text);
        if (ticket !== latest) return;
        picture.innerHTML = svg;
        picture.classList.remove('df-stale');
        problem.textContent = '';
      } catch (error) {
        if (ticket !== latest) return;
        picture.classList.add('df-stale');
        const line = error && error.line ? `Line ${error.line}: ` : '';
        const message = (error && (error.shortMessage || error.message)) || String(error);
        problem.textContent = `The drawing could not be made. ${line}${message.split('\n')[0]}`;
      }
    }

    return {
      root,
      get text() { return state.text; },
      get model() { return state.model; },
      get canUndo() { return state.undo.length > 0; },
      get canRedo() { return state.redo.length > 0; },
      load(text) {
        state.undo = [];
        state.redo = [];
        sourceBox.open = false;
        setText(text, { from: 'load' });
      },
      replace(text) {
        if (text !== state.text) setText(text, { from: 'outside' });
      },
      change,
      undo,
      redo,
      announce,
      /** The first thing to change: the diagram's title, or the button that starts one. */
      focusFirst() {
        return focusId('df-title') || focusId('df-start') || focusId('df-source');
      },
      setDark(dark) {
        root.classList.toggle('df-dark', !!dark);
      },
      redraw,
      destroy() {
        clearTimeout(drawTimer);
        clearTimeout(sourceTimer);
        latest += 1;
        root.replaceChildren();
        root.classList.remove('diagram-form', 'df-dark');
      },
    };
  }

  globalThis.DiagramForm = { create };
})();
