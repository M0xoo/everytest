// Tells what a document has on it, in the order in which it is written there. Runs apart from the scripts of the page.
(selectors) => {
  if (!document.body) return null;
  if (!globalThis.everytestChanges) {
    const changes = (globalThis.everytestChanges = { count: 0, listeners: new Set() });
    const changed = () => {
      changes.count++;
      for (const listener of changes.listeners) listener();
    };
    const everything = { attributes: true, characterData: true, childList: true, subtree: true };
    new MutationObserver(changed).observe(document, everything);
    for (const event of ["change", "focusin", "focusout", "input", "load", "scroll", "transitionend"]) {
      addEventListener(event, changed, { capture: true, passive: true });
    }
  }
  const SKIPPED = new Set(["br", "g", "img", "noscript", "path", "script", "style", "svg"]);
  const ROLES = { a: "link", button: "button", option: "option", select: "combobox", textarea: "textbox" };
  const INPUTS = { button: "button", checkbox: "checkbox", image: "button", radio: "radio", reset: "button", submit: "button" };
  const elements = [];
  const frames = [...document.querySelectorAll("iframe, frame")];

  const textOf = (element, tag) => {
    if (tag === "input" || tag === "textarea") return element.value;
    if (tag === "select") return [...element.selectedOptions].map((option) => option.text).join(", ");
    const own = [...element.childNodes].filter((node) => node.nodeType === Node.TEXT_NODE);
    const text = own.map((node) => node.data.replace("\n", "").replace("\t", "")).join("");
    return text.trim() ? text : "";
  };
  // A form has its fields as properties, which can hide its own.
  const own = (element, property, attribute) =>
    (typeof element[property] === "string" ? element[property] : element.getAttribute(attribute)) || "";
  const idOf = (element) =>
    element.getAttribute("flt-semantics-identifier") ||
    own(element, "id", "id") ||
    own(element, "ariaLabel", "aria-label") ||
    own(element, "name", "name") ||
    own(element, "title", "title") ||
    own(element, "htmlFor", "for") ||
    element.getAttribute("data-testid") ||
    "";
  const roleOf = (element, tag) => {
    const given = element.getAttribute("role");
    if (given) return given;
    if (tag === "input") return INPUTS[element.type] || "textbox";
    if (/^h[1-6]$/.test(tag)) return "heading";
    return ROLES[tag] || "";
  };
  const flag = (value) => value === true || value === "true";

  const add = (element, parent) => {
    const tag = element.localName.toLowerCase();
    if (SKIPPED.has(tag)) return;
    if (tag === "option" && !element.parentElement.matches(":focus-within")) return;
    const { x, y, width, height } = element.getBoundingClientRect();
    const text = textOf(element, tag);
    const isField = tag === "input" || tag === "textarea";
    const placeholder = isField && !text ? element.placeholder : "";
    const checked = element.type === "checkbox" || element.type === "radio" ? element.checked : element.getAttribute("aria-checked");
    const index = elements.length;
    elements.push({
      parent,
      role: roleOf(element, tag) || (text && "text"),
      text,
      placeholder,
      label: isField && !text && !placeholder ? own(element, "ariaLabel", "aria-label") : "",
      id: idOf(element),
      area: [x, y, x + width, y + height].map(Math.round),
      option: tag === "option" ? [...element.parentElement.children].indexOf(element) : undefined,
      frame: tag === "iframe" || tag === "frame" ? frames.indexOf(element) : undefined,
      enabled: !element.matches(":disabled") && !flag(element.getAttribute("aria-disabled")),
      checked: checked === null ? undefined : flag(checked),
      selected: flag(element.selected) || flag(element.getAttribute("aria-selected")),
      focused: element.matches(":focus"),
      editable: element.isContentEditable || tag === "textarea" || (isField && roleOf(element, tag) === "textbox"),
      css: selectors.filter((selector) => element.matches(selector)),
    });
    for (const child of element.children) add(child, index);
  };
  add(document.body);
  return { changes: everytestChanges.count, width: innerWidth, height: innerHeight, elements };
}
