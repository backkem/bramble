// The films, each behind a button of its own (`data-film`, a file under film/): a window over the page, which
// fetches a film when it is asked for and drops it when it is closed. The boxes run on behind it.

/** Wires the buttons and the window. */
export function films(): void {
  const dialog = document.getElementById('filmDialog') as HTMLDialogElement;
  const video = dialog.querySelector('video')!;
  for (const button of document.querySelectorAll<HTMLButtonElement>('button[data-film]')) {
    button.addEventListener('click', () => {
      video.poster = `film/${button.dataset['film']}.jpg`;
      video.src = `film/${button.dataset['film']}.mp4`;
      dialog.showModal();
      // Where a browser does not let it begin by itself, its own controls do.
      video.play().catch(() => {});
    });
  }
  dialog.addEventListener('close', () => {
    video.removeAttribute('src');
    video.load();
  });
  // Its button, and what lies around it, close it; Escape does by itself.
  dialog.addEventListener('click', (e) => void (e.target !== video && dialog.close()));
}
