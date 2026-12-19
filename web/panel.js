// Cucumber panel page. The plugin (Rust) owns the data; this page draws the feature tree and
// reports clicks: a row or step opens the editor at its line, the ▶ button runs a scenario or
// feature. Everything from the feature files is put on the page with textContent, never innerHTML.
(function () {
  'use strict';

  const api = window.openidea;
  const treeEl = document.getElementById('tree');
  const statusEl = document.getElementById('status');
  const noticeEl = document.getElementById('notice');
  const refreshBtn = document.getElementById('refresh');

  const collapsedFeatures = new Set();
  let tree = null;
  let gotTree = false;
  let readyTimer = 0;
  let readyTries = 0;

  function send(message) {
    if (!api) return;
    try {
      api.postMessage(JSON.stringify(message));
    } catch (err) {
      console.error(err);
    }
  }

  function el(tag, cls, text) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  // The plugin may not be listening yet when the view opens (activation is on a .feature file),
  // so ask again until the tree arrives. Stop after a while: no project means no tree at all.
  function askForTree() {
    send({ type: 'ready' });
    if (readyTimer) return;
    readyTimer = setInterval(() => {
      readyTries += 1;
      if (gotTree || readyTries > 20) {
        clearInterval(readyTimer);
        readyTimer = 0;
        return;
      }
      send({ type: 'ready' });
    }, 700);
  }

  function showNotice(text) {
    treeEl.replaceChildren();
    statusEl.textContent = '';
    noticeEl.textContent = text;
    noticeEl.hidden = false;
  }

  function showTree(data) {
    tree = data;
    noticeEl.hidden = true;
    statusEl.textContent = data.status || '';
    const scroll = window.scrollY;
    treeEl.replaceChildren(...data.features.map(featureNode));
    window.scrollTo(0, scroll);
  }

  function rowEl(kind, path, line) {
    const row = el('div', 'row ' + kind + '-row');
    row.tabIndex = 0;
    row.setAttribute('role', 'treeitem');
    row.dataset.kind = kind;
    row.dataset.path = path;
    if (line !== undefined) row.dataset.line = String(line);
    return row;
  }

  function actionButton(action, icon, title) {
    const b = el('button', 'act' + (action === 'run' ? ' run' : ''), icon);
    b.type = 'button';
    b.dataset.act = action;
    b.title = title;
    b.setAttribute('aria-label', title);
    return b;
  }

  // Run / open buttons, grouped so the row can fade them until hover.
  function withActs(...buttons) {
    const acts = el('span', 'acts');
    acts.append(...buttons);
    return acts;
  }

  function gotoChip(line) {
    return el('span', 'goto', '→ :' + (line + 1));
  }

  function kwClass(keyword) {
    return ['Given', 'When', 'Then', 'And', 'But'].includes(keyword) ? keyword : 'other';
  }

  // Quoted parameters ("standard_user") are highlighted; the rest is plain text.
  function appendStepText(parent, text) {
    text.split(/("[^"]*")/).forEach(part => {
      if (!part) return;
      if (/^"[^"]*"$/.test(part)) parent.append(el('span', 'q', part));
      else parent.append(document.createTextNode(part));
    });
  }

  function stepRow(step, path) {
    const row = rowEl('step', path, step.line);
    row.title = step.keyword + ' ' + step.text;
    row.append(el('span', 'kw ' + kwClass(step.keyword), step.keyword));
    const text = el('span', 'text');
    appendStepText(text, step.text);
    row.append(text, gotoChip(step.line));
    return row;
  }

  function featureNode(feature) {
    const node = el('div', 'node');
    const open = !collapsedFeatures.has(feature.path);
    const row = rowEl('feature', feature.path, feature.line);
    row.title = feature.file;
    row.append(
      el('span', 'toggle', open ? '▾' : '▸'),
      el('span', 'name', feature.name),
      el('span', 'file', feature.file),
      withActs(actionButton('run', '▶', 'Feature’ı çalıştır'), actionButton('open', '↗', 'Feature’ı editörde aç')),
    );
    row.setAttribute('aria-expanded', String(open));
    node.append(row);

    if (open) {
      const children = el('div', 'children');
      if (feature.background) {
        const bg = rowEl('background', feature.path, feature.background.line);
        bg.append(el('span', 'toggle', ''), el('span', 'name', 'Background'), gotoChip(feature.background.line));
        const group = el('div', 'node');
        group.append(bg);
        const steps = el('div', 'children');
        feature.background.steps.forEach(s => steps.append(stepRow(s, feature.path)));
        group.append(steps);
        children.append(group);
      }
      feature.scenarios.forEach(sc => children.append(scenarioNode(sc, feature.path)));
      node.append(children);
    }
    return node;
  }

  function scenarioNode(scenario, path) {
    const node = el('div', 'node');
    const row = rowEl('scenario', path, scenario.line);
    row.title = scenario.keyword + ': ' + scenario.name;
    row.append(
      el('span', 'kwlabel', scenario.keyword + ':'),
      el('span', 'name', scenario.name),
      el('span', 'count', scenario.steps.length + ' adım'),
      withActs(actionButton('run', '▶', 'Senaryoyu çalıştır'), actionButton('open', '↗', 'Editörde aç')),
    );
    node.append(row);
    const steps = el('div', 'children');
    scenario.steps.forEach(s => steps.append(stepRow(s, path)));
    node.append(steps);
    return node;
  }

  // One listener for the whole tree: rows and steps open their line, the ▶ / ↗ buttons act,
  // the arrow collapses a feature.
  treeEl.addEventListener('click', event => {
    const button = event.target.closest('.act');
    if (button) {
      event.stopPropagation();
      const row = button.closest('.row');
      const line = row.dataset.line === undefined ? undefined : Number(row.dataset.line);
      if (button.dataset.act === 'open') {
        send({ type: 'open', path: row.dataset.path, line: line });
      } else if (row.dataset.kind === 'feature') {
        send({ type: 'run', path: row.dataset.path });
      } else {
        send({ type: 'run', path: row.dataset.path, line: line });
      }
      return;
    }
    const row = event.target.closest('.row');
    if (!row) return;
    if (row.dataset.kind === 'feature' && event.target.closest('.toggle')) {
      const path = row.dataset.path;
      if (collapsedFeatures.has(path)) collapsedFeatures.delete(path);
      else collapsedFeatures.add(path);
      if (tree) showTree(tree);
      return;
    }
    if (row.dataset.line !== undefined) {
      send({ type: 'open', path: row.dataset.path, line: Number(row.dataset.line) });
    }
  });

  treeEl.addEventListener('keydown', event => {
    if (event.key === 'Enter' && event.target.classList && event.target.classList.contains('row')) {
      event.preventDefault();
      event.target.click();
    }
  });

  refreshBtn.addEventListener('click', () => send({ type: 'refresh' }));

  if (api) {
    api.onMessage(text => {
      let message;
      try {
        message = JSON.parse(text);
      } catch (err) {
        return;
      }
      if (message.type === 'tree') {
        gotTree = true;
        showTree(message);
      } else if (message.type === 'notice') {
        showNotice(message.text);
      }
    });
    askForTree();
  } else {
    showNotice('Open this panel in OpenIDEA to see the project’s features.');
  }
})();
