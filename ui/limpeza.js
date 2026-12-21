"use strict";

const cleanupPage = (() => {
  const invoke = window.__TAURI__.core.invoke;
  const system = $("cleanup-system");
  const start = $("cleanup-start");
  const secondary = document.querySelector(".cleanup-secondary");
  const secondaryToggle = secondary.querySelector("summary");
  const status = $("cleanup-status");
  const results = $("cleanup-results");
  const list = $("cleanup-list");
  const chart = $("cleanup-chart");
  const svg = chart.querySelector("svg");
  const tip = $("cleanup-tip");
  const all = $("cleanup-all");
  const format = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 1 });
  const visible = () => !$("cleanup-page").hidden && !document.hidden;
  const selected = new Set();
  const review = $("cleanup-review");
  const confirmation = $("cleanup-confirm");
  const consent = $("cleanup-consent");
  const erase = $("cleanup-erase");
  const historyButton = $("cleanup-history");
  let pending, revision, hasReport = false, showResult = false;
  let timer, request = 0, starting = false;
  let tracking = false;
  let choices = [], active;

  function bytes(value) {
    const units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let i = 0;
    while (value >= 1024 && i < units.length - 1) {
      value /= 1024;
      i++;
    }
    return format.format(value) + " " + units[i];
  }

  function count(value, singular, plural) {
    return format.format(value) + " " + (value === 1 ? singular : plural);
  }

  function share(row, total) {
    const pct = row.bytes / total * 100;
    if (pct < 0.1) return "< 0,1%";
    if (pct > 99.9 && pct < 100) return "> 99,9%";
    return format.format(pct) + "%";
  }

  function updateSelection() {
    let sum = 0, categories = 0, browserBytes = 0;
    for (const { row, box, segment, draw } of choices) {
      box.checked = selected.has(row.id);
      segment.classList.toggle("chosen", box.checked);
      draw();
      if (box.checked) {
        sum += row.bytes;
        categories++;
        if (row.id === "browsers") browserBytes = row.bytes;
      }
    }
    const cacheNote = $("cleanup-cache-note");
    cacheNote.textContent = browserBytes
      ? bytes(browserBytes) + " dependem de autorizar o fechamento dos navegadores."
      : "";
    cacheNote.hidden = !browserBytes;
    review.disabled = starting || all.disabled || !categories;
    all.checked = categories > 0 && categories === choices.length;
    all.indeterminate = categories > 0 && categories < choices.length;
    $("cleanup-selected").textContent = bytes(sum);
    $("cleanup-selected").title = format.format(sum) + " bytes";
    $("cleanup-count").textContent = choices.length
      ? categories + " de " + count(choices.length, "categoria disponível", "categorias disponíveis")
      : "Nenhuma categoria disponível";
  }

  all.onchange = () => {
    selected.clear();
    if (all.checked) {
      for (const { row } of choices) selected.add(row.id);
    }
    updateSelection();
  };

  function dismiss() {
    if (!active) return;
    active.segment.classList.remove("highlight");
    active.draw();
    active.line.classList.remove("highlight");
    active = null;
    tip.hidden = true;
  }

  function positionSecondary() {
    if (!secondary.open) return;
    const menu = secondary.querySelector("div");
    const anchor = menu.offsetParent?.getBoundingClientRect();
    if (!anchor) return;
    const below = innerHeight - anchor.bottom;
    secondary.classList.toggle("opens-up", below < menu.offsetHeight + 6 && anchor.top > below);
  }

  function highlight(choice, event) {
    dismiss();
    active = choice;
    const { segment, line, row, info } = choice;
    segment.classList.add("highlight");
    choice.draw();
    line.classList.add("highlight");
    tip.firstElementChild.textContent = row.name;
    tip.lastElementChild.textContent = info;
    tip.hidden = false;
    const rect = chart.getBoundingClientRect();
    const x = rect.left + (rect.width - tip.offsetWidth) / 2;
    const anchor = Math.min(event?.clientY ?? rect.top, rect.top + rect.height * 0.3);
    const top = anchor - tip.offsetHeight - 10;
    tip.style.left = Math.max(10, Math.min(innerWidth - tip.offsetWidth - 10, x)) + "px";
    tip.style.top = Math.max(10, Math.min(innerHeight - tip.offsetHeight - 10, top)) + "px";
  }

  function sector(row, offset, total) {
    const segment = document.createElementNS(svg.namespaceURI, "path");
    const fraction = row.bytes / total;
    const gap = total === row.bytes ? 0 : Math.min(0.003, fraction / 5);
    const start = offset / total * Math.PI * 2;
    const end = start + (fraction - gap) * Math.PI * 2;
    const middle = (start + end) / 2;

    function point(angle, radius) {
      return (100 + radius * Math.cos(angle)) + " " +
        (100 + radius * Math.sin(angle));
    }

    function draw() {
      const halfWidth = segment.classList.contains("highlight") ? 22 :
        segment.classList.contains("chosen") ? 20 : 18;
      const outer = 78 + halfWidth;
      const inner = 78 - halfWidth;
      const arc = (radius, sweep, angle) =>
        "A " + radius + " " + radius + " 0 0 " + sweep + " " + point(angle, radius);
      // Splitting each arc in two also handles a single category covering the full circle.
      segment.setAttribute("d", [
        "M " + point(start, outer), arc(outer, 1, middle), arc(outer, 1, end),
        "L " + point(end, inner), arc(inner, 0, middle), arc(inner, 0, start), "Z"
      ].join(" "));
    }

    segment.dataset.category = row.id;
    draw();
    svg.append(segment);
    return { segment, draw };
  }

  function addCategory(body, row, offset, total, running) {
    const line = body.insertRow();
    line.dataset.category = row.id;
    const label = document.createElement("label");
    const box = document.createElement("input");
    box.type = "checkbox";
    box.disabled = running || !row.bytes;
    const text = document.createElement("span");
    text.textContent = row.name;
    const details = document.createElement("small");
    const items = row.items === null ? "" : count(row.items, "item", "itens");
    const hint = row.locked && !system.hidden && !system.disabled
      ? "Use Outras ações → Analisar arquivos do Windows." : "";
    details.textContent = [items, row.note, hint].filter(Boolean).join(" · ");
    text.append(details);
    label.append(box, text);
    line.insertCell().append(label);
    const size = line.insertCell();
    size.textContent = row.bytes === null ? "—" : bytes(row.bytes);
    if (!row.bytes) return;

    const { segment, draw } = sector(row, offset, total);
    const percent = share(row, total);
    const info = [bytes(row.bytes), percent, items, row.note].filter(Boolean).join(" · ");
    const swatch = document.createElement("span");
    swatch.className = "swatch";
    box.after(swatch);
    box.setAttribute("aria-description", bytes(row.bytes) + ", " + percent + " do total");
    const choice = { row, line, box, segment, draw, info };
    choices.push(choice);
    box.onchange = () => {
      if (box.checked) selected.add(row.id);
      else selected.delete(row.id);
      updateSelection();
    };
    segment.onclick = size.onclick = () => box.click();
    segment.onpointerenter = event => highlight(choice, event);
    line.onpointerenter = () => highlight(choice);
    box.onfocus = () => {
      if (box.matches(":focus-visible")) highlight(choice);
    };
    segment.onpointerleave = line.onpointerleave = box.onblur = dismiss;
  }

  function detail(name, size, note) {
    const item = document.createElement("li");
    const label = document.createElement("span");
    label.textContent = name;
    if (note) {
      const extra = document.createElement("small");
      extra.textContent = note;
      label.append(extra);
    }
    const value = document.createElement("strong");
    value.textContent = bytes(size);
    value.title = format.format(size) + " bytes";
    item.append(label, value);
    return item;
  }

  function updateConfirmation() {
    const targets = $("cleanup-targets");
    targets.replaceChildren();
    let sum = 0;
    for (const row of pending.rows) {
      const skip = row.id === "browsers" && !consent.checked;
      if (!skip) sum += row.bytes;
      targets.append(detail(row.name, skip ? 0 : row.bytes, skip ? "Cache preservado" : row.note));
    }
    erase.disabled = sum === 0;
    erase.textContent = sum ? "Apagar até " + bytes(sum) : "Apagar arquivos";
  }

  review.onclick = () => {
    if (review.disabled || starting) return;
    dismiss();
    const rows = choices.filter(({ box }) => box.checked).map(({ row }) => row);
    pending = { revision, rows };
    $("cleanup-bin").hidden = !rows.some(row => row.id === "recycle");
    $("cleanup-browser").hidden = !rows.some(row => row.id === "browsers");
    consent.checked = false;
    updateConfirmation();
    confirmation.showModal();
  };
  consent.onchange = updateConfirmation;
  confirmation.querySelector("form").onsubmit = event => {
    if (event.submitter !== erase || erase.disabled || starting || !pending) return;
    const ids = pending.rows.map(row => row.id);
    run("cleanup_apply", { revision: pending.revision, ids, closeBrowsers: consent.checked });
    pending = null;
  };
  confirmation.onclose = () => { pending = null; };
  historyButton.onclick = () => $("cleanup-report").showModal();

  function showReport(report) {
    const sum = report.reduce((n, row) => n + row.bytes, 0);
    const items = report.reduce((n, row) => n + row.items, 0);
    const partial = report.some(row => row.note);
    const summary = bytes(sum) + " em " + count(items, "item removido", "itens removidos");
    $("cleanup-total").textContent = summary + ".";
    $("cleanup-outcomes").replaceChildren(...report.map(row => {
      const info = ["Estimativa de " + bytes(row.estimated), count(row.items, "removido", "removidos")];
      if (row.skipped) info.push(format.format(row.skipped) + " sem remoção confirmada");
      return detail(row.name, row.bytes, info.join(" · ") + (row.note ? ". " + row.note : ""));
    }));
    status.textContent = summary + (partial ? ". Confira as pendências." : ".");
    historyButton.hidden = false;
  }

  function render({ running, cleaning, measuring, authorizing, system_ms, notice, current, rows, error, revision: version, report = [] }) {
    if (confirmation.open && pending?.revision !== version) confirmation.close();
    revision = version;
    historyButton.hidden = true;
    dismiss();
    const measured = rows.filter(row => row.bytes !== null);
    const total = measured.reduce((sum, row) => sum + row.bytes, 0);
    const complete = !running && !error;
    const available = new Set(rows.filter(row => row.bytes > 0).map(row => row.id));
    if (complete) {
      for (const id of selected) {
        if (!available.has(id)) selected.delete(id);
      }
    }
    system.hidden = !!system_ms || !rows.some(row => row.locked);
    system.disabled = starting || !complete;
    system.textContent = authorizing ? "Aguardando…" : "Analisar arquivos do Windows…";
    start.disabled = starting || running;
    start.textContent = authorizing ? "Analisar novamente" : cleaning ? "Limpando…" : running ? "Analisando…" : rows.length || error ? "Analisar novamente" : "Analisar arquivos";
    results.hidden = !rows.length;
    if (!running && report.length) {
      if (!hasReport) selected.clear();
      hasReport = true;
      showReport(report);
      if (visible() && showResult && !confirmation.open) $("cleanup-report").showModal();
      if (visible()) showResult = false;
      if (error) status.textContent = error;
    } else if (error) status.textContent = error;
    else if (authorizing) status.textContent = "Aguardando autorização e análise das categorias do sistema…";
    else if (cleaning) status.textContent = measuring ? "Atualizando tamanhos…" : current ? "Limpando " + current + "…" : "Preparando a limpeza…";
    else if (running) status.textContent = current ? "Analisando " + current + "…" : "Preparando a análise…";
    else if (!rows.length) status.textContent = "Veja quanto espaço os temporários, caches e itens da Lixeira ocupam. A análise preserva seus arquivos.";
    else if (!measured.length) status.textContent = "Não foi possível medir as categorias. Tente analisar novamente.";
    else if (!total) status.textContent = "Nenhum espaço encontrado nas categorias medidas.";
    else status.textContent = "Selecione as categorias e revise o que será apagado.";

    if (notice) status.textContent = notice;
    else if (system_ms && !running) status.textContent = "Sistema incluído. A autorização vale para uma limpeza por até 5 minutos.";
    $("cleanup-size").textContent = measured.length ? bytes(total) : "—";
    $("cleanup-size").title = measured.length ? format.format(total) + " bytes medidos" : "";
    all.disabled = !complete || total === 0;
    choices = [];
    svg.replaceChildren();
    const body = list.querySelector("tbody");
    body.replaceChildren();
    let offset = 0;
    const sorted = [...rows].sort((a, b) => (b.bytes ?? -1) - (a.bytes ?? -1));
    for (const row of sorted) {
      addCategory(body, row, offset, total, !complete);
      offset += row.bytes ?? 0;
    }
    chart.classList.toggle("empty", total === 0);
    updateSelection();
  }

  async function sync() {
    clearTimeout(timer);
    dismiss();
    if (!visible()) secondary.open = false;
    const generation = ++request;
    if (document.hidden || (!visible() && !tracking) || starting) return;
    try {
      const snapshot = await invoke("cleanup_snapshot");
      if (generation !== request) return;
      tracking = snapshot.running;
      markOperation("cleanup", tracking);
      render(snapshot);
      if (snapshot.running) timer = setTimeout(sync, 450);
      else if (snapshot.system_ms) timer = setTimeout(sync, snapshot.system_ms + 100);
    } catch {
      if (generation === request) {
        tracking = false;
        markOperation("cleanup", false);
        review.disabled = true;
        start.disabled = false;
        start.textContent = "Tentar novamente";
        status.textContent = "Não foi possível consultar a análise. Tente novamente.";
      }
    }
  }

  system.onclick = () => run("cleanup_system", { revision });
  start.onclick = () => run("cleanup_analyze");

  async function run(command, args) {
    if (starting || start.disabled) return;
    review.disabled = true;
    showResult = false;
    starting = tracking = true;
    markOperation("cleanup", true);
    system.disabled = true;
    start.disabled = true;
    ++request;
    clearTimeout(timer);
    dismiss();
    let failure;
    try {
      await invoke(command, args);
      showResult = command === "cleanup_apply";
      if (command !== "cleanup_system") hasReport = false;
    }
    catch (e) { failure = String(e); }
    finally {
      starting = false;
      await sync();
      if (failure) status.textContent = failure + " Refaça a análise para conferir o estado dos arquivos.";
    }
  }
  list.addEventListener("scroll", dismiss);
  window.addEventListener("resize", dismiss);
  window.addEventListener("resize", positionSecondary);
  document.querySelector("main").addEventListener("scroll", positionSecondary);
  secondary.addEventListener("toggle", positionSecondary);
  secondary.addEventListener("click", event => {
    if (event.target.closest("button")) {
      secondaryToggle.focus();
      secondary.open = false;
    }
  }, true);
  secondary.addEventListener("focusout", event => {
    if (event.relatedTarget && !secondary.contains(event.relatedTarget)) secondary.open = false;
  });
  document.addEventListener("click", event => {
    if (!secondary.contains(event.target)) secondary.open = false;
  });
  document.addEventListener("keydown", event => {
    if (event.key !== "Escape") return;
    dismiss();
    if (secondary.open) {
      event.preventDefault();
      secondaryToggle.focus();
      secondary.open = false;
    }
  });
  document.addEventListener("visibilitychange", sync);
  return { sync, bytes };
})();


const orphanPage = (() => {
  const invoke = window.__TAURI__.core.invoke;
  const dialog = $("orphan-dialog");
  const list = $("orphan-list");
  const report = $("orphan-report");
  const status = $("orphan-status");
  const scan = $("orphan-scan");
  const review = $("orphan-review");
  const back = $("orphan-back");
  const move = $("orphan-move");
  const selected = new Set();
  let state, timer, request = 0, submitting = false, reviewing = false;
  const size = cleanupPage.bytes;

  function label(path, reason) {
    const text = document.createElement("span");
    text.textContent = path;
    const details = document.createElement("small");
    details.textContent = reason;
    text.append(details);
    return text;
  }

  function render() {
    const { busy, scanned, running, rows, report: outcomes, error } = state;
    if (running || busy || error) reviewing = false;
    const blocked = busy || submitting || Boolean(error);
    const checked = rows.filter(row => selected.has(row.id));
    scan.hidden = reviewing;
    scan.disabled = busy || submitting;
    scan.textContent = scanned ? "Procurar novamente" : "Procurar pastas";
    back.hidden = !reviewing;
    review.hidden = reviewing;
    review.disabled = blocked || !checked.length;
    move.hidden = !reviewing;
    move.disabled = blocked || !checked.length;
    $("orphan-title").textContent = reviewing ? "Revisar pastas selecionadas" : "Pastas de aplicativos para revisão";
    $("orphan-intro").textContent = reviewing
      ? "As pastas abaixo serão movidas para a Lixeira. Confira os caminhos. O tamanho continua ocupando espaço até o esvaziamento da Lixeira."
      : "Revise pastas sem correspondência no registro que estão vazias ou sem alterações há pelo menos 180 dias. Elas ainda podem conter dados importantes.";
    if (error) status.textContent = error;
    else if (running) status.textContent = "Operação em andamento…";
    else if (busy) status.textContent = "Aguarde a conclusão da limpeza ou análise atual.";
    else if (reviewing) status.textContent = checked.length + (checked.length === 1 ? " pasta · " : " pastas · ") + size(checked.reduce((n,row)=>n+row.bytes,0));
    else if (outcomes.length) status.textContent = outcomes.filter(row => row.moved).length + " de " + outcomes.length + (outcomes.length === 1 ? " pasta movida para a Lixeira." : " pastas movidas para a Lixeira.");
    else if (scanned) status.textContent = rows.length ? rows.length + (rows.length === 1 ? " pasta para revisão manual" : " pastas para revisão manual") : "Nenhuma pasta candidata encontrada.";
    else status.textContent = "Clique em Procurar pastas para analisar os dados dos aplicativos.";

    list.replaceChildren();
    for (const row of reviewing ? checked : rows) {
      const item = document.createElement("li");
      const choice = document.createElement("label");
      const text = label(row.path, row.reason);
      if (!reviewing) {
        const box = document.createElement("input");
        box.type = "checkbox";
        box.disabled = blocked;
        box.checked = selected.has(row.id);
        box.onchange = () => {
          if (box.checked) selected.add(row.id);
          else selected.delete(row.id);
          review.disabled = !selected.size;
        };
        choice.append(box);
      }
      choice.append(text);
      const value = document.createElement("strong");
      value.textContent = size(row.bytes);
      item.append(choice, value);
      list.append(item);
    }
    list.hidden = !list.childElementCount;
    report.hidden = reviewing || !outcomes.length;
    $("orphan-report-title").hidden = report.hidden;
    $("orphan-remaining").hidden = report.hidden || !rows.length;
    report.replaceChildren(...outcomes.map(row=>{
      const item=document.createElement("li");
      item.append(label(row.path,row.note));
      return item;
    }));
  }

  async function sync() {
    clearTimeout(timer);
    const generation = ++request;
    if (!dialog.open || submitting) return;
    try {
      const result = await invoke("cleanup_orphan_snapshot");
      if (generation !== request || !dialog.open) return;
      if (!state || state.revision !== result.revision) {
        selected.clear();
        reviewing = false;
      }
      state = result;
      render();
      if (state.busy) timer = setTimeout(sync,450);
    } catch {
      if (generation !== request) return;
      review.disabled = move.disabled = true;
      scan.disabled = false;
      status.textContent = "Não foi possível consultar as pastas. Feche e abra esta revisão novamente.";
    }
  }

  async function run(command, args) {
    if (submitting) return;
    submitting = true;
    scan.disabled = move.disabled = review.disabled = true;
    ++request;
    clearTimeout(timer);
    let failure;
    try {
      await invoke(command, args);
      reviewing = false;
    } catch (e) {
      failure = String(e);
    } finally {
      submitting = false;
      await sync();
      if (failure && dialog.open) status.textContent = failure;
      cleanupPage.sync();
    }
  }

  $("cleanup-orphans").onclick = () => {
    scan.disabled = move.disabled = review.disabled = true;
    dialog.showModal();
    sync();
  };
  $("orphan-close").onclick = () => dialog.close();
  dialog.onclose = () => {
    clearTimeout(timer);
    ++request;
    reviewing = false;
    selected.clear();
    cleanupPage.sync();
  };
  scan.onclick = () => run("cleanup_orphan_scan");
  review.onclick = () => {
    if (review.disabled || !selected.size) return;
    reviewing = true;
    render();
    back.focus();
  };
  back.onclick = () => { reviewing=false; render(); review.focus(); };
  move.onclick = () => {
    if (!reviewing || !state || move.disabled) return;
    run("cleanup_orphan_move",{revision:state.revision,ids:[...selected]});
  };
})();
