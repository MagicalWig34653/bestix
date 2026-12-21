// Applies the stored colour scheme before the first paint.
(() => {
  let choice = 'system';
  try {
    choice = localStorage.getItem('bestix-theme') ?? 'system';
  } catch {
    /* no storage */
  }
  const dark = choice === 'dark' || (choice !== 'light' && matchMedia('(prefers-color-scheme: dark)').matches);
  document.documentElement.classList.toggle('dark', dark);
})();
