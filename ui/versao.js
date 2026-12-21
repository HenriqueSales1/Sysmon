"use strict";

(() => {
  const invoke = window.__TAURI__.core.invoke;
  const check = $("release-check");
  const download = $("release-download");
  const status = $("release-status");
  const version = $("release-version");
  const messages = {
    idle: "Verifique a versão",
    checking: "Consultando GitHub…",
    current: "Versão em dia",
    available: "Nova versão disponível",
    unpublished: "Sem versão publicada",
    error: "Confira a conexão e tente novamente",
  };
  const short = {
    idle: "Versão", checking: "Consulta", current: "Em dia",
    available: "Nova", unpublished: "Sem versão", error: "Falha",
  };
  let timer, generation = 0;

  function render(snapshot) {
    const { version: value, status: phase, available } = snapshot;
    version.textContent = value;
    version.title = "Sysmon " + value;
    check.disabled = phase === "checking";
    check.querySelector("img").src = check.disabled ? "loader-circle.svg" : "refresh-cw.svg";
    const message = messages[phase] || messages.error;
    status.title = available ? "Baixar " + available + " no GitHub" : message;
    status.textContent = message;
    status.dataset.short = short[phase] || short.error;
    status.hidden = phase === "available";
    download.hidden = phase !== "available";
    download.title = download.ariaLabel = available ? "Baixar " + available + " no GitHub" : "Baixar nova versão";
  }

  async function sync() {
    clearTimeout(timer);
    const request = ++generation;
    if (document.hidden) return;
    try {
      const snapshot = await invoke("release_snapshot");
      if (request !== generation) return;
      render(snapshot);
      if (snapshot.status === "checking") timer = setTimeout(sync, 500);
    } catch {
      if (request !== generation) return;
      status.hidden = false;
      status.textContent = messages.error;
      status.dataset.short = short.error;
      download.hidden = true;
      check.disabled = false;
    }
  }

  check.onclick = async () => {
    if (check.disabled) return;
    check.disabled = true;
    ++generation;
    try { await invoke("release_check"); }
    catch { status.textContent = messages.error; }
    finally { await sync(); }
  };
  download.onclick = async () => {
    try { await invoke("release_open"); }
    catch (e) {
      download.hidden = true;
      status.hidden = false;
      status.dataset.short = short.error;
      status.textContent = "Falha ao abrir o download. Verifique a versão novamente.";
      status.title = status.textContent + " " + String(e);
    }
  };

  document.addEventListener("visibilitychange", sync);
  sync();
})();
