"use strict";

const processPage = (() => {
  const byId = (id) => document.getElementById(id);
  const table = byId("process-table");
  const body = table.tBodies[0];
  const query = byId("process-query");
  const leaders = byId("process-leaders");
  const status = byId("process-status");
  const clear = byId("process-clear");
  const decimal = new Intl.NumberFormat("pt-BR", {
    minimumFractionDigits: 1, maximumFractionDigits: 1,
  });
  const pause = byId("process-pause");
  let paused = false;
  let groups = [];
  let column = "cpu";
  let descending = true;
  let wanted = false;
  let pending = false;
  let generation = 0;
  let timer;
  let message = "Carregando processos…";

  function write(node, value) {
    if (node.textContent !== value) node.textContent = value;
  }

  function compare(a, b, key, desc) {
    const left = a.name.toLowerCase(), right = b.name.toLowerCase();
    const nameOrder = left < right ? -1 : left > right ? 1 : 0;
    const order = key === "name" ? nameOrder : a[key] - b[key];
    return (desc ? -order : order) || nameOrder || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0);
  }

  function renderLeaders(id, key, unit) {
    const list = byId(id);
    const top = [...groups].sort((a, b) => compare(a, b, key, true)).slice(0, 5);
    for (const [index, item] of top.entries()) {
      let row = list.children[index];
      if (!row) {
        row = document.createElement("li");
        row.append(document.createElement("span"), document.createElement("span"));
        list.append(row);
      }
      write(row.firstChild, item.name);
      row.firstChild.title = item.name;
      write(row.lastChild, decimal.format(item[key]) + unit);
    }
    while (list.children.length > top.length) list.lastChild.remove();
  }

  function render() {
    const term = query.value.trim().toLowerCase();
    const rows = groups.filter((group) => group.name.toLowerCase().includes(term))
      .sort((a, b) => compare(a, b, column, descending));
    const total = groups.reduce((sum, item) => sum + item.count, 0);
    write(byId("process-total"), total ? total + (paused ? " processos · leitura pausada" : " processos em execução") : "");
    pause.disabled = !groups.length;
    for (const button of table.querySelectorAll("button[data-sort]")) {
      const header = button.parentElement;
      if (button.dataset.sort === column) header.setAttribute("aria-sort", descending ? "descending" : "ascending");
      else header.removeAttribute("aria-sort");
    }
    const existing = new Map(Array.from(body.rows, row => [row.cells[0].textContent, row]));
    for (const [i, group] of rows.entries()) {
      let row = existing.get(group.name);
      if (!row) {
        row = document.createElement("tr");
        for (let j = 0; j < 4; j++) row.insertCell();
      }
      existing.delete(group.name);
      if (body.rows[i] !== row) body.insertBefore(row, body.rows[i] || null);
      const [name, cpu, memory, count] = row.cells;
      write(name, group.name);
      if (name.title !== group.name) name.title = group.name;
      write(cpu, decimal.format(group.cpu) + "%");
      write(memory, decimal.format(group.memory) + " MB");
      write(count, String(group.count));
    }
    for (const row of existing.values()) row.remove();
    if (leaders.open) {
      renderLeaders("cpu-leaders", "cpu", "%");
      renderLeaders("memory-leaders", "memory", " MB");
    }
    const noMatches = groups.length > 0 && rows.length === 0;
    write(status, noMatches ? "Nenhum processo corresponde à busca." : message);
    status.hidden = !status.textContent;
    clear.hidden = !noMatches;
  }

  async function poll() {
    if (pending) return;
    pending = true;
    const version = generation;
    try {
      const data = await window.__TAURI__.core.invoke("process_snapshot", { active: wanted });
      if (version === generation && wanted && !paused) {
        groups = data;
        message = data.length ? "" : "Carregando processos…";
        render();
      }
    } catch {
      if (version === generation && wanted && !paused) {
        groups = [];
        message = "Leitura de processos indisponível. Tentando novamente…";
        render();
      }
    } finally {
      pending = false;
      if (version !== generation) void poll();
      else if (wanted) timer = setTimeout(poll, 1000);
    }
  }

  function sync() {
    const visible = !byId("process-page").hidden && !document.hidden;
    if (wanted === visible) return;
    wanted = visible;
    generation++;
    clearTimeout(timer);
    paused = false;
    pause.textContent = "Pausar lista";
    groups = [];
    message = "Carregando processos…";
    render();
    void poll();
  }

  pause.onclick = () => {
    paused = !paused;
    pause.textContent = paused ? "Retomar lista" : "Pausar lista";
    if (!paused && !pending) {
      clearTimeout(timer);
      void poll();
    }
    render();
  };
  query.oninput = render;
  clear.onclick = () => { query.value = ""; render(); query.focus(); };
  leaders.ontoggle = render;
  for (const button of table.querySelectorAll("button[data-sort]")) {
    button.onclick = () => {
      const next = button.dataset.sort;
      descending = next === column ? !descending : next !== "name";
      column = next;
      render();
    };
  }
  document.addEventListener("visibilitychange", sync);
  return {
    sync,
    rankBy(key) {
      query.value = "";
      column = key;
      descending = true;
    },
  };
})();
