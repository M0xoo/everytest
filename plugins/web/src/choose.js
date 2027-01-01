// Chooses an option of the list that has the focus.
(index) => {
  const list = document.activeElement?.closest("select");
  const option = list && [...list.querySelectorAll("option")].find((option) => [...option.parentElement.children].indexOf(option) === index);
  if (!option) return false;
  option.selected = true;
  list.dispatchEvent(new Event("change", { bubbles: true }));
  list.blur();
  return true;
}
