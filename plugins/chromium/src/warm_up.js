/* Every isolated tab gets a new process, which looks fonts up again the first time a page needs them.
   Laying out common families and symbols on the blank page moves that wait out of the test. */
() => {
  const families = ['system-ui', "'Helvetica Neue'", 'Helvetica', 'Arial', 'sans-serif', 'serif', 'monospace', 'Georgia', 'Menlo'];
  const lines = families.flatMap((family) =>
    [300, 400, 700].map((weight) => `<p style="font: ${weight} 14px ${family}">Aa 1 × ✓ ❯ … →</p>`),
  );
  document.body.innerHTML = lines.join('');
  document.body.offsetHeight;
  document.body.innerHTML = '';
}
