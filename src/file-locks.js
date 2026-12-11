import { open } from "@tauri-apps/plugin-dialog";
import { invoke, report, errorDetails } from "./diagnostics.js";

export function initializeFileLocks({ translate, openDialog, closeDialog }) {
  const path = document.querySelector("#lock-path");
  const pick = document.querySelector("#pick-lock-file");
  const inspect = document.querySelector("#inspect-locks");
  const unlock = document.querySelector("#unlock-file");
  const confirm = document.querySelector("#confirm-unlock");
  const dialog = document.querySelector("#unlock-confirm-dialog");
  const title = document.querySelector("#locks-status");
  const detail = document.querySelector("#locks-detail");
  const list = document.querySelector("#lock-process-list");
  let snapshot = null;
  let confirmation = null;
  let revision = 0;
  let busy = "";
  let status = "locksReady";
  let error = "";

  function render() {
    title.textContent = translate(status);
    unlock.disabled = !!busy || !snapshot?.token;
    inspect.disabled = !!busy;
    pick.disabled = busy === "unlock";
    path.disabled = busy === "unlock";
    const notices = (snapshot?.warnings || []).map((key) => translate(key));
    for (const outcome of snapshot?.outcomes || []) {
      notices.push(`PID ${outcome.pid}: ${translate(outcome.error || "lockEndRequested")}`);
    }
    detail.textContent = error ? translate(error) : [...new Set(notices)].join("\n");
    const fragment = document.createDocumentFragment();
    for (const process of snapshot?.processes || []) {
      const row = document.createElement("article");
      row.className = "lock-process";
      const heading = document.createElement("h3");
      heading.textContent = `${process.name || translate("lockUnknown")} · PID ${process.pid}`;
      const fields = document.createElement("dl");
      const properties = [
        ["lockExecutable", process.executable], ["lockCommandLine", process.command_line],
        ["lockUser", process.user], ["lockParentPid", process.parent_pid],
        ["lockStartedAt", process.started_at], ["lockService", process.service_name],
        ["lockSession", process.details?.session_id], ["lockApplicationType", process.details?.application_type],
        ["lockRestartable", typeof process.details?.restartable === "boolean" ? translate(process.details.restartable ? "lockYes" : "lockNo") : null],
        ["lockIdentity", process.details?.creation_identity]
      ];
      for (const [label, value] of properties) {
        const dt = document.createElement("dt");
        const dd = document.createElement("dd");
        dt.textContent = translate(label);
        dd.textContent = value === null || value === undefined || value === "" ? translate("lockUnknown") : String(value);
        fields.append(dt, dd);
      }
      row.append(heading, fields);
      const warnings = [process.blocked_reason, ...(process.warnings || [])].filter(Boolean);
      if (warnings.length) {
        const warning = document.createElement("p");
        warning.className = "lock-blocked";
        warning.textContent = warnings.map((key) => translate(key)).join("\n");
        row.append(warning);
      }
      fragment.append(row);
    }
    list.replaceChildren(fragment);
  }

  function invalidate() {
    revision += 1;
    snapshot = null;
    confirmation = null;
    if (busy !== "unlock") busy = "";
    status = "locksReady";
    error = "";
    closeDialog(dialog);
    render();
  }

  async function inspectPath(value) {
    if (busy === "unlock") return;
    invalidate();
    const id = revision;
    path.value = value;
    busy = "inspect";
    status = "locksInspecting";
    render();
    try {
      const result = await invoke("inspect_file_locks", { path: value.trim() });
      if (id !== revision) return;
      snapshot = result;
      status = result.processes.length ? "locksFound" : "locksNone";
    } catch (reason) {
      if (id !== revision) return;
      status = "locksFailed";
      error = String(reason);
    } finally {
      if (id === revision) { busy = ""; render(); }
    }
  }

  path.addEventListener("input", invalidate);
  inspect.addEventListener("click", () => inspectPath(path.value));
  pick.addEventListener("click", async () => {
    try {
      const selected = await open({ directory: false, multiple: false, title: translate("pickIntegrityFile") });
      if (typeof selected === "string") await inspectPath(selected);
    } catch (reason) {
      report("error", "file_lock.picker_failed", { code: "FN-UI-LOCKS-PICKER", ...errorDetails(reason) });
      status = "locksFailed"; error = String(reason); render();
    }
  });
  unlock.addEventListener("click", () => {
    if (busy || !snapshot?.token) return;
    confirmation = { token: snapshot.token, revision };
    document.querySelector("#unlock-confirm-warning").textContent =
      [...new Set([translate("unlockWarning"), ...snapshot.warnings.map((key) => translate(key))])].join("\n");
    document.querySelector("#unlock-confirm-processes").textContent =
      `${snapshot.path}\n\n` + snapshot.processes.filter((process) => process.can_unlock)
        .map((process) => `${process.name || ""} · PID ${process.pid}\n${process.executable || ""}`).join("\n\n");
    report("info", "file_lock.confirmation_opened", { path: snapshot.path,
      pids: snapshot.processes.filter((process) => process.can_unlock).map((process) => process.pid) });
    openDialog(dialog, unlock);
  });
  confirm.addEventListener("click", async () => {
    if (!confirmation || confirmation.revision !== revision || busy) return;
    const permit = confirmation;
    confirmation = null;
    closeDialog(dialog);
    busy = "unlock";
    status = "locksUnlocking";
    error = "";
    render();
    try {
      snapshot = await invoke("unlock_file", { token: permit.token });
      status = snapshot.processes.length ? "locksFound" : "locksNone";
    } catch (reason) {
      snapshot = null;
      status = "locksFailed";
      error = String(reason);
    } finally { busy = ""; render(); }
  });
  return {
    render,
    async handleDrop(paths) {
      if (busy === "unlock") return;
      report("info", "file_lock.drop", { count: paths.length });
      if (paths.length !== 1) {
        report("warn", "file_lock.multiple_drop", { code: "FN-UI-LOCKS-MULTIPLE-DROP", count: paths.length });
        invalidate(); status = "locksFailed"; error = "fileLockSingleFile"; render(); return;
      }
      await inspectPath(paths[0]);
    }
  };
}
