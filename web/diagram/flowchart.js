// Flowchart: reads a Mermaid flowchart into what the diagram form shows (steps, connections,
// title, description, direction) and writes the form's changes back into the text.
//
// Only what changes is rewritten. Each statement keeps its own text until an edit touches it,
// so comments, styles, classes, groups (subgraphs) and anything the form does not understand stay
// exactly as written. A statement that is touched is written again from what was read of it.
//
//   Flowchart.read(text)      -> the form's model: { problem, direction, title, description,
//                                steps, connections, groups, unknown }
//   Flowchart.edit(text, op)  -> { text, id? }   (op: see `apply` below)
//   Flowchart.SHAPES, Flowchart.LINES, Flowchart.ENDS: the choices the form offers
//
// A plain script (no module), so a test page opened from disk can load it too.
(() => {
  'use strict';

  // ---------------------------------------------------------------------------------------
  // What the form offers

  /** Shapes: Mermaid's name for it, what the form calls it, and its brackets (none: written
   *  as `id@{ shape: ... }`, Mermaid 11.3's way, which has many more). */
  const SHAPES = [
    { key: 'rect', name: 'Step', open: '[', close: ']' },
    { key: 'rounded', name: 'Rounded step', open: '(', close: ')' },
    { key: 'stadium', name: 'Start or end', open: '([', close: '])' },
    { key: 'diam', name: 'Decision', open: '{', close: '}' },
    { key: 'lean-r', name: 'Input or output', open: '[/', close: '/]' },
    { key: 'fr-rect', name: 'Subprocess', open: '[[', close: ']]' },
    { key: 'cyl', name: 'Database', open: '[(', close: ')]' },
    { key: 'doc', name: 'Document' },
    { key: 'hex', name: 'Preparation', open: '{{', close: '}}' },
    { key: 'circle', name: 'Circle', open: '((', close: '))' },
    { key: 'dbl-circ', name: 'Double circle', open: '(((', close: ')))' },
    { key: 'lean-l', name: 'Slanted the other way', open: '[\\', close: '\\]' },
    { key: 'trap-b', name: 'Trapezoid', open: '[/', close: '\\]' },
    { key: 'trap-t', name: 'Upside-down trapezoid', open: '[\\', close: '/]' },
    { key: 'odd', name: 'Flag', open: '>', close: ']' },
  ];

  /** The other names Mermaid accepts in `@{ shape: ... }` for the shapes above. */
  const SHAPE_ALIASES = {
    proc: 'rect', process: 'rect', rectangle: 'rect',
    event: 'rounded',
    terminal: 'stadium', pill: 'stadium',
    decision: 'diam', diamond: 'diam', question: 'diam',
    'in-out': 'lean-r', 'lean-right': 'lean-r',
    'out-in': 'lean-l', 'lean-left': 'lean-l',
    subprocess: 'fr-rect', subroutine: 'fr-rect', 'framed-rectangle': 'fr-rect',
    db: 'cyl', database: 'cyl', cylinder: 'cyl',
    document: 'doc',
    prepare: 'hex', hexagon: 'hex',
    circ: 'circle',
    'double-circle': 'dbl-circ',
    priority: 'trap-b', 'trapezoid-bottom': 'trap-b', trapezoid: 'trap-b',
    manual: 'trap-t', 'trapezoid-top': 'trap-t', 'inv-trapezoid': 'trap-t',
  };

  /** Bracket pairs, longest opening first, so `((` is not read as `(`. */
  const BRACKETS = [
    ['(((', [')))']], ['((', ['))']], ['([', ['])']], ['(', [')']],
    ['[[', [']]']], ['[(', [')]']], ['[/', ['/]', '\\]']], ['[\\', ['\\]', '/]']], ['[', [']']],
    ['{{', ['}}']], ['{', ['}']], ['>', [']']],
  ];

  const LINES = [
    { key: 'solid', name: 'Solid' },
    { key: 'dotted', name: 'Dotted' },
    { key: 'thick', name: 'Thick' },
    { key: 'invisible', name: 'Invisible' },
  ];

  /** Ends of a connection: the marks at its start (tail) and end (head). */
  const ENDS = [
    { key: 'arrow', name: 'Arrow', tail: '', head: '>' },
    { key: 'none', name: 'No arrow', tail: '', head: '' },
    { key: 'both', name: 'Arrows at both ends', tail: '<', head: '>' },
    { key: 'circle', name: 'Circle', tail: '', head: 'o' },
    { key: 'cross', name: 'Cross', tail: '', head: 'x' },
  ];

  const DIRECTIONS = [
    { key: 'TD', name: 'Top to bottom' },
    { key: 'LR', name: 'Left to right' },
    { key: 'BT', name: 'Bottom to top' },
    { key: 'RL', name: 'Right to left' },
  ];

  // ---------------------------------------------------------------------------------------
  // Reading

  const ID = /[\p{L}\p{N}_]+(?:[.\-][\p{L}\p{N}_]+)*/uy;
  const HEADER = /^(flowchart-elk|flowchart|graph)(?:\s+(TB|TD|BT|RL|LR|>|<|\^|v))?\s*$/i;

  /** The text, read into items: one per line, or per group of lines that belong together (a
   *  label in quotes across lines, an `accDescr { ... }` block, front matter). Each item has
   *  its statements, split at `;`. */
  function parse(text) {
    const newline = text.includes('\r\n') ? '\r\n' : '\n';
    const lines = text.split(/\r?\n/);
    const finalNewline = lines.length > 1 && lines[lines.length - 1] === '';
    if (finalNewline) lines.pop();
    const items = [];
    let index = 0;
    let headerSeen = false;
    // Front matter (`---` ... `---`) before anything else.
    if (lines[0] !== undefined && lines[0].trim() === '---') {
      let end = 1;
      while (end < lines.length && lines[end].trim() !== '---') end += 1;
      items.push(rawItem(lines.slice(0, end + 1), 'frontmatter'));
      index = end + 1;
    }
    let depth = 0;
    while (index < lines.length) {
      let end = index;
      let joined = lines[index];
      const trimmed = joined.trim();
      if (/^accDescr\s*\{/.test(trimmed) && !trimmed.includes('}')) {
        while (end + 1 < lines.length && !lines[end].includes('}')) {
          end += 1;
          joined += '\n' + lines[end];
        }
      } else {
        while (quoteOpen(joined) && end + 1 < lines.length) {
          end += 1;
          joined += '\n' + lines[end];
        }
      }
      const item = readItem(joined, depth, !headerSeen);
      if (item.statements.some((statement) => statement.kind === 'header')) headerSeen = true;
      for (const statement of item.statements) {
        if (statement.kind === 'subgraph') depth += 1;
        if (statement.kind === 'end') depth = Math.max(0, depth - 1);
      }
      items.push(item);
      index = end + 1;
    }
    return { items, newline, finalNewline };
  }

  function rawItem(lines, kind) {
    return {
      source: lines.join('\n'),
      indent: '',
      statements: [{ kind, source: lines.join('\n') }],
      semicolons: false,
      trailing: false,
      depth: 0,
    };
  }

  /** Whether a `"` is left open at the end (a label carried onto the next line). */
  function quoteOpen(text) {
    let open = false;
    for (const char of text) if (char === '"') open = !open;
    return open;
  }

  function readItem(source, depth, beforeHeader) {
    const indent = /^\s*/.exec(source)[0];
    const body = source.slice(indent.length);
    const item = { source, indent, statements: [], semicolons: false, trailing: false, depth };
    const trimmed = body.trim();
    if (trimmed === '' || trimmed.startsWith('%%')) {
      item.statements.push({ kind: trimmed === '' ? 'blank' : 'comment', source: body });
      return item;
    }
    if (/^accDescr\s*\{/.test(trimmed)) {
      const inner = trimmed.replace(/^accDescr\s*\{/, '').replace(/\}\s*$/, '');
      const value = inner.split('\n').map((line) => line.trim()).filter(Boolean).join('\n');
      item.statements.push({ kind: 'accDescr', source: body, value, block: true });
      return item;
    }
    const parts = splitStatements(body);
    item.semicolons = parts.length > 1;
    if (parts.length > 1 && parts[parts.length - 1].trim() === '') {
      parts.pop();
      item.trailing = true;
    }
    let header = beforeHeader;
    for (const part of parts) {
      const statement = readStatement(part.trim(), header);
      if (statement.kind === 'header') header = false;
      item.statements.push(statement);
    }
    return item;
  }

  /** Splits at `;` outside quotes, brackets and edge labels. */
  function splitStatements(text) {
    const parts = [];
    let depth = 0;
    let quoted = false;
    let piped = false;
    let start = 0;
    for (let at = 0; at < text.length; at += 1) {
      const char = text[at];
      if (char === '"') quoted = !quoted;
      if (quoted) continue;
      if ('[({'.includes(char)) depth += 1;
      else if ('])}'.includes(char)) depth = Math.max(0, depth - 1);
      else if (char === '|' && depth === 0) piped = !piped;
      else if (char === ';' && depth === 0 && !piped) {
        parts.push(text.slice(start, at));
        start = at + 1;
      }
    }
    parts.push(text.slice(start));
    return parts;
  }

  function readStatement(source, beforeHeader) {
    if (beforeHeader) {
      if (source.startsWith('%%')) return { kind: 'comment', source };
      const header = HEADER.exec(source);
      if (header) return { kind: 'header', source, keyword: header[1], direction: header[2] || '' };
      return { kind: 'notFlowchart', source, keyword: source.split(/\s/)[0] };
    }
    if (source === '') return { kind: 'blank', source };
    if (source.startsWith('%%')) return { kind: 'comment', source };
    let match;
    if ((match = /^accTitle\s*:\s*(.*)$/s.exec(source))) {
      return { kind: 'accTitle', source, value: match[1].trim() };
    }
    if ((match = /^accDescr\s*:\s*(.*)$/s.exec(source))) {
      return { kind: 'accDescr', source, value: match[1].trim(), block: false };
    }
    if ((match = /^subgraph\b\s*(.*)$/.exec(source))) return readSubgraph(source, match[1]);
    if (/^end$/.test(source)) return { kind: 'end', source };
    if ((match = /^(style|click)\s+(\S+)/.exec(source))) {
      return { kind: match[1], source, target: match[2] };
    }
    if ((match = /^class\s+(\S+)\s+(.+)$/.exec(source))) {
      return { kind: 'class', source, targets: match[1].split(','), rest: match[2] };
    }
    if ((match = /^linkStyle\s+(\S+)\s*(.*)$/.exec(source))) {
      const which = match[1] === 'default' ? null : match[1].split(',').map(Number);
      return { kind: 'linkStyle', source, which, rest: match[2] };
    }
    if (/^(classDef|direction)\b/.test(source)) return { kind: 'kept', source };
    const chain = readChain(source);
    if (chain) return chain;
    return { kind: 'unknown', source };
  }

  function readSubgraph(source, rest) {
    let id = '';
    let title = '';
    let match;
    if ((match = /^([^\s[\]"]+)\s*\[\s*(.*?)\s*\]$/.exec(rest))) {
      [, id, title] = match;
    } else if ((match = /^"(.*)"$/.exec(rest))) {
      title = match[1];
    } else if (/^\S+$/.test(rest)) {
      id = rest;
      title = rest;
    } else {
      title = rest;
    }
    return { kind: 'subgraph', source, id, title: decodeLabel(unquote(title).text) };
  }

  /** A statement of steps and connections: `A[Text] --> B & C -->|Yes| D`. */
  function readChain(source) {
    const reader = { text: source, at: 0 };
    const groups = [];
    const links = [];
    const first = readGroup(reader);
    if (!first) return null;
    groups.push(first);
    for (;;) {
      skipSpace(reader);
      if (reader.at >= source.length) break;
      const link = readLink(reader);
      if (!link) return null;
      skipSpace(reader);
      const group = readGroup(reader);
      if (!group) return null;
      links.push(link);
      groups.push(group);
    }
    return { kind: 'chain', source, groups, links };
  }

  function skipSpace(reader) {
    while (reader.at < reader.text.length && /\s/.test(reader.text[reader.at])) reader.at += 1;
  }

  function readGroup(reader) {
    const group = [];
    for (;;) {
      skipSpace(reader);
      const ref = readRef(reader);
      if (!ref) return null;
      group.push(ref);
      const save = reader.at;
      skipSpace(reader);
      if (reader.text[reader.at] === '&') {
        reader.at += 1;
        continue;
      }
      reader.at = save;
      return group;
    }
  }

  /** A step's id, with its shape and text if this is where they are given. */
  function readRef(reader) {
    ID.lastIndex = reader.at;
    const id = ID.exec(reader.text);
    if (!id) return null;
    reader.at = ID.lastIndex;
    const ref = { id: id[0] };
    const rest = reader.text.slice(reader.at);
    if (rest.startsWith('@{')) {
      const close = closingBrace(reader.text, reader.at + 1);
      if (close < 0) return null;
      ref.props = reader.text.slice(reader.at + 2, close).trim();
      reader.at = close + 1;
      const shape = prop(ref.props, 'shape');
      const label = prop(ref.props, 'label');
      ref.shape = shape ? SHAPE_ALIASES[shape] || shape : 'rect';
      if (label !== null) Object.assign(ref, labelOf(label));
    } else {
      for (const [open, closes] of BRACKETS) {
        if (!rest.startsWith(open)) continue;
        const inside = readBracketText(reader.text, reader.at + open.length, closes);
        if (!inside) continue;
        ref.open = open;
        ref.close = inside.close;
        ref.shape = shapeOfBrackets(open, inside.close);
        Object.assign(ref, labelOf(inside.text));
        reader.at = inside.end;
        break;
      }
    }
    const kind = /^:::([\w-]+)/.exec(reader.text.slice(reader.at));
    if (kind) {
      ref.className = kind[1];
      reader.at += kind[0].length;
    }
    return ref;
  }

  function closingBrace(text, open) {
    let quoted = false;
    for (let at = open + 1; at < text.length; at += 1) {
      if (text[at] === '"') quoted = !quoted;
      else if (!quoted && text[at] === '}') return at;
    }
    return -1;
  }

  /** A property of `@{ ... }`: `shape: doc`, `label: "Text"`. */
  function prop(props, name) {
    const match = new RegExp(`(?:^|,)\\s*${name}\\s*:\\s*("(?:[^"]*)"|[^,]*)`).exec(props);
    return match ? match[1].trim() : null;
  }

  function readBracketText(text, start, closes) {
    if (text[start] === '"') {
      const quote = text.indexOf('"', start + 1);
      if (quote < 0) return null;
      for (const close of closes) {
        if (text.startsWith(close, quote + 1)) {
          return { text: text.slice(start, quote + 1), close, end: quote + 1 + close.length };
        }
      }
      return null;
    }
    let best = null;
    for (const close of closes) {
      const at = text.indexOf(close, start);
      if (at >= 0 && (!best || at < best.at)) best = { at, close };
    }
    if (!best) return null;
    return { text: text.slice(start, best.at), close: best.close, end: best.at + best.close.length };
  }

  function shapeOfBrackets(open, close) {
    const shape = SHAPES.find((shape) => shape.open === open && shape.close === close);
    return shape ? shape.key : 'rect';
  }

  /** A label as written (maybe in quotes, maybe a Markdown string) and as the form shows it. */
  function labelOf(written) {
    const { text, quoted, markdown } = unquote(written.trim());
    return { label: decodeLabel(text), quoted, markdown };
  }

  function unquote(text) {
    if (text.length >= 2 && text.startsWith('"') && text.endsWith('"')) {
      const inner = text.slice(1, -1);
      if (inner.length >= 2 && inner.startsWith('`') && inner.endsWith('`')) {
        return { text: inner.slice(1, -1), quoted: true, markdown: true };
      }
      return { text: inner, quoted: true, markdown: false };
    }
    return { text, quoted: false, markdown: false };
  }

  const ENTITIES = { quot: '"', amp: '&', lt: '<', gt: '>', nbsp: '\u00a0' };

  function decodeLabel(text) {
    return text.replace(/#(\w+);/g, (whole, name) => {
      if (/^\d+$/.test(name)) return String.fromCodePoint(Number(name));
      return ENTITIES[name] ?? whole;
    });
  }

  /** A connection's line, and its label if it has one. */
  function readLink(reader) {
    const text = reader.text;
    const link = { tail: '', head: '', line: 'solid', length: 1, label: null };
    let rest = text.slice(reader.at);
    const named = /^([\p{L}\p{N}_]+)@(?=[<ox=.~-])/u.exec(rest);
    if (named) {
      link.id = named[1];
      reader.at += named[0].length;
      rest = text.slice(reader.at);
    }
    // Text in the line itself: `-- text -->`, `-. text .->`, `== text ==>`.
    const inline = /^(<)?(--|-\.|==)(?![-.=>ox])\s*/.exec(rest);
    if (inline) {
      const after = rest.slice(inline[0].length);
      const ends = {
        '--': /\s*(-{2,})([>ox])|\s*(-{3,})()/,
        '-.': /\s*(\.+-)([>ox]?)/,
        '==': /\s*(={2,})([>ox])|\s*(={3,})()/,
      }[inline[2]];
      const end = ends.exec(after);
      if (!end || end.index === 0) return null;
      link.tail = inline[1] || '';
      link.line = { '--': 'solid', '-.': 'dotted', '==': 'thick' }[inline[2]];
      const core = end[1] || end[3];
      link.head = end[2] || end[4] || '';
      link.length = link.line === 'dotted'
        ? core.length - 1
        : link.head ? core.length - 1 : core.length - 2;
      Object.assign(link, linkLabel(after.slice(0, end.index)));
      reader.at += inline[0].length + end.index + end[0].length;
      return link;
    }
    const arrow = /^(<|[ox](?=[-=.]))?(-{2,}|-\.+-|={2,}|~{3,})([>ox](?![\p{L}\p{N}_])|>)?/u.exec(rest);
    if (!arrow) return null;
    const [whole, tail = '', core, head = ''] = arrow;
    if (core.startsWith('~')) {
      link.line = 'invisible';
      link.length = core.length - 2;
    } else if (core.includes('.')) {
      link.line = 'dotted';
      link.length = core.length - 2;
    } else {
      link.line = core[0] === '=' ? 'thick' : 'solid';
      if (!head && core.length < 3) return null;
      link.length = head ? core.length - 1 : core.length - 2;
    }
    link.tail = tail;
    link.head = head;
    reader.at += whole.length;
    // A label after the line: `-->|Yes|`.
    const piped = /^\s*\|((?:"[^"]*"|[^|])*)\|/.exec(text.slice(reader.at));
    if (piped) {
      Object.assign(link, linkLabel(piped[1]));
      reader.at += piped[0].length;
    }
    return link;
  }

  function linkLabel(written) {
    const { label, quoted, markdown } = labelOf(written);
    return { label, quoted, markdown };
  }

  // ---------------------------------------------------------------------------------------
  // The model: what the form shows

  /** Every connection, in Mermaid's order (the order `linkStyle` counts in), with where it is. */
  function connectionsOf(doc) {
    const found = [];
    doc.items.forEach((item, itemIndex) => {
      item.statements.forEach((statement, statementIndex) => {
        if (statement.kind !== 'chain') return;
        statement.links.forEach((link, linkIndex) => {
          for (const from of statement.groups[linkIndex]) {
            for (const to of statement.groups[linkIndex + 1]) {
              found.push({ item, itemIndex, statement, statementIndex, link, linkIndex, from, to });
            }
          }
        });
      });
    });
    return found;
  }

  /** Every place a step's id is written in steps and connections, in order. */
  function refsOf(doc, id) {
    const found = [];
    for (const item of doc.items) {
      for (const statement of item.statements) {
        if (statement.kind !== 'chain') continue;
        for (const group of statement.groups) {
          for (const ref of group) if (ref.id === id) found.push({ item, statement, group, ref });
        }
      }
    }
    return found;
  }

  function hasDefinition(ref) {
    return ref.open !== undefined || ref.props !== undefined;
  }

  function read(text) {
    const doc = parse(text);
    return model(doc);
  }

  function model(doc) {
    const result = {
      problem: null,
      kind: 'flowchart',
      direction: 'TD',
      title: '',
      description: '',
      steps: [],
      connections: [],
      groups: [],
      unknown: [],
    };
    const header = findStatement(doc, 'header');
    if (!header) {
      const other = findStatement(doc, 'notFlowchart');
      result.problem = other ? 'other' : 'empty';
      if (other) result.kind = other.statement.keyword;
      return result;
    }
    result.direction = directionKey(header.statement.direction);
    const title = findStatement(doc, 'accTitle');
    if (title) result.title = title.statement.value;
    const description = findStatement(doc, 'accDescr');
    if (description) result.description = description.statement.value;
    const edgeIds = new Set();
    for (const { link } of connectionsOf(doc)) if (link.id) edgeIds.add(link.id);
    const steps = new Map();
    const groupIds = new Set();
    const groupStack = [];
    let line = 1;
    for (const item of doc.items) {
      for (const statement of item.statements) {
        if (statement.kind === 'subgraph') {
          const group = { id: statement.id, title: statement.title };
          if (group.id) groupIds.add(group.id);
          result.groups.push(group);
          groupStack.push(group);
        } else if (statement.kind === 'end') {
          groupStack.pop();
        } else if (statement.kind === 'unknown') {
          result.unknown.push({ line, text: statement.source });
        } else if (statement.kind === 'chain') {
          for (const group of statement.groups) {
            for (const ref of group) {
              if (edgeIds.has(ref.id) && ref.props !== undefined && !statement.links.length) continue;
              let step = steps.get(ref.id);
              if (!step) {
                step = { id: ref.id, label: null, shape: 'rect', group: null };
                steps.set(ref.id, step);
              }
              if (!step.group && groupStack.length) step.group = groupStack[groupStack.length - 1].title;
              if (ref.label !== undefined) step.label = ref.label;
              if (hasDefinition(ref)) step.shape = ref.shape;
            }
          }
        }
      }
      line += item.source.split('\n').length;
    }
    for (const step of steps.values()) {
      if (groupIds.has(step.id)) continue;
      result.steps.push({
        id: step.id,
        label: step.label ?? step.id,
        shape: step.shape,
        group: step.group,
      });
    }
    result.connections = connectionsOf(doc).map(({ link, from, to }) => ({
      from: from.id,
      to: to.id,
      label: link.label ?? '',
      line: link.line,
      ends: endsKey(link),
    }));
    return result;
  }

  function findStatement(doc, kind) {
    for (const item of doc.items) {
      for (const statement of item.statements) {
        if (statement.kind === kind) return { item, statement };
      }
    }
    return null;
  }

  function directionKey(direction) {
    return { TB: 'TD', TD: 'TD', '': 'TD', v: 'TD', BT: 'BT', '^': 'BT', LR: 'LR', '>': 'LR', RL: 'RL', '<': 'RL' }[
      direction.toUpperCase() === 'V' ? 'v' : direction.toUpperCase()
    ] ?? 'TD';
  }

  function endsKey(link) {
    const ends = ENDS.find((ends) => ends.tail === link.tail && ends.head === link.head);
    return ends ? ends.key : `other:${link.tail}${link.head}`;
  }

  // ---------------------------------------------------------------------------------------
  // Writing

  function write(doc) {
    const text = doc.items.map(writeItem).join('\n');
    const lines = text === '' ? [] : text.split('\n');
    return lines.join(doc.newline) + (doc.finalNewline ? doc.newline : '');
  }

  function writeItem(item) {
    if (!item.dirty) return item.source;
    if (item.semicolons) {
      const statements = item.statements.map((statement) => oneLine(writeStatement(statement)));
      return item.indent + statements.join('; ') + (item.trailing ? ';' : '');
    }
    // A rewritten statement of several lines (an accDescr block) has the indent on each; one
    // kept as written has its own.
    return item.statements
      .map((statement) => {
        const text = writeStatement(statement);
        if (!statement.dirty) return item.indent + text;
        return text.split('\n').map((line) => item.indent + line).join('\n');
      })
      .join('\n');
  }

  function writeStatement(statement) {
    if (!statement.dirty) return statement.source;
    switch (statement.kind) {
      case 'header':
        return statement.direction ? `${statement.keyword} ${statement.direction}` : statement.keyword;
      case 'accTitle':
        return `accTitle: ${oneLine(statement.value)}`;
      case 'accDescr':
        if (!statement.value.includes('\n')) return `accDescr: ${statement.value}`;
        return `accDescr {\n${statement.value.split('\n').map((line) => `    ${line}`).join('\n')}\n}`;
      case 'class':
        return `class ${statement.targets.join(',')} ${statement.rest}`;
      case 'linkStyle':
        return `linkStyle ${statement.which.join(',')} ${statement.rest}`.trimEnd();
      case 'chain':
        return writeChain(statement);
      default:
        return statement.source;
    }
  }

  function writeChain(statement) {
    let text = statement.groups[0].map(writeRef).join(' & ');
    statement.links.forEach((link, index) => {
      text += ` ${writeLink(link)} ${statement.groups[index + 1].map(writeRef).join(' & ')}`;
    });
    return text;
  }

  function writeRef(ref) {
    let text = ref.id;
    if (ref.props !== undefined) {
      text += `@{ ${ref.props} }`;
    } else if (ref.open !== undefined) {
      text += ref.open + writeLabel(ref, ref.close) + ref.close;
    }
    if (ref.className) text += `:::${ref.className}`;
    return text;
  }

  /** A label, in quotes unless it is plain words that cannot be read as anything else. */
  function writeLabel(owner, close = '|') {
    const label = oneLine(owner.label ?? '');
    if (owner.markdown) return `"\`${label.replace(/"/g, '#quot;')}\`"`;
    const plain = /^[\p{L}\p{N}][\p{L}\p{N} ,.'?!:_]*$/u.test(label) && !label.endsWith(' ');
    if (plain && !owner.quoted && !label.includes(close)) return label;
    return `"${label.replace(/"/g, '#quot;')}"`;
  }

  function oneLine(text) {
    return text.replace(/\r?\n/g, ' ');
  }

  function writeLink(link) {
    let core;
    const extra = Math.max(1, link.length);
    switch (link.line) {
      case 'dotted':
        core = `-${'.'.repeat(extra)}-`;
        break;
      case 'thick':
        core = '='.repeat(link.head ? extra + 1 : extra + 2);
        break;
      case 'invisible':
        core = '~'.repeat(extra + 2);
        break;
      default:
        core = '-'.repeat(link.head ? extra + 1 : extra + 2);
    }
    const ends = link.line === 'invisible' ? '' : link.tail;
    const head = link.line === 'invisible' ? '' : link.head;
    let text = `${link.id ? `${link.id}@` : ''}${ends}${core}${head}`;
    if (link.label && link.line !== 'invisible') text += `|${writeLabel(link)}|`;
    return text;
  }

  // ---------------------------------------------------------------------------------------
  // Edits

  /**
   * Applies one of the form's edits to the text:
   *   { type: 'direction', value }            TD, LR, BT or RL
   *   { type: 'title', value }                 accTitle; empty removes it
   *   { type: 'description', value }           accDescr; empty removes it
   *   { type: 'label', id, value }             a step's text
   *   { type: 'shape', id, value }             a step's shape (a SHAPES key)
   *   { type: 'addStep', label, shape, from }  a new step, connected from `from` if given
   *   { type: 'removeStep', id }               the step and its connections
   *   { type: 'addConnection', from, to, label, line, ends }
   *   { type: 'connection', index, from, to, label, line, ends }   (any of them)
   *   { type: 'removeConnection', index }
   * Returns { text } and, for addStep, the new step's `id`.
   */
  function edit(text, op) {
    const doc = parse(text);
    if (!findStatement(doc, 'header')) {
      throw new Error('Only a flowchart can be edited in the form.');
    }
    const result = apply(doc, op) || {};
    return { ...result, text: write(doc) };
  }

  function apply(doc, op) {
    switch (op.type) {
      case 'direction':
        return setDirection(doc, op.value);
      case 'title':
        return setAccessible(doc, 'accTitle', op.value);
      case 'description':
        return setAccessible(doc, 'accDescr', op.value);
      case 'label':
        return setLabel(doc, op.id, op.value);
      case 'shape':
        return setShape(doc, op.id, op.value);
      case 'addStep':
        return addStep(doc, op);
      case 'removeStep':
        return removeStep(doc, op.id);
      case 'addConnection':
        return addConnection(doc, op);
      case 'connection':
        return changeConnection(doc, op);
      case 'removeConnection':
        return removeConnection(doc, op.index);
      default:
        throw new Error(`Unknown edit: ${op.type}`);
    }
  }

  function touch(item, statement) {
    item.dirty = true;
    if (statement) statement.dirty = true;
  }

  function setDirection(doc, value) {
    const { item, statement } = findStatement(doc, 'header');
    if (directionKey(statement.direction) === value && statement.direction) return;
    // TB and TD are the same; keep whichever was written.
    statement.direction = value === 'TD' && statement.direction.toUpperCase() === 'TB'
      ? statement.direction
      : value;
    touch(item, statement);
  }

  function setAccessible(doc, kind, value) {
    value = kind === 'accTitle' ? oneLine(value).trim() : value.replace(/\r\n/g, '\n').trim();
    const found = findStatement(doc, kind);
    if (found) {
      const { item, statement } = found;
      if (value === '') {
        removeStatement(doc, item, statement);
        return;
      }
      if (statement.value === value) return;
      statement.value = value;
      if (statement.block && !value.includes('\n')) statement.block = false;
      touch(item, statement);
      return;
    }
    if (value === '') return;
    // After the header, and a description after the title.
    const after = (kind === 'accDescr' && findStatement(doc, 'accTitle')) || findStatement(doc, 'header');
    const at = doc.items.indexOf(after.item) + 1;
    const statement = { kind, value, dirty: true, block: value.includes('\n') };
    doc.items.splice(at, 0, newItem(doc, [statement]));
  }

  function newItem(doc, statements) {
    return {
      source: '',
      indent: statementIndent(doc),
      statements,
      semicolons: false,
      trailing: false,
      depth: 0,
      dirty: true,
    };
  }

  /** The indent of the text's top-level statements, for new ones. */
  function statementIndent(doc) {
    for (const item of doc.items) {
      if (item.depth !== 0 || item.dirty) continue;
      const kinds = item.statements.map((statement) => statement.kind);
      if (kinds.some((kind) => ['chain', 'accTitle', 'accDescr', 'subgraph', 'kept'].includes(kind))) {
        return item.indent;
      }
    }
    return '    ';
  }

  function removeStatement(doc, item, statement) {
    item.statements.splice(item.statements.indexOf(statement), 1);
    touch(item);
    if (item.statements.length === 0) doc.items.splice(doc.items.indexOf(item), 1);
  }

  /** The place that decides a step's text and shape: the last one that gives them. */
  function definingRef(doc, id) {
    const refs = refsOf(doc, id);
    if (refs.length === 0) throw new Error(`There is no step ${id}.`);
    const defining = refs.filter(({ ref }) => hasDefinition(ref));
    return defining.length ? defining[defining.length - 1] : refs[0];
  }

  function setLabel(doc, id, value) {
    const { item, statement, ref } = definingRef(doc, id);
    if (ref.props !== undefined) {
      ref.label = value;
      ref.props = setProp(ref.props, 'label', `"${oneLine(value).replace(/"/g, '#quot;')}"`);
    } else {
      if (ref.open === undefined) {
        ref.open = '[';
        ref.close = ']';
        ref.shape = 'rect';
      }
      ref.label = value;
    }
    touch(item, statement);
  }

  function setShape(doc, id, value) {
    const { item, statement, ref } = definingRef(doc, id);
    const shape = SHAPES.find((shape) => shape.key === value);
    const label = ref.label ?? id;
    if (ref.props !== undefined) {
      ref.props = setProp(ref.props, 'shape', value);
      if (ref.label === undefined) ref.props = setProp(ref.props, 'label', `"${label.replace(/"/g, '#quot;')}"`);
    } else if (shape && shape.open) {
      ref.open = shape.open;
      ref.close = shape.close;
      ref.label = label;
    } else {
      // Only `@{ shape: ... }` has it.
      delete ref.open;
      delete ref.close;
      ref.props = `shape: ${value}, label: "${oneLine(label).replace(/"/g, '#quot;')}"`;
      ref.label = label;
    }
    ref.shape = value;
    touch(item, statement);
  }

  function setProp(props, name, value) {
    const pattern = new RegExp(`((?:^|,)\\s*${name}\\s*:\\s*)("(?:[^"]*)"|[^,]*)`);
    if (pattern.test(props)) return props.replace(pattern, (whole, before) => `${before}${value}`);
    return props.trim() === '' ? `${name}: ${value}` : `${props.trim()}, ${name}: ${value}`;
  }

  /** A new id: A to Z, then A1, B1 and so on, skipping any in use. */
  function newId(doc) {
    const used = new Set();
    for (const item of doc.items) {
      for (const statement of item.statements) {
        if (statement.kind === 'chain') {
          for (const group of statement.groups) for (const ref of group) used.add(ref.id.toLowerCase());
          for (const link of statement.links) if (link.id) used.add(link.id.toLowerCase());
        }
        if (statement.kind === 'subgraph' && statement.id) used.add(statement.id.toLowerCase());
      }
    }
    for (let round = 0; ; round += 1) {
      for (let letter = 0; letter < 26; letter += 1) {
        const id = String.fromCharCode(65 + letter) + (round ? String(round) : '');
        if (!used.has(id.toLowerCase())) return id;
      }
    }
  }

  function makeRef(id, label, shape = 'rect') {
    const known = SHAPES.find((each) => each.key === shape) || SHAPES[0];
    if (!known.open) {
      return { id, label, shape, props: `shape: ${shape}, label: "${oneLine(label).replace(/"/g, '#quot;')}"` };
    }
    return { id, label, shape, open: known.open, close: known.close };
  }

  function makeLink({ label = '', line = 'solid', ends = 'arrow' } = {}) {
    const link = { tail: '', head: '>', line, length: 1, label: label || null };
    setEnds(link, ends);
    return link;
  }

  function setEnds(link, key) {
    const ends = ENDS.find((each) => each.key === key);
    if (!ends) return;
    link.tail = ends.tail;
    link.head = ends.head;
  }

  /** New statements go at the end, where they are outside any group and their connections come
   *  last in Mermaid's count (so `linkStyle` numbers stay right). */
  function append(doc, statement) {
    statement.dirty = true;
    doc.items.push(newItem(doc, [statement]));
  }

  function addStep(doc, { label = 'New step', shape = 'rect', from } = {}) {
    const id = newId(doc);
    const ref = makeRef(id, label, shape);
    if (from) {
      append(doc, { kind: 'chain', groups: [[{ id: from }], [ref]], links: [makeLink()] });
    } else {
      append(doc, { kind: 'chain', groups: [[ref]], links: [] });
    }
    return { id };
  }

  function addConnection(doc, { from, to, label, line, ends }) {
    append(doc, { kind: 'chain', groups: [[{ id: from }], [{ id: to }]], links: [makeLink({ label, line, ends })] });
  }

  /** Rewrites a statement with several connections (`A --> B --> C`, `A & B --> C`) as one per
   *  connection, in the same order, so one of them can change alone. Each step's text and shape
   *  stay where they were given. */
  function separate(doc, found) {
    const { item, statement } = found;
    const simple = statement.groups.length === 2
      && statement.groups[0].length === 1
      && statement.groups[1].length === 1;
    if (simple) return;
    const used = new Set();
    const take = (ref) => {
      if (used.has(ref)) return { id: ref.id };
      used.add(ref);
      return ref;
    };
    const separated = [];
    statement.links.forEach((link, index) => {
      for (const from of statement.groups[index]) {
        for (const to of statement.groups[index + 1]) {
          separated.push({
            kind: 'chain',
            groups: [[take(from)], [take(to)]],
            links: [{ ...link }],
            dirty: true,
          });
        }
      }
    });
    const at = item.statements.indexOf(statement);
    item.statements.splice(at, 1, ...separated);
    touch(item);
  }

  function connectionAt(doc, index) {
    const found = connectionsOf(doc)[index];
    if (!found) throw new Error(`There is no connection ${index + 1}.`);
    return found;
  }

  /** The connection, as a statement of its own. */
  function single(doc, index) {
    separate(doc, connectionAt(doc, index));
    return connectionAt(doc, index);
  }

  function changeConnection(doc, op) {
    const found = single(doc, op.index);
    const { item, statement, link } = found;
    if (op.label !== undefined) {
      link.label = op.label || null;
      if (!op.label) link.quoted = link.markdown = false;
    }
    if (op.line !== undefined) link.line = op.line;
    if (op.ends !== undefined) setEnds(link, op.ends);
    for (const [end, group] of [['from', 0], ['to', 1]]) {
      const id = op[end];
      if (id === undefined || id === statement.groups[group][0].id) continue;
      const old = statement.groups[group][0];
      // The step's text and shape stay, on a line of their own.
      if (hasDefinition(old) || old.className) {
        const at = item.statements.indexOf(statement);
        item.statements.splice(at, 0, { kind: 'chain', groups: [[old]], links: [], dirty: true });
      }
      statement.groups[group][0] = { id };
    }
    touch(item, statement);
  }

  function removeConnection(doc, index) {
    const found = single(doc, index);
    const { item, statement } = found;
    // Its steps stay: where their text is given, or where nothing else names them.
    const kept = [];
    for (const group of statement.groups) {
      const ref = group[0];
      const elsewhere = refsOf(doc, ref.id).some((place) => place.statement !== statement);
      if (hasDefinition(ref) || ref.className || !elsewhere) {
        kept.push({ kind: 'chain', groups: [[ref]], links: [], dirty: true });
      }
    }
    const at = item.statements.indexOf(statement);
    item.statements.splice(at, 1, ...kept);
    touch(item);
    if (item.statements.length === 0) doc.items.splice(doc.items.indexOf(item), 1);
    renumberLinkStyles(doc, index);
  }

  /** `linkStyle` counts connections: one is gone. */
  function renumberLinkStyles(doc, removed) {
    for (const item of [...doc.items]) {
      for (const statement of [...item.statements]) {
        if (statement.kind !== 'linkStyle' || !statement.which) continue;
        const which = statement.which
          .filter((number) => number !== removed)
          .map((number) => (number > removed ? number - 1 : number));
        if (which.join(',') === statement.which.join(',')) continue;
        if (which.length === 0) {
          removeStatement(doc, item, statement);
        } else {
          statement.which = which;
          touch(item, statement);
        }
      }
    }
  }

  function removeStep(doc, id) {
    // Its connections first, last to first so the numbers stay right.
    const connections = connectionsOf(doc);
    for (let index = connections.length - 1; index >= 0; index -= 1) {
      const { from, to } = connections[index];
      if (from.id === id || to.id === id) removeConnection(doc, index);
    }
    // Then wherever else it is named.
    for (const item of [...doc.items]) {
      for (const statement of [...item.statements]) {
        if (statement.kind === 'chain') {
          const groups = statement.groups.map((group) => group.filter((ref) => ref.id !== id));
          if (groups.every((group, index) => group.length === statement.groups[index].length)) continue;
          if (groups.some((group) => group.length === 0)) {
            removeStatement(doc, item, statement);
          } else {
            statement.groups = groups;
            touch(item, statement);
          }
        } else if ((statement.kind === 'style' || statement.kind === 'click') && statement.target === id) {
          removeStatement(doc, item, statement);
        } else if (statement.kind === 'class' && statement.targets.includes(id)) {
          statement.targets = statement.targets.filter((target) => target !== id);
          if (statement.targets.length === 0) removeStatement(doc, item, statement);
          else touch(item, statement);
        }
      }
    }
  }

  /** A first flowchart for an empty page. */
  function starter() {
    return [
      'flowchart TD',
      '    accTitle: A new flowchart',
      '    A([Start]) --> B[First step]',
      '    B --> C([End])',
      '',
    ].join('\n');
  }

  globalThis.Flowchart = {
    SHAPES,
    LINES,
    ENDS,
    DIRECTIONS,
    read,
    edit,
    starter,
  };
})();
