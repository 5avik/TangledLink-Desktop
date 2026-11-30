import { invoke } from "@tauri-apps/api/core";

for (const [id, kind] of [["direct-domains", "geosite"], ["direct-ips", "geoip"]]) {
  const input = document.querySelector<HTMLTextAreaElement>("#" + id)!;
  const list = document.querySelector<HTMLDivElement>("#" + id + "-suggestions")!;
  const prefix = kind + ":";
  let codes: Promise<string[]> | undefined;
  let revision = 0;
  let selected = -1;

  function close() {
    revision++;
    list.hidden = true;
    selected = -1;
  }

  function line() {
    const caret = input.selectionStart;
    const start = caret === 0 ? 0 : input.value.lastIndexOf("\n", caret - 1) + 1;
    const end = input.value.indexOf("\n", caret);
    return { start, end: end === -1 ? input.value.length : end, beforeCaret: input.value.slice(start, caret) };
  }

  function choose(value: string) {
    const {start, end} = line();
    input.setRangeText(value, start, end, "end");
    input.focus();
    close();
  }

  async function show() {
    close();
    const request = revision;
    const typed = line().beforeCaret.trim().toLowerCase();
    if (typed.length < 3 || (!prefix.startsWith(typed) && !typed.startsWith(prefix))) return;
    const query = typed.startsWith(prefix) ? typed.slice(prefix.length) : "";
    const load = codes ??= invoke("geofile_groups", {kind});
    let values: string[];
    try {
      values = await load;
    } catch {
      if (codes === load) codes = undefined;
      return;
    }
    if (request !== revision || document.activeElement !== input) return;
    const matches = values.filter(code => code.startsWith(query)).slice(0, 12);
    list.replaceChildren(...matches.map(code => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "secondary";
      button.textContent = prefix + code;
      button.addEventListener("mousedown", event => event.preventDefault());
      button.addEventListener("click", () => choose(prefix + code));
      return button;
    }));
    list.hidden = !matches.length;
  }

  input.addEventListener("input", () => { void show(); });
  input.addEventListener("click", () => { void show(); });
  input.addEventListener("blur", event => {
    if (!(event.relatedTarget instanceof Node) || !list.contains(event.relatedTarget)) close();
  });
  list.addEventListener("focusout", event => {
    if (event.relatedTarget !== input && (!(event.relatedTarget instanceof Node) || !list.contains(event.relatedTarget))) close();
  });
  input.addEventListener("keydown", event => {
    if (list.hidden) return;
    const buttons = Array.from(list.querySelectorAll("button"));
    if (event.key === "Escape") {
      event.preventDefault();
      close();
    } else if (event.key === "ArrowDown" || (event.key === "ArrowUp" && selected >= 0)) {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      selected = (selected + step + buttons.length) % buttons.length;
      buttons.forEach((button, index) => button.toggleAttribute("data-selected", index === selected));
      buttons[selected].scrollIntoView({block:"nearest"});
    } else if (event.key === "Enter" && selected >= 0) {
      event.preventDefault();
      buttons[selected].click();
    } else if (["ArrowLeft", "ArrowRight", "Home", "End", "Enter", "ArrowUp"].includes(event.key)) {
      close();
    }
  });
  document.addEventListener("geofiles-changed", () => {
    codes = undefined;
    close();
  });
}
