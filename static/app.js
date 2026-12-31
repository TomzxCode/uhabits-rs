(() => {
  "use strict";

  const root = document.documentElement;
  const $ = (selector, scope = document) => scope.querySelector(selector);
  const $$ = (selector, scope = document) => Array.from(scope.querySelectorAll(selector));

  let toastTimer = 0;
  function showToast(message, isError = false, duration = 3600) {
    const toast = $("#toast");
    if (!toast) return;
    toast.textContent = message;
    toast.classList.toggle("toast-error", isError);
    toast.classList.add("show");
    window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => toast.classList.remove("show"), duration);
  }

  async function postJson(url, payload) {
    const response = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    let data = {};
    try {
      data = await response.json();
    } catch (_error) {
      data = {};
    }
    if (!response.ok) {
      throw new Error(data.error || "The change could not be saved.");
    }
    return data;
  }

  function effectiveDark() {
    return root.dataset.theme === "dark" || root.dataset.theme === "black";
  }

  function paletteClassFor(element) {
    let node = element;
    while (node && node !== document.documentElement) {
      if (node.classList) {
        const match = Array.from(node.classList).find((name) => /^p-\d+$/.test(name));
        if (match) return match;
      }
      node = node.parentElement;
    }
    return "";
  }

  function cssColorOf(element, variable = "--habit-color") {
    if (!element) return "#1976D2";
    const value = getComputedStyle(element).getPropertyValue(variable).trim();
    return value || getComputedStyle(root).getPropertyValue("--accent").trim() || "#1976D2";
  }

  /* ---------- Menus and dialogs ---------- */

  function closeMenus(except = null) {
    $$(".menu.open").forEach((menu) => {
      if (menu !== except) {
        menu.classList.remove("open");
        const trigger = $(`[data-menu-trigger="${menu.id}"]`);
        if (trigger) trigger.setAttribute("aria-expanded", "false");
      }
    });
  }

  document.addEventListener("click", (event) => {
    const trigger = event.target.closest("[data-menu-trigger]");
    if (trigger) {
      event.stopPropagation();
      const menu = document.getElementById(trigger.dataset.menuTrigger);
      if (!menu) return;
      const willOpen = !menu.classList.contains("open");
      closeMenus(menu);
      menu.classList.toggle("open", willOpen);
      trigger.setAttribute("aria-expanded", String(willOpen));
      return;
    }
    if (!event.target.closest(".menu")) closeMenus();
  });

  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") closeMenus();
  });

  document.addEventListener("click", (event) => {
    const openButton = event.target.closest("[data-open-dialog]");
    if (openButton) {
      const dialog = document.getElementById(openButton.dataset.openDialog);
      if (dialog) dialog.showModal();
      return;
    }
    const closeButton = event.target.closest("[data-close-dialog]");
    if (closeButton) {
      const dialog = closeButton.closest("dialog");
      if (dialog) dialog.close();
      return;
    }
    if (event.target instanceof HTMLDialogElement && event.target.id !== "entry-dialog") {
      const rect = event.target.getBoundingClientRect();
      const inside =
        event.clientX >= rect.left &&
        event.clientX <= rect.right &&
        event.clientY >= rect.top &&
        event.clientY <= rect.bottom;
      if (!inside) event.target.close();
    }
  });

  document.addEventListener("click", (event) => {
    const close = event.target.closest(".banner-close");
    if (close) {
      const banner = close.closest(".banner");
      if (banner) banner.remove();
    }
  });

  $$("form[data-confirm]").forEach((form) => {
    form.addEventListener("submit", (event) => {
      if (!window.confirm(form.dataset.confirm || "Are you sure?")) {
        event.preventDefault();
      }
    });
  });

  $$("[data-auto-submit]").forEach((select) => {
    select.addEventListener("change", () => {
      const form = select.closest("form");
      if (form) form.submit();
    });
  });

  /* ---------- Theme ---------- */

  document.addEventListener("click", async (event) => {
    const button = event.target.closest('[data-action="toggle-theme"]');
    if (!button) return;
    event.preventDefault();
    closeMenus();
    try {
      await postJson("/api/theme/toggle", { dark: !effectiveDark() });
      window.location.reload();
    } catch (error) {
      showToast(error.message, true);
    }
  });

  /* ---------- Entry dialog ---------- */

  const entryDialog = $("#entry-dialog");
  const entryForm = $("#entry-form");

  function setEntryDialogColor(cell) {
    if (!entryDialog) return;
    const palette = paletteClassFor(cell);
    entryDialog.classList.forEach((name) => {
      if (/^p-\d+$/.test(name)) entryDialog.classList.remove(name);
    });
    if (palette) entryDialog.classList.add(palette);
  }

  function openEntryDialog(cell) {
    if (!entryDialog || !entryForm) return;
    const data = cell.dataset;
    const kind = data.kind || "yesno";
    const value = Number(data.value ?? -1);
    entryForm.dataset.kind = kind;
    $("#entry-habit-id").value = data.habitId || "";
    $("#entry-date").value = data.date || "";
    $("#entry-context").value = data.context || "list";
    $("#entry-dialog-title").textContent = data.habitName || "Edit entry";
    $("#entry-dialog-sub").textContent = data.dateLabel || "";
    $("#entry-notes").value = data.notes || "";
    setEntryDialogColor(cell);

    const boolFields = $("#entry-bool-fields");
    const numberFields = $("#entry-number-fields");
    if (kind === "numerical") {
      boolFields.hidden = true;
      numberFields.hidden = false;
      const unit = (data.unit || "").trim();
      $("#entry-number-label").textContent = unit ? `Value (${unit})` : "Value";
      const input = $("#entry-number");
      input.value = value === -1 ? "" : String(Number((value / 1000).toFixed(3)));
      input.placeholder = data.targetValue ? `Target ${data.targetValue}${unit ? " " + unit : ""}` : "0";
      window.setTimeout(() => {
        input.focus();
        input.select();
      }, 30);
    } else {
      boolFields.hidden = false;
      numberFields.hidden = true;
      const selected = value === 1 ? 2 : value;
      let matched = false;
      $$('input[name="entry_value"]', boolFields).forEach((radio) => {
        const isMatch = Number(radio.value) === selected;
        radio.checked = isMatch;
        if (isMatch) matched = true;
      });
      if (!matched) {
        const fallback = $('input[name="entry_value"][value="2"]', boolFields);
        if (fallback) fallback.checked = true;
      }
      const checked = $('input[name="entry_value"]:checked', boolFields);
      if (checked) window.setTimeout(() => checked.focus(), 30);
    }
    entryDialog.showModal();
  }

  if (entryForm) {
    entryForm.addEventListener("submit", async (event) => {
      event.preventDefault();
      const kind = entryForm.dataset.kind || "yesno";
      const payload = {
        habit_id: Number($("#entry-habit-id").value),
        date: $("#entry-date").value,
        notes: $("#entry-notes").value,
        context: $("#entry-context").value,
      };
      if (kind === "numerical") {
        const raw = $("#entry-number").value.trim();
        if (raw === "") {
          payload.number = null;
        } else {
          const parsed = Number(raw.replace(",", "."));
          if (!Number.isFinite(parsed)) {
            showToast("Enter a number or leave the value blank.", true);
            return;
          }
          payload.number = parsed;
        }
      } else {
        const checked = $('#entry-bool-fields input[name="entry_value"]:checked');
        if (!checked) {
          showToast("Choose an entry value.", true);
          return;
        }
        payload.value = Number(checked.value);
      }
      try {
        const result = await postJson("/api/entry", payload);
        entryDialog.close();
        if (result.reload) {
          window.location.reload();
          return;
        }
        if (result.row) {
          applyRow(result.row, payload.habit_id, payload.date, false);
        }
      } catch (error) {
        showToast(error.message, true);
      }
    });
  }

  /* ---------- Checkmark toggling and confetti ---------- */

  function burst(cell, color) {
    if (root.dataset.animations === "off") return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const rect = cell.getBoundingClientRect();
    const centerX = rect.left + rect.width / 2;
    const centerY = rect.top + rect.height / 2;
    const colors = [color || "#1976D2", "#FFCA28", "#64B5F6", "#F48FB1", "#81C784"];
    for (let index = 0; index < 10; index += 1) {
      const dot = document.createElement("span");
      dot.className = "confetti-dot";
      dot.style.left = `${centerX}px`;
      dot.style.top = `${centerY}px`;
      dot.style.background = colors[index % colors.length];
      const angle = (Math.PI * 2 * index) / 10 + Math.random() * 0.4;
      const distance = 22 + Math.random() * 26;
      dot.style.setProperty("--dx", `${Math.cos(angle) * distance}px`);
      dot.style.setProperty("--dy", `${Math.sin(angle) * distance + 8}px`);
      document.body.appendChild(dot);
      window.setTimeout(() => dot.remove(), 780);
    }
  }

  function applyRow(rowHtml, habitId, date, animate) {
    const current = $(`.habit-row[data-habit-id="${habitId}"]`);
    if (!current) {
      window.location.reload();
      return;
    }
    const oldCell = $(`[data-date="${date}"]`, current);
    const oldValue = oldCell ? Number(oldCell.dataset.value) : null;
    const template = document.createElement("template");
    template.innerHTML = rowHtml.trim();
    const nextRow = template.content.firstElementChild;
    if (!nextRow) return;
    current.replaceWith(nextRow);
    const newCell = $(`[data-date="${date}"]`, nextRow);
    if (!newCell) return;
    const newValue = Number(newCell.dataset.value);
    newCell.focus({ preventScroll: true });
    if (animate && oldValue !== 2 && newValue === 2) {
      newCell.classList.add("pulse");
      burst(newCell, cssColorOf(nextRow));
    }
  }

  async function toggleCell(cell) {
    if (cell.dataset.busy === "1") return;
    cell.dataset.busy = "1";
    const habitId = Number(cell.dataset.habitId);
    const date = cell.dataset.date;
    try {
      const result = await postJson("/api/toggle", { habit_id: habitId, date });
      if (result.reload) {
        window.location.reload();
        return;
      }
      applyRow(result.row, habitId, date, true);
    } catch (error) {
      cell.dataset.busy = "0";
      showToast(error.message, true);
    }
  }

  document.addEventListener("click", (event) => {
    const cell = event.target.closest("[data-entry-trigger]");
    if (!cell) return;
    if (cell.dataset.kind === "numerical" || cell.dataset.context === "detail") {
      event.preventDefault();
      openEntryDialog(cell);
      return;
    }
    if (event.shiftKey || event.altKey || event.ctrlKey || event.metaKey) {
      event.preventDefault();
      openEntryDialog(cell);
      return;
    }
    event.preventDefault();
    toggleCell(cell);
  });

  document.addEventListener("contextmenu", (event) => {
    const cell = event.target.closest("[data-entry-trigger]");
    if (!cell) return;
    event.preventDefault();
    openEntryDialog(cell);
  });

  document.addEventListener("keydown", (event) => {
    const cell = event.target.closest && event.target.closest("[data-entry-trigger]");
    if (!cell || cell.dataset.kind === "numerical") return;
    if (event.key === "n" || event.key === "N") {
      event.preventDefault();
      openEntryDialog(cell);
    }
  });

  /* ---------- Drag reordering (manual sort only) ---------- */

  let draggingRow = null;

  function clearDragState() {
    if (draggingRow) draggingRow.classList.remove("dragging");
    draggingRow = null;
    $$(".habit-row.drag-over").forEach((row) => row.classList.remove("drag-over"));
  }

  $$(".drag-handle[draggable]").forEach((handle) => {
    handle.addEventListener("dragstart", (event) => {
      const row = handle.closest(".habit-row");
      if (!row) return;
      draggingRow = row;
      row.classList.add("dragging");
      event.dataTransfer.effectAllowed = "move";
      event.dataTransfer.setData("text/plain", row.dataset.habitId || "");
    });
    handle.addEventListener("dragend", clearDragState);
  });

  $$(".habit-row").forEach((row) => {
    if (!$(".drag-handle", row)) return;
    row.addEventListener("dragover", (event) => {
      if (!draggingRow || draggingRow === row) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "move";
      $$(".habit-row.drag-over").forEach((other) => {
        if (other !== row) other.classList.remove("drag-over");
      });
      row.classList.add("drag-over");
    });
    row.addEventListener("dragleave", (event) => {
      if (!row.contains(event.relatedTarget)) row.classList.remove("drag-over");
    });
    row.addEventListener("drop", async (event) => {
      event.preventDefault();
      if (!draggingRow || draggingRow === row) {
        clearDragState();
        return;
      }
      const dragged = draggingRow;
      const rows = $$(".habit-row", $("#habit-list"));
      const fromIndex = rows.indexOf(dragged);
      const toIndex = rows.indexOf(row);
      const habitId = Number(dragged.dataset.habitId);
      const targetId = Number(row.dataset.habitId);
      clearDragState();
      if (fromIndex < 0 || toIndex < 0 || habitId === targetId) return;
      if (fromIndex < toIndex) {
        row.after(dragged);
      } else {
        row.before(dragged);
      }
      try {
        await postJson("/api/reorder", { habit_id: habitId, target_id: targetId });
      } catch (error) {
        showToast(error.message, true);
        window.setTimeout(() => window.location.reload(), 900);
      }
    });
  });

  /* ---------- Reminder notifications ---------- */

  function updateNotificationStatus() {
    const status = $("#notification-status");
    if (!status) return;
    if (!("Notification" in window)) {
      status.dataset.permission = "unsupported";
      status.textContent = "This browser does not support notifications. Reminders will appear as in-app messages while the app is open.";
      const button = $('[data-action="enable-notifications"]');
      if (button) button.hidden = true;
      return;
    }
    const permission = Notification.permission;
    status.dataset.permission = permission;
    if (permission === "granted") {
      status.textContent = "Browser notifications are allowed. Reminders will appear while the app is open.";
    } else if (permission === "denied") {
      status.textContent = "Notifications are blocked. Allow them in your browser's site settings to receive reminders.";
    } else if (permission === "default") {
      status.textContent = "Notifications are not enabled yet. Use the button to allow them.";
    }
    const button = $('[data-action="enable-notifications"]');
    if (button) button.hidden = permission === "granted";
  }

  document.addEventListener("click", async (event) => {
    const button = event.target.closest('[data-action="enable-notifications"]');
    if (!button) return;
    if (!("Notification" in window)) {
      showToast("This browser does not support notifications.", true);
      return;
    }
    try {
      const permission = await Notification.requestPermission();
      updateNotificationStatus();
      if (permission === "granted") {
        showToast("Browser notifications are enabled.");
      } else if (permission === "denied") {
        showToast("Notifications are blocked in the browser settings.", true);
      }
    } catch (_error) {
      showToast("Could not request notification permission.", true);
    }
  });

  async function checkReminders() {
    try {
      const response = await fetch("/api/reminders/due", { headers: { Accept: "application/json" } });
      if (!response.ok) return;
      const due = await response.json();
      if (!Array.isArray(due) || due.length === 0) return;
      for (const item of due) {
        const key = `uhabits-reminder:${item.key}`;
        try {
          if (window.localStorage.getItem(key)) continue;
          window.localStorage.setItem(key, "1");
        } catch (_error) {
          // Storage can be unavailable in private modes; still show the reminder once.
        }
        if ("Notification" in window && Notification.permission === "granted") {
          const notification = new Notification(item.name, {
            body: item.question || "Time for your habit.",
            icon: "/static/icon-192.png",
            tag: item.key,
          });
          notification.onclick = () => {
            window.focus();
            window.location.href = item.url;
            notification.close();
          };
        } else {
          showToast(`Reminder: ${item.name}${item.question ? " - " + item.question : ""}`, false, 9000);
        }
      }
    } catch (_error) {
      // Offline or server stopped; try again on the next poll.
    }
  }

  if (root.dataset.notifications === "true") {
    checkReminders();
    window.setInterval(checkReminders, 30000);
  }
  updateNotificationStatus();

  /* ---------- Edit habit page ---------- */

  const habitForm = $("#habit-form");
  if (habitForm && $(".edit-page")) {
    const kindRadios = $$('input[name="kind"]', habitForm);
    const booleanFields = $("#boolean-fields");
    const numericalFields = $("#numerical-fields");
    const syncKind = () => {
      const checked = $('input[name="kind"]:checked', habitForm);
      const numerical = checked && checked.value === "numerical";
      if (booleanFields) booleanFields.hidden = Boolean(numerical);
      if (numericalFields) numericalFields.hidden = !numerical;
      const nameInput = $('input[name="name"]', habitForm);
      const questionInput = $('input[name="question"]', habitForm);
      if (nameInput) {
        nameInput.placeholder = numerical ? "e.g. Run" : "e.g. Meditate";
      }
      if (questionInput) {
        questionInput.placeholder = numerical
          ? "e.g. How many miles did you run today?"
          : "e.g. Did you meditate for at least 10 minutes today?";
      }
    };
    kindRadios.forEach((radio) => radio.addEventListener("change", syncKind));
    syncKind();

    // Typing into an inline frequency number selects its matching schedule option.
    $$('.freq-option input:not([type="radio"])', habitForm).forEach((input) => {
      const selectOption = () => {
        const option = input.closest(".freq-option");
        const radio = option ? $('input[type="radio"]', option) : null;
        if (radio) radio.checked = true;
      };
      input.addEventListener("focus", selectOption);
      input.addEventListener("input", selectOption);
    });

    const reminderToggle = $("[data-reminder-toggle]", habitForm);
    const reminderDetails = $("#reminder-details");
    const syncReminder = () => {
      if (!reminderToggle || !reminderDetails) return;
      reminderDetails.hidden = !reminderToggle.checked;
    };
    if (reminderToggle) reminderToggle.addEventListener("change", syncReminder);
    syncReminder();

    $$("[data-day-preset]", habitForm).forEach((button) => {
      button.addEventListener("click", () => {
        const preset = button.dataset.dayPreset;
        $$("[data-day-bit]", habitForm).forEach((checkbox) => {
          const bit = Number(checkbox.dataset.dayBit);
          if (preset === "all") {
            checkbox.checked = true;
          } else if (preset === "weekdays") {
            checkbox.checked = bit >= 2 && bit <= 6;
          } else if (preset === "weekends") {
            checkbox.checked = bit === 0 || bit === 1;
          }
        });
      });
    });

    const editPage = $(".edit-page");
    const editTopbar = $(".topbar", document);
    $$('input[name="color"]', habitForm).forEach((radio) => {
      radio.addEventListener("change", () => {
        const palette = `p-${Number(radio.value)}`;
        for (const element of [editPage, editTopbar]) {
          if (!element) continue;
          element.classList.forEach((name) => {
            if (/^p-\d+$/.test(name)) element.classList.remove(name);
          });
          element.classList.add(palette);
        }
      });
    });
  }

  /* ---------- Service worker ---------- */

  if ("serviceWorker" in navigator && (location.protocol === "https:" || location.hostname === "localhost" || location.hostname === "127.0.0.1")) {
    window.addEventListener("load", () => {
      navigator.serviceWorker.register("/sw.js").catch(() => {});
    });
  }
})();
