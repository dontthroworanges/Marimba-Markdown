// Tests of flowchart.js (reading, and each edit writing back only what it changes) and of the
// form (form.js) that makes those edits.
(() => {
  'use strict';
  const results = [];

  function test(name, body) {
    try {
      body();
      results.push({ name, ok: true });
    } catch (error) {
      results.push({ name, ok: false, message: error && error.message ? error.message : String(error) });
    }
  }

  function equal(actual, expected, what = 'value') {
    const a = JSON.stringify(actual);
    const e = JSON.stringify(expected);
    if (a !== e) throw new Error(`${what}:\n  expected ${e}\n  got      ${a}`);
  }

  const lines = (...all) => all.join('\n') + '\n';
  const edit = (text, op) => Flowchart.edit(text, op).text;

  test('reads steps, shapes and connections', () => {
    const model = Flowchart.read(lines(
      'flowchart LR',
      '    A([Start]) --> B{Is it raining?}',
      '    B -->|Yes| C[Take an umbrella]',
      '    B -- No --> D[/Go out/]',
      '    C -.-> D',
      '    D ==> E[(Records)]',
    ));
    equal(model.problem, null, 'problem');
    equal(model.direction, 'LR', 'direction');
    equal(model.steps.map((step) => [step.id, step.label, step.shape]), [
      ['A', 'Start', 'stadium'],
      ['B', 'Is it raining?', 'diam'],
      ['C', 'Take an umbrella', 'rect'],
      ['D', 'Go out', 'lean-r'],
      ['E', 'Records', 'cyl'],
    ], 'steps');
    equal(model.connections, [
      { from: 'A', to: 'B', label: '', line: 'solid', ends: 'arrow' },
      { from: 'B', to: 'C', label: 'Yes', line: 'solid', ends: 'arrow' },
      { from: 'B', to: 'D', label: 'No', line: 'solid', ends: 'arrow' },
      { from: 'C', to: 'D', label: '', line: 'dotted', ends: 'arrow' },
      { from: 'D', to: 'E', label: '', line: 'thick', ends: 'arrow' },
    ], 'connections');
  });

  test('reads every bracket shape', () => {
    const shapes = {
      '[a]': 'rect', '(a)': 'rounded', '([a])': 'stadium', '{a}': 'diam', '[/a/]': 'lean-r',
      '[\\a\\]': 'lean-l', '[[a]]': 'fr-rect', '[(a)]': 'cyl', '{{a}}': 'hex', '((a))': 'circle',
      '(((a)))': 'dbl-circ', '[/a\\]': 'trap-b', '[\\a/]': 'trap-t', '>a]': 'odd',
    };
    for (const [brackets, shape] of Object.entries(shapes)) {
      const model = Flowchart.read(lines('flowchart TD', `    X${brackets}`));
      equal([model.steps[0].label, model.steps[0].shape], ['a', shape], brackets);
    }
  });

  test('reads quoted labels, entities and the @{} shapes', () => {
    const model = Flowchart.read(lines(
      'graph TD',
      '    A["Say #quot;hi#quot; (now)"] --> B@{ shape: doc, label: "Report" }',
      '    C@{ shape: database }',
      '    D["`**Bold**`"]',
    ));
    equal(model.steps.map((step) => [step.label, step.shape]), [
      ['Say "hi" (now)', 'rect'], ['Report', 'doc'], ['C', 'cyl'], ['**Bold**', 'rect'],
    ]);
  });

  test('reads chains and groups of steps', () => {
    const model = Flowchart.read(lines('flowchart TD', '    A --> B & C --> D'));
    equal(model.connections.map((c) => `${c.from}${c.to}`), ['AB', 'AC', 'BD', 'CD']);
  });

  test('reads all the kinds of line', () => {
    const model = Flowchart.read(lines(
      'flowchart TD',
      '    A --- B', '    A <--> C', '    A --o D', '    A --x E', '    A ~~~ F',
      '    A -. maybe .-> G', '    A == sure ==> H', '    A ---> I', '    A -->|"a | b"| J',
    ));
    equal(model.connections.map((c) => [c.line, c.ends, c.label]), [
      ['solid', 'none', ''], ['solid', 'both', ''], ['solid', 'circle', ''], ['solid', 'cross', ''],
      ['invisible', 'none', ''], ['dotted', 'arrow', 'maybe'], ['thick', 'arrow', 'sure'],
      ['solid', 'arrow', ''], ['solid', 'arrow', 'a | b'],
    ]);
  });

  test('reads title, description, groups and what it does not know', () => {
    const model = Flowchart.read(lines(
      '---',
      'title: Shown above',
      '---',
      '%%{init: {"theme": "forest"}}%%',
      'flowchart TB',
      '    accTitle: Getting ready',
      '    accDescr {',
      '        Two lines',
      '        of description',
      '    }',
      '    subgraph one [The first part]',
      '        A --> B',
      '    end',
      '    classDef hot fill:#f96',
      '    class A hot',
      '    A ->> B',
    ));
    equal(model.title, 'Getting ready', 'title');
    equal(model.description, 'Two lines\nof description', 'description');
    equal(model.direction, 'TD', 'direction');
    equal(model.steps.map((step) => step.group), ['The first part', 'The first part'], 'groups');
    equal(model.unknown.map((each) => each.text), ['A ->> B'], 'unknown');
  });

  test('says what is not a flowchart', () => {
    equal(Flowchart.read('sequenceDiagram\n  A->>B: hi\n').problem, 'other');
    equal(Flowchart.read('sequenceDiagram\n').kind, 'sequenceDiagram');
    equal(Flowchart.read('').problem, 'empty');
    equal(Flowchart.read('%% just a comment\n').problem, 'empty');
  });

  test('statements on one line, split at semicolons', () => {
    const model = Flowchart.read('graph TD;A-->B;B-->C[Done];\n');
    equal(model.connections.map((c) => `${c.from}${c.to}`), ['AB', 'BC']);
    equal(edit('graph TD;A-->B;B-->C[Done];\n', { type: 'label', id: 'C', value: 'Finished' }),
      'graph TD; A-->B; B --> C[Finished];\n');
  });

  const sample = lines(
    'flowchart TD',
    '    %% Keep me',
    '    A([Start]) --> B{Ready?}',
    '    B -->|Yes| C[Go]',
    '    B -->|No| A',
    '    style C fill:#9f9',
    '    linkStyle 2 stroke:red',
  );

  test('changing a label rewrites only its line', () => {
    equal(edit(sample, { type: 'label', id: 'C', value: 'Go now' }), sample.replace('C[Go]', 'C[Go now]'));
  });

  test('a label that needs quotes gets them', () => {
    const text = edit(sample, { type: 'label', id: 'C', value: 'Go [fast] "now"' });
    equal(text.includes('C["Go [fast] #quot;now#quot;"]'), true, text);
    equal(Flowchart.read(text).steps[2].label, 'Go [fast] "now"');
  });

  test('a step named only by its id gets text where it is first named', () => {
    const text = edit(lines('flowchart TD', '    A --> B'), { type: 'label', id: 'B', value: 'Bee' });
    equal(text, lines('flowchart TD', '    A --> B[Bee]'));
  });

  test('changing a shape', () => {
    equal(edit(sample, { type: 'shape', id: 'C', value: 'cyl' }), sample.replace('C[Go]', 'C[(Go)]'));
    const doc = edit(sample, { type: 'shape', id: 'C', value: 'doc' });
    equal(doc.includes('C@{ shape: doc, label: "Go" }'), true, doc);
    equal(Flowchart.read(doc).steps[2].shape, 'doc');
  });

  test('direction, title and description', () => {
    let text = edit(sample, { type: 'direction', value: 'LR' });
    equal(text.split('\n')[0], 'flowchart LR');
    text = edit(text, { type: 'title', value: 'Ready check' });
    text = edit(text, { type: 'description', value: 'Asks whether we are ready.' });
    equal(text.split('\n').slice(0, 3), [
      'flowchart LR', '    accTitle: Ready check', '    accDescr: Asks whether we are ready.',
    ]);
    text = edit(text, { type: 'description', value: 'Line one\nLine two' });
    equal(text.split('\n').slice(2, 6), ['    accDescr {', '        Line one', '        Line two', '    }']);
    equal(Flowchart.read(text).description, 'Line one\nLine two');
    text = edit(text, { type: 'title', value: '' });
    equal(text.includes('accTitle'), false, 'title removed');
    equal(edit('graph TB\n  A\n', { type: 'direction', value: 'TD' }), 'graph TB\n  A\n');
  });

  test('adding a step after another', () => {
    const result = Flowchart.edit(sample, { type: 'addStep', label: 'Celebrate', from: 'C' });
    equal(result.id, 'D');
    equal(result.text, sample + '    C --> D[Celebrate]\n');
  });

  test('adding a step on its own, and a connection', () => {
    let text = Flowchart.edit(sample, { type: 'addStep', label: 'Wait', shape: 'rounded' }).text;
    text = edit(text, { type: 'addConnection', from: 'B', to: 'D', label: 'Not yet', line: 'dotted' });
    equal(text, sample + '    D(Wait)\n    B -.->|Not yet| D\n');
  });

  test('changing a connection', () => {
    let text = edit(sample, { type: 'connection', index: 1, label: 'Yes!', line: 'thick' });
    equal(text, sample.replace('B -->|Yes| C[Go]', 'B ==>|Yes!| C[Go]'));
    text = edit(sample, { type: 'connection', index: 1, ends: 'none', label: '' });
    equal(text.includes('B --- C[Go]'), true, text);
  });

  test('moving a connection keeps the text of the step it leaves', () => {
    const text = edit(sample, { type: 'connection', index: 1, to: 'A' });
    equal(text, sample.replace('    B -->|Yes| C[Go]', '    C[Go]\n    B -->|Yes| A'));
  });

  test('a connection in a chain is separated before it changes', () => {
    const text = edit(lines('flowchart TD', '    A[One] --> B[Two] --> C[Three]'),
      { type: 'connection', index: 1, label: 'then' });
    equal(text, lines('flowchart TD', '    A[One] --> B[Two]', '    B -->|then| C[Three]'));
  });

  test('groups of steps are separated in Mermaid\'s order', () => {
    const text = edit(lines('flowchart TD', '    A & B --> C[See]'), { type: 'removeConnection', index: 0 });
    equal(text, lines('flowchart TD', '    A', '    C[See]', '    B --> C'));
  });

  test('removing a connection renumbers linkStyle', () => {
    const text = edit(sample, { type: 'removeConnection', index: 0 });
    equal(text, sample.replace('    A([Start]) --> B{Ready?}\n', '    A([Start])\n    B{Ready?}\n')
      .replace('linkStyle 2', 'linkStyle 1'));
    const gone = edit(sample, { type: 'removeConnection', index: 2 });
    equal(gone.includes('linkStyle'), false, gone);
  });

  test('removing a step removes its connections, style and classes', () => {
    const text = edit(lines(
      'flowchart TD',
      '    A --> B[Bee]',
      '    B --> C',
      '    style B fill:#f00',
      '    click B "https://example.com"',
      '    class A,B hot',
      '    linkStyle 1 stroke:red',
    ), { type: 'removeStep', id: 'B' });
    equal(text, lines('flowchart TD', '    A', '    C', '    class A hot'));
  });

  test('comments, blank lines and line endings stay', () => {
    const text = 'flowchart TD\r\n\r\n    %% note\r\n    A --> B\r\n';
    equal(edit(text, { type: 'label', id: 'B', value: 'Bee' }), 'flowchart TD\r\n\r\n    %% note\r\n    A --> B[Bee]\r\n');
  });

  test('new steps get unused ids', () => {
    let text = lines('flowchart TD', '    A --> B', '    subgraph C [Group]', '    end');
    const result = Flowchart.edit(text, { type: 'addStep', label: 'x' });
    equal(result.id, 'D');
  });

  test('edge ids and properties are not steps', () => {
    const model = Flowchart.read(lines('flowchart TD', '    A e1@--> B', '    e1@{ animate: true }'));
    equal(model.steps.map((step) => step.id), ['A', 'B']);
    equal(model.connections.length, 1);
  });

  test('every shape, line and end reads back as written', () => {
    const label = 'Say "hi" [x] (y) {z} | p';
    let text = Flowchart.starter();
    const added = [];
    for (const shape of Flowchart.SHAPES) {
      const result = Flowchart.edit(text, { type: 'addStep', label, shape: shape.key, from: 'A' });
      text = result.text;
      added.push([result.id, shape.key]);
    }
    for (const line of Flowchart.LINES) {
      for (const ends of Flowchart.ENDS) {
        text = edit(text, { type: 'addConnection', from: 'A', to: 'B', label: 'x', line: line.key, ends: ends.key });
      }
    }
    const model = Flowchart.read(text);
    for (const [id, shape] of added) {
      const step = model.steps.find((each) => each.id === id);
      equal([step.label, step.shape], [label, shape], id);
    }
    const written = model.connections.slice(-Flowchart.LINES.length * Flowchart.ENDS.length);
    let at = 0;
    for (const line of Flowchart.LINES) {
      for (const ends of Flowchart.ENDS) {
        const invisible = line.key === 'invisible';
        equal([written[at].line, written[at].ends, written[at].label],
          [line.key, invisible ? 'none' : ends.key, invisible ? '' : 'x'], `${line.key} ${ends.key}`);
        at += 1;
      }
    }
  });

  test('a written edit reads back the same', () => {
    let text = Flowchart.starter();
    const ops = [
      { type: 'addStep', label: 'Check (twice)', shape: 'diam', from: 'B' },
      { type: 'connection', index: 0, ends: 'both', line: 'dotted', label: 'go' },
      { type: 'shape', id: 'A', value: 'hex' },
      { type: 'removeStep', id: 'C' },
    ];
    for (const op of ops) text = edit(text, op);
    const model = Flowchart.read(text);
    equal(model.steps.map((step) => [step.id, step.label, step.shape]), [
      ['A', 'Start', 'hex'], ['B', 'First step', 'rect'], ['D', 'Check (twice)', 'diam'],
    ], text);
    equal(model.connections, [
      { from: 'A', to: 'B', label: 'go', line: 'dotted', ends: 'both' },
      { from: 'B', to: 'D', label: '', line: 'solid', ends: 'arrow' },
    ], text);
  });

  // ---------------------------------------------------------------------------------------
  // The form

  /** A form in the page, drawing nothing, that keeps what it was told. */
  function makeForm(text) {
    const root = document.createElement('div');
    document.body.append(root);
    const edits = [];
    const form = DiagramForm.create(root, {
      draw: () => Promise.resolve({ svg: '<svg></svg>' }),
      onEdit: (next) => edits.push(next),
    });
    form.load(text);
    return { form, root, edits, done: () => { form.destroy(); root.remove(); } };
  }

  const linksOf = (root, id) => [...root.querySelectorAll(`.df-step[data-id="${id}"] .df-link`)]
    .map((row) => row.querySelector('select[data-edit="to"]').value);

  test('without draw, the form has no drawing, and the source is under it', () => {
    const root = document.createElement('div');
    document.body.append(root);
    const edits = [];
    const form = DiagramForm.create(root, { onEdit: (next) => edits.push(next) });
    form.load(Flowchart.starter());
    equal(root.querySelectorAll('.df-drawing').length, 0, 'drawing');
    equal(!!root.querySelector('.df-single #df-source'), true, 'source');
    root.querySelector('#df-step-A-next').click();
    equal(edits.length, 1, 'edits reported');
    form.redraw();
    form.destroy();
    root.remove();
  });

  test('the form lists each connection under the step it starts from', () => {
    const { root, done } = makeForm(lines(
      'flowchart TD',
      '    A[Start] --> B[Middle]',
      '    A --> C[End]',
      '    B --> C',
    ));
    equal(linksOf(root, 'A'), ['B', 'C'], 'from A');
    equal(linksOf(root, 'B'), ['C'], 'from B');
    equal(linksOf(root, 'C'), [], 'from C');
    equal(root.querySelectorAll('.df-other').length, 0, 'other connections');
    done();
  });

  test('"Connect to" adds a connection to the next step it does not go to yet', () => {
    const { form, root, edits, done } = makeForm(Flowchart.starter());
    root.querySelector('#df-step-A-connect').click();
    equal(form.model.connections.map((c) => [c.from, c.to]), [['A', 'B'], ['B', 'C'], ['A', 'C']]);
    equal(document.activeElement && document.activeElement.id, 'df-link-2-to', 'focus');
    equal(edits.length, 1, 'edits reported');
    // From the last step, it goes back to the first.
    root.querySelector('#df-step-C-connect').click();
    equal(form.model.connections[3], { from: 'C', to: 'A', label: '', line: 'solid', ends: 'arrow' });
    done();
  });

  test('changing where a connection goes, and its label, edits the text', () => {
    const { form, root, done } = makeForm(Flowchart.starter());
    const to = root.querySelector('#df-link-0-to');
    to.value = 'C';
    to.dispatchEvent(new Event('change', { bubbles: true }));
    const label = root.querySelector('#df-link-0-label');
    label.value = 'Yes';
    label.dispatchEvent(new Event('input', { bubbles: true }));
    equal(form.model.connections[0], { from: 'A', to: 'C', label: 'Yes', line: 'solid', ends: 'arrow' });
    equal(linksOf(root, 'A'), ['C'], 'shown under A');
    done();
  });

  test('connections from a group are listed after the steps', () => {
    const { root, done } = makeForm(lines(
      'flowchart TD',
      '    subgraph G [Checks]',
      '        A[One]',
      '    end',
      '    G --> B[Two]',
    ));
    const rows = root.querySelectorAll('.df-other .df-link');
    equal(rows.length, 1, 'rows');
    equal(rows[0].querySelector('select[data-edit="from"]').value, 'G', 'from');
    equal(rows[0].querySelector('select[data-edit="to"]').value, 'B', 'to');
    done();
  });

  test('undo and redo in the form report each text', () => {
    const { form, root, edits, done } = makeForm(Flowchart.starter());
    root.querySelector('#df-step-B-remove').click();
    const removed = form.text;
    form.undo();
    equal(form.text, Flowchart.starter(), 'undone');
    form.redo();
    equal(form.text, removed, 'redone');
    equal(edits, [removed, Flowchart.starter(), removed], 'edits reported');
    equal(form.canRedo, false, 'nothing to redo');
    // A change from elsewhere is shown, and not reported back.
    form.replace(Flowchart.starter());
    equal(edits.length, 3, 'replace is not an edit');
    equal(linksOf(root, 'A'), ['B'], 'form follows');
    done();
  });

  const failed = results.filter((result) => !result.ok);
  document.getElementById('log').textContent = results
    .map((result) => `${result.ok ? 'ok  ' : 'FAIL'} ${result.name}${result.ok ? '' : `\n${result.message}`}`)
    .join('\n');
  document.getElementById('result').textContent = failed.length
    ? `FAILED ${failed.length} of ${results.length}`
    : `PASSED ${results.length}`;
})();
