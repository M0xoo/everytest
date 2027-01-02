// Gives the date field that has the focus its value, as typing depends on the language of the browser.
(date) => {
  const field = document.activeElement;
  if (field?.localName !== "input" || field.type !== "date") return false;
  field.value = date;
  for (const event of ["input", "change"]) field.dispatchEvent(new Event(event, { bubbles: true }));
  return true;
}
